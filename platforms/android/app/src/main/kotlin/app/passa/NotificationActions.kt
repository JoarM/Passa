package app.passa

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent

/**
 * Accept, Decline and Cancel on Passa's notifications, answered without
 * opening the app. Runs on the main thread, like the model.
 */
class NotificationActions : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        val controller = (context.applicationContext as PassaApplication).controller
        val transfer = intent.getStringExtra(EXTRA_TRANSFER) ?: return
        // If Passa was closed meanwhile, the transfer is gone and the model
        // says so in lastError, shown when the app opens.
        val model = controller.model ?: return
        when (intent.action) {
            ACCEPT -> model.respond(transfer, accept = true)
            DECLINE -> model.respond(transfer, accept = false)
            CANCEL -> model.cancel(transfer)
        }
        if (intent.action != CANCEL) {
            controller.notifier?.closeOffer(transfer)
        }
    }

    companion object {
        const val ACCEPT = "app.passa.ACCEPT"
        const val DECLINE = "app.passa.DECLINE"
        const val CANCEL = "app.passa.CANCEL"
        const val EXTRA_TRANSFER = "transfer"
    }
}
