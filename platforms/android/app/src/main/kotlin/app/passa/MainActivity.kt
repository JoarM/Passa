package app.passa

import android.content.Intent
import android.net.Uri
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.core.content.IntentCompat
import androidx.core.content.pm.ShortcutManagerCompat
import app.passa.ui.PassaRoot
import app.passa.ui.PassaTheme

class MainActivity : ComponentActivity() {
    private val controller: AppController
        get() = (application as PassaApplication).controller

    override fun onCreate(savedInstanceState: Bundle?) {
        enableEdgeToEdge()
        super.onCreate(savedInstanceState)
        setContent {
            PassaTheme {
                PassaRoot(controller)
            }
        }
        if (savedInstanceState == null) {
            handle(intent)
        }
    }

    // In the recent apps screen Passa can stay resumed; losing the top spot
    // is the only sign before it's swiped away. Comes before onPause too.
    override fun onTopResumedActivityChanged(isTopResumedActivity: Boolean) {
        super.onTopResumedActivityChanged(isTopResumedActivity)
        controller.focusChanged(isTopResumedActivity)
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        handle(intent)
    }

    private fun handle(intent: Intent) {
        when (intent.action) {
            // Another app's Share menu: Passa, or a device's shortcut.
            Intent.ACTION_SEND, Intent.ACTION_SEND_MULTIPLE ->
                controller.share = Share(sharedUris(intent), intent.getStringExtra(ShortcutManagerCompat.EXTRA_SHORTCUT_ID))

            // "Trust…" on an offer's notification: compare codes, then the offer comes back.
            TRUST_FROM_OFFER -> {
                val transfer = intent.getStringExtra(EXTRA_TRANSFER) ?: return
                controller.notifier?.closeOffer(transfer)
                val model = controller.model ?: return
                model.offer(transfer)?.let(model::trustFromOffer)
            }
        }
    }

    /** The shared files; text and links have none. Apps put them in the extras, the clip data or both. */
    private fun sharedUris(intent: Intent): List<Uri> {
        val uris = mutableListOf<Uri>()
        if (intent.action == Intent.ACTION_SEND) {
            IntentCompat.getParcelableExtra(intent, Intent.EXTRA_STREAM, Uri::class.java)?.let(uris::add)
        } else {
            IntentCompat.getParcelableArrayListExtra(intent, Intent.EXTRA_STREAM, Uri::class.java)?.let(uris::addAll)
        }
        intent.clipData?.let { clip ->
            for (i in 0 until clip.itemCount) {
                clip.getItemAt(i).uri?.let(uris::add)
            }
        }
        return uris.distinct()
    }

    companion object {
        const val TRUST_FROM_OFFER = "app.passa.TRUST_FROM_OFFER"
        const val EXTRA_TRANSFER = "transfer"
    }
}
