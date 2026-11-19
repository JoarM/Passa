package app.passa

import android.app.Application
import android.content.Context
import android.net.ConnectivityManager
import android.net.LinkProperties
import android.net.Uri
import android.net.Network
import android.net.NetworkCapabilities
import android.net.wifi.WifiManager
import android.os.Handler
import android.os.Looper
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.core.content.edit
import androidx.lifecycle.DefaultLifecycleObserver
import androidx.lifecycle.LifecycleOwner
import androidx.lifecycle.ProcessLifecycleOwner
import app.passa.core.CoreConfig
import app.passa.core.DeviceType
import app.passa.core.Direction
import app.passa.core.DiscoveryMode
import app.passa.logic.AppModel
import app.passa.logic.Wording
import app.passa.platform.DeviceInfo
import app.passa.platform.KeystoreSecretStore
import app.passa.platform.MediaStoreStorage
import app.passa.platform.ShareShortcuts
import java.io.File
import kotlin.concurrent.thread

/**
 * Owns the model for as long as the app runs, and the Android pieces around
 * it: the first run, the multicast lock discovery needs, network changes,
 * and the notifications and foreground service. The screens come and go (rotation, the back button); this stays.
 */
/**
 * Files another app shared with Passa, waiting to be read and sent.
 *
 * @param deviceId the device of the direct share shortcut used, if any.
 */
data class Share(val uris: List<Uri>, val deviceId: String?)

class AppController(private val app: Application) : DefaultLifecycleObserver {
    private val main = Handler(Looper.getMainLooper())
    private val prefs = app.getSharedPreferences("app", Context.MODE_PRIVATE)
    private val multicast = app.getSystemService(WifiManager::class.java)
        ?.createMulticastLock("Passa discovery")
        ?.apply { setReferenceCounted(false) }

    var model: AppModel? = null
        private set

    var notifier: Notifier? = null
        private set

    var shortcuts: ShareShortcuts? = null
        private set

    /** The core couldn't start (e.g. the Keystore refused): shown instead of the app. */
    var startupError: String? = null
        private set

    var firstRunDone by mutableStateOf(prefs.getBoolean(FIRST_RUN_DONE, false))
        private set

    /** A share from another app, until the screens take it. */
    var share by mutableStateOf<Share?>(null)

    /**
     * Keep receiving with Passa closed (Settings): a foreground service with
     * a "Ready to receive" notification. Off by default: without it, other
     * devices see this phone only while Passa is on screen.
     */
    var receiveInBackground by mutableStateOf(prefs.getBoolean(RECEIVE_IN_BACKGROUND, false))
        private set

    /** On Wi-Fi or Ethernet, where other devices can be found. */
    var onLocalNetwork by mutableStateOf(true)
        private set

    private var started = false
    private var inFront = false

    /** Passa is the top app: not under the recent apps screen, another app's dialog or split screen's other half. */
    private var focused = false

    init {
        try {
            val storage = MediaStoreStorage(app.contentResolver)
            thread(name = "Passa cleanup") { storage.deleteLeftovers() }
            val config = CoreConfig(
                dataDir = File(app.noBackupFilesDir, "passa").path,
                defaultDeviceName = DeviceInfo.defaultName(app),
                deviceType = DeviceInfo.type(app),
                os = "android",
                appVersion = BuildConfig.VERSION_NAME,
                discovery = DiscoveryMode.NETWORK,
                bindAddress = null,
                port = null,
                defaultReceiveFolder = null,
            )
            val secrets = KeystoreSecretStore(File(app.noBackupFilesDir, "secrets"))
            val model = AppModel(config, secrets, storage, SAVED_IN) { work -> main.post { work() } }
            this.model = model
            val thisDevice = if (config.deviceType == DeviceType.TABLET) "this tablet" else "this phone"
            notifier = Notifier(app, model, { inFront }, thisDevice, ::updatePresence)
            model.onReceivingChanged = { updateStandby() }
            val shortcuts = ShareShortcuts(app)
            this.shortcuts = shortcuts
            model.onSent = shortcuts::sentTo
            val notifyEnded = model.onTransferEnded
            model.onTransferEnded = { item ->
                notifyEnded?.invoke(item)
                if (item.direction == Direction.SENDING) {
                    item.deviceId?.let(model::device)?.let(shortcuts::update)
                }
            }
            model.onBlocked = shortcuts::remove
        } catch (e: Exception) {
            startupError = Wording.message(e)
        }
        ProcessLifecycleOwner.get().lifecycle.addObserver(this)
        watchNetwork()
        // Before the welcome screen is done, nothing touches the network.
        if (firstRunDone) {
            start()
        }
    }

    /** The switch in Settings, or "Turn off" on the notification. */
    fun switchReceiveInBackground(on: Boolean) {
        prefs.edit { putBoolean(RECEIVE_IN_BACKGROUND, on) }
        receiveInBackground = on
        updateStandby()
    }

    /** The service runs while receiving in the background is wanted and possible. */
    private fun updateStandby() {
        val model = model ?: return
        notifier?.setStandby(started && receiveInBackground && model.receiving)
        updatePresence()
    }

    /** "Continue" on the welcome screen. */
    fun finishFirstRun() {
        prefs.edit { putBoolean(FIRST_RUN_DONE, true) }
        firstRunDone = true
        start()
    }

    private fun start() {
        val model = model ?: return
        if (started) {
            return
        }
        started = true
        model.start()
        if (inFront) {
            updateStandby()
        }
        updatePresence()
    }

    // Passa can only receive while it's on screen or its foreground service
    // runs (a transfer, or receiving in the background). Otherwise Android
    // pauses it, so it tells other devices it's gone (they drop it at once)
    // and lets go of the multicast lock, which costs battery.
    //
    // "On screen" means the top app, not just started: in the recent apps
    // screen Passa stays started (even resumed), and swiping it away there
    // kills it without warning. Hiding when it loses the top spot sends the
    // goodbye before that. Coming back announces it again.

    /** From [MainActivity]: became the top app, or stopped being it. */
    fun focusChanged(focused: Boolean) {
        this.focused = focused
        updatePresence()
    }

    override fun onStart(owner: LifecycleOwner) {
        inFront = true
        if (started) {
            // Android may have stopped the standby service meanwhile; it can only start on screen.
            notifier?.cameToScreen()
            updateStandby()
            // Announce again and pick up devices that appeared meanwhile.
            model?.networkChanged()
        }
        updatePresence()
    }

    override fun onStop(owner: LifecycleOwner) {
        inFront = false
        updatePresence()
        notifier?.leftScreen()
    }

    private fun updatePresence() {
        val reachable = started && ((inFront && focused) || notifier?.keepsRunning == true)
        if (started) {
            model?.setVisible(reachable)
        }
        val lock = multicast ?: return
        if (reachable) lock.acquire() else if (lock.isHeld) lock.release()
    }

    private fun watchNetwork() {
        val connectivity = app.getSystemService(ConnectivityManager::class.java) ?: return
        connectivity.registerDefaultNetworkCallback(object : ConnectivityManager.NetworkCallback() {
            private var network: Network? = null
            private var addresses: List<String> = emptyList()

            override fun onCapabilitiesChanged(network: Network, capabilities: NetworkCapabilities) {
                val local = capabilities.hasTransport(NetworkCapabilities.TRANSPORT_WIFI) ||
                    capabilities.hasTransport(NetworkCapabilities.TRANSPORT_ETHERNET)
                main.post { onLocalNetwork = local }
            }

            override fun onLinkPropertiesChanged(network: Network, link: LinkProperties) {
                val now = link.linkAddresses.map { it.toString() }
                // The first report is the network as it is now.
                val changed = this.network != null && (network != this.network || now != addresses)
                this.network = network
                addresses = now
                if (changed) {
                    main.post { if (started) model?.networkChanged() }
                }
            }

            override fun onLost(network: Network) {
                main.post { onLocalNetwork = false }
            }
        })
    }

    private companion object {
        const val FIRST_RUN_DONE = "firstRunDone"
        const val RECEIVE_IN_BACKGROUND = "receiveInBackground"

        /** Where MediaStoreStorage saves files, as the Files app shows it. */
        const val SAVED_IN = "Downloads › Passa"
    }
}
