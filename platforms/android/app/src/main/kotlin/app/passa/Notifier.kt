package app.passa

import android.app.Application
import android.app.DownloadManager
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Intent
import android.os.Handler
import android.os.Looper
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat
import androidx.core.content.ContextCompat
import app.passa.logic.AppModel
import app.passa.logic.FollowUp
import app.passa.logic.Notices
import app.passa.logic.OfferPrompt
import app.passa.logic.TransferItem
import app.passa.logic.VerificationPrompt

/**
 * Passa's notifications (design canvas: "Android: notifications"): offers
 * with Accept, Decline and Trust…, a code another device wants compared, and
 * finished transfers, all only while Passa isn't on screen; and the
 * transfer in progress with Cancel, which is the [TransferService]'s
 * notification and shows whether Passa is on screen or not.
 *
 * Use from the main thread only, like the model.
 *
 * @param thisDevice "this phone" or "this tablet".
 * @param onRunningChanged the service started or stopped (for the multicast lock).
 */
class Notifier(
    private val app: Application,
    private val model: AppModel,
    private val inFront: () -> Boolean,
    private val thisDevice: String,
    private val onRunningChanged: () -> Unit,
) {
    private val main = Handler(Looper.getMainLooper())
    private val manager = NotificationManagerCompat.from(app)
    private val ember = ContextCompat.getColor(app, R.color.ember)

    /** The service is running, or its notification is shown without it (see [startService]). */
    var keepsRunning = false
        private set
    private var serviceStarted = false

    private val tick = object : Runnable {
        override fun run() {
            if (keepsRunning) {
                showProgress()
                main.postDelayed(this, PROGRESS_INTERVAL_MS)
            }
        }
    }

    init {
        createChannels()
        // Offers from an earlier run can't be answered any more.
        manager.cancelAll()
        model.onOfferArrived = ::showOffer
        model.onOfferClosed = ::closeOffer
        model.onTransferEnded = ::transferEnded
        model.onVerificationStarted = ::showVerification
        model.onVerificationEnded = { device -> manager.cancel(device, VERIFICATION_ID) }
        model.onTransfersChanged = ::transfersChanged
    }

    /** Passa left the screen: offers still waiting move to the notification shade. */
    fun leftScreen() {
        model.offers.forEach(::showOffer)
    }

    fun closeOffer(transferId: String) {
        manager.cancel(transferId, OFFER_ID)
    }

    // The transfer in progress

    private fun transfersChanged() {
        if (model.runningTransfers.isEmpty()) {
            stopService()
            return
        }
        if (!keepsRunning) {
            startService()
        }
        showProgress()
    }

    /**
     * Android lets an app start a foreground service only while it's on
     * screen or the user just acted on one of its notifications (Accept).
     * A trusted device's files can still arrive with Passa in the
     * background, accepted without asking; then the notification shows
     * without the service, and Android may pause Passa until it's opened.
     */
    private fun startService() {
        keepsRunning = true
        try {
            ContextCompat.startForegroundService(app, Intent(app, TransferService::class.java))
            serviceStarted = true
        } catch (e: IllegalStateException) {
            // ForegroundServiceStartNotAllowedException (Android 12 and later).
            serviceStarted = false
        }
        main.removeCallbacks(tick)
        main.postDelayed(tick, PROGRESS_INTERVAL_MS)
        onRunningChanged()
    }

    private fun stopService() {
        if (!keepsRunning) {
            return
        }
        keepsRunning = false
        main.removeCallbacks(tick)
        if (serviceStarted) {
            app.stopService(Intent(app, TransferService::class.java))
            serviceStarted = false
        }
        manager.cancel(PROGRESS_ID)
        onRunningChanged()
    }

    /** Android stopped the service (its time limit); the transfers go on as long as Android lets them. */
    internal fun serviceStopped() {
        serviceStarted = false
    }

    private fun showProgress() {
        progressNotification()?.let { show(null, PROGRESS_ID, it) }
    }

    /** The service's notification, or null when nothing runs. */
    internal fun progressNotification(): Notification? {
        val notice = Notices.progress(model.runningTransfers) ?: return null
        val builder = builder(CHANNEL_TRANSFERS, R.drawable.ic_notification_moving)
            .setContentTitle(notice.title)
            .setContentText(notice.text)
            .setContentIntent(openApp())
            .setCategory(NotificationCompat.CATEGORY_PROGRESS)
            .setOngoing(true)
            .setOnlyAlertOnce(true)
            .setSilent(true)
            .setShowWhen(false)
            .setForegroundServiceBehavior(NotificationCompat.FOREGROUND_SERVICE_IMMEDIATE)
        // No bar until the first progress report, like the card.
        notice.fraction?.let { builder.setProgress(PROGRESS_MAX, (it * PROGRESS_MAX).toInt(), false) }
        notice.cancels?.let { builder.addAction(0, "Cancel", broadcast(NotificationActions.CANCEL, it)) }
        return builder.build()
    }

    // Offers, codes and results

    private fun showOffer(offer: OfferPrompt) {
        if (inFront()) {
            return
        }
        val notice = Notices.offer(offer)
        val builder = builder(CHANNEL_OFFERS, R.drawable.ic_notification)
            .setContentTitle(notice.title)
            .setContentText(notice.text)
            .setStyle(NotificationCompat.BigTextStyle().bigText(notice.text))
            .setPriority(NotificationCompat.PRIORITY_HIGH)
            .setContentIntent(openApp())
            // The sender gives up after two minutes (protocol.md §6.3).
            .setTimeoutAfter(OFFER_TIMEOUT_MS)
            .addAction(0, "Accept", broadcast(NotificationActions.ACCEPT, offer.transferId))
            .addAction(0, "Decline", broadcast(NotificationActions.DECLINE, offer.transferId))
        if (!offer.senderTrusted) {
            builder.addAction(0, "Trust…", trustFromOffer(offer.transferId))
        }
        show(offer.transferId, OFFER_ID, builder.build())
    }

    private fun showVerification(prompt: VerificationPrompt) {
        if (inFront() || !prompt.requestedByPeer) {
            return
        }
        val notice = Notices.verification(prompt, thisDevice)
        val notification = builder(CHANNEL_OFFERS, R.drawable.ic_notification)
            .setContentTitle(notice.title)
            .setContentText(notice.text)
            .setStyle(NotificationCompat.BigTextStyle().bigText(notice.text))
            .setPriority(NotificationCompat.PRIORITY_HIGH)
            .setContentIntent(openApp())
            .setAutoCancel(true)
            .build()
        show(prompt.deviceId, VERIFICATION_ID, notification)
    }

    private fun transferEnded(item: TransferItem) {
        // An offer still in the shade (the sender gave up) is stale now.
        closeOffer(item.id)
        if (inFront()) {
            return
        }
        val notice = Notices.finished(item) ?: return
        val builder = builder(CHANNEL_FINISHED, R.drawable.ic_notification)
            .setContentTitle(notice.title)
            .setContentText(notice.text)
            .setStyle(NotificationCompat.BigTextStyle().bigText(notice.text))
            .setContentIntent(openApp())
            .setAutoCancel(true)
        if (item.followUp == FollowUp.SHOW_FILES) {
            val downloads = Intent(DownloadManager.ACTION_VIEW_DOWNLOADS).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
            builder.addAction(0, "Open", PendingIntent.getActivity(app, 0, downloads, PendingIntent.FLAG_IMMUTABLE))
        }
        show(item.id, FINISHED_ID, builder.build())
    }

    // Helpers

    private fun builder(channel: String, icon: Int) = NotificationCompat.Builder(app, channel)
        .setSmallIcon(icon)
        .setColor(ember)

    /** Notifications turned off for Passa (or not allowed yet): nothing to show. */
    private fun show(tag: String?, id: Int, notification: Notification) {
        if (!manager.areNotificationsEnabled()) {
            return
        }
        try {
            manager.notify(tag, id, notification)
        } catch (e: SecurityException) {
            // POST_NOTIFICATIONS was refused.
        }
    }

    private fun openApp(): PendingIntent {
        val intent = Intent(app, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        return PendingIntent.getActivity(app, 0, intent, PendingIntent.FLAG_IMMUTABLE)
    }

    /** "Trust…": opens Passa on the verification codes for the offer's sender. */
    private fun trustFromOffer(transferId: String): PendingIntent {
        val intent = Intent(app, MainActivity::class.java)
            .setAction(MainActivity.TRUST_FROM_OFFER)
            .putExtra(MainActivity.EXTRA_TRANSFER, transferId)
            .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        return PendingIntent.getActivity(app, requestCode("trust", transferId), intent, PendingIntent.FLAG_IMMUTABLE)
    }

    private fun broadcast(action: String, transferId: String): PendingIntent {
        val intent = Intent(app, NotificationActions::class.java)
            .setAction(action)
            .putExtra(NotificationActions.EXTRA_TRANSFER, transferId)
        return PendingIntent.getBroadcast(app, requestCode(action, transferId), intent, PendingIntent.FLAG_IMMUTABLE)
    }

    /** PendingIntents that differ only in extras would replace each other. */
    private fun requestCode(action: String, transferId: String) = "$action:$transferId".hashCode()

    private fun createChannels() {
        val system = app.getSystemService(NotificationManager::class.java) ?: return
        system.createNotificationChannels(
            listOf(
                NotificationChannel(CHANNEL_OFFERS, "Files offered to you", NotificationManager.IMPORTANCE_HIGH).apply {
                    description = "Another device wants to send you files, or to compare codes to trust this device."
                },
                NotificationChannel(CHANNEL_TRANSFERS, "Transfers in progress", NotificationManager.IMPORTANCE_LOW).apply {
                    description = "Shown while files are sent or received, so they keep going when you leave Passa."
                    setShowBadge(false)
                },
                NotificationChannel(CHANNEL_FINISHED, "Finished transfers", NotificationManager.IMPORTANCE_DEFAULT).apply {
                    description = "Files you received, and transfers that didn't go to plan, while Passa wasn't open."
                },
            ),
        )
    }

    companion object {
        const val CHANNEL_OFFERS = "offers"
        const val CHANNEL_TRANSFERS = "transfers"
        const val CHANNEL_FINISHED = "finished"

        /** The service's notification; the others are tagged with their transfer or device. */
        const val PROGRESS_ID = 1
        private const val OFFER_ID = 2
        private const val FINISHED_ID = 3
        private const val VERIFICATION_ID = 4

        private const val PROGRESS_INTERVAL_MS = 1_000L
        private const val PROGRESS_MAX = 1_000
        private const val OFFER_TIMEOUT_MS = 130_000L
    }
}
