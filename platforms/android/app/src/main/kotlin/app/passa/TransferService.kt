package app.passa

import android.app.Notification
import android.app.Service
import android.content.Intent
import android.content.pm.ServiceInfo
import android.os.IBinder
import androidx.core.app.NotificationCompat
import androidx.core.app.ServiceCompat

/**
 * Keeps Passa running while files are sent or received, so they keep going
 * when the user leaves the app; and all the time when it receives in the
 * background (Settings). The core does the work; this only holds the
 * foreground notification, which [Notifier] keeps up to date and which
 * disappears when the last transfer ends (unless on standby).
 */
class TransferService : Service() {
    private val notifier: Notifier?
        get() = (application as PassaApplication).controller.notifier

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        // Android requires startForeground even if the transfers ended meanwhile.
        val notifier = notifier
        val running = notifier?.progressNotification()
        val type = notifier?.serviceType ?: ServiceInfo.FOREGROUND_SERVICE_TYPE_DATA_SYNC
        try {
            ServiceCompat.startForeground(this, Notifier.PROGRESS_ID, running ?: placeholder(), type)
        } catch (e: RuntimeException) {
            // Android refused (e.g. restarted in the background): it'll start again when Passa opens.
            stopSelf()
            return START_NOT_STICKY
        }
        if (running == null) {
            stopSelf()
        }
        // Receiving in the background: if Android ends Passa, start again.
        // Otherwise the transfers are gone with it: don't.
        return if (notifier?.standby == true) START_STICKY else START_NOT_STICKY
    }

    /** Android 15 and later stop data transfer services after six hours a day. */
    override fun onTimeout(startId: Int, fgsType: Int) {
        stopSelf()
    }

    override fun onDestroy() {
        notifier?.serviceStopped()
        super.onDestroy()
    }

    private fun placeholder(): Notification =
        NotificationCompat.Builder(this, Notifier.CHANNEL_TRANSFERS)
            .setSmallIcon(R.drawable.ic_notification_moving)
            .setContentTitle("Passa")
            .setSilent(true)
            .build()
}
