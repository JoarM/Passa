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
 * when the user leaves the app. The core does the work; this only holds the
 * foreground notification, which [Notifier] keeps up to date and which
 * disappears when the last transfer ends.
 */
class TransferService : Service() {
    private val notifier: Notifier?
        get() = (application as PassaApplication).controller.notifier

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        // Android requires startForeground even if the transfers ended meanwhile.
        val running = notifier?.progressNotification()
        ServiceCompat.startForeground(
            this,
            Notifier.PROGRESS_ID,
            running ?: placeholder(),
            ServiceInfo.FOREGROUND_SERVICE_TYPE_DATA_SYNC,
        )
        if (running == null) {
            stopSelf()
        }
        // After Passa is killed, the transfers are gone too: don't restart.
        return START_NOT_STICKY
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
