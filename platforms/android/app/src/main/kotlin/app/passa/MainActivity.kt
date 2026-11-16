package app.passa

import android.content.Intent
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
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

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        handle(intent)
    }

    /** "Trust…" on an offer's notification: compare codes, then the offer comes back. */
    private fun handle(intent: Intent) {
        if (intent.action != TRUST_FROM_OFFER) {
            return
        }
        val transfer = intent.getStringExtra(EXTRA_TRANSFER) ?: return
        controller.notifier?.closeOffer(transfer)
        val model = controller.model ?: return
        model.offer(transfer)?.let(model::trustFromOffer)
    }

    companion object {
        const val TRUST_FROM_OFFER = "app.passa.TRUST_FROM_OFFER"
        const val EXTRA_TRANSFER = "transfer"
    }
}
