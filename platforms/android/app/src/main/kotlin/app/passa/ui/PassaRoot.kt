package app.passa.ui

import android.content.ActivityNotFoundException
import android.content.Context
import android.content.Intent
import android.os.Environment
import android.os.StatFs
import android.provider.Settings
import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.ContentTransform
import androidx.compose.animation.EnterTransition
import androidx.compose.animation.ExitTransition
import androidx.compose.animation.core.FastOutSlowInEasing
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInHorizontally
import androidx.compose.animation.slideOutHorizontally
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import app.passa.AppController
import app.passa.logic.AppModel
import app.passa.logic.DeviceItem
import app.passa.logic.Prompt
import app.passa.platform.Picked
import app.passa.platform.PickedFiles
import app.passa.platform.ReceivedFiles
import app.passa.Share
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.filterNotNull
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeoutOrNull

private enum class Screen { HOME, PAIR, SCAN, ADDRESS, SETTINGS, TRUSTED }

@Composable
fun PassaRoot(controller: AppController) {
    val model = controller.model
    if (model == null) {
        StartupError(controller.startupError ?: "Passa couldn't start.")
        return
    }
    if (!controller.firstRunDone) {
        WelcomeScreen(model, onContinue = controller::finishFirstRun)
        return
    }

    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val snackbar = remember { SnackbarHostState() }
    var stack by rememberSaveable { mutableStateOf(listOf(Screen.HOME.name)) }
    val screen = Screen.valueOf(stack.last())
    fun open(next: Screen) {
        stack = stack + next.name
    }
    fun back() {
        stack = stack.dropLast(1)
    }
    fun home() {
        stack = listOf(Screen.HOME.name)
    }
    BackHandler(enabled = stack.size > 1) { back() }

    // Sending: the device is chosen first (tapping it) or last (the "Send
    // files" button, then the chooser sheet).
    var targetId by rememberSaveable { mutableStateOf<String?>(null) }
    var chooserFor by remember { mutableStateOf<Picked?>(null) }

    /** Why the chooser opened instead of sending straight away (a share shortcut's device is away). */
    var chooserNote by remember { mutableStateOf<String?>(null) }
    fun sendPicked(read: () -> Picked) {
        val id = targetId
        scope.launch {
            val picked = withContext(Dispatchers.IO) { read() }
            if (picked.items.isEmpty()) {
                model.lastError = "None of these files can be sent. They may have been moved or deleted."
                return@launch
            }
            val device = id?.let { wanted -> model.devices.firstOrNull { it.id == wanted } }
            if (id == null) {
                chooserNote = null
                chooserFor = picked
            } else if (device == null) {
                model.lastError = "That device isn't nearby any more."
            } else {
                model.send(device, picked.items, picked.what)
            }
        }
    }
    val pickFiles = rememberLauncherForActivityResult(ActivityResultContracts.OpenMultipleDocuments()) { uris ->
        if (uris.isNotEmpty()) sendPicked { PickedFiles.files(context.contentResolver, uris) }
    }
    val pickFolder = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocumentTree()) { tree ->
        if (tree != null) sendPicked { PickedFiles.folder(context.contentResolver, tree) }
    }

    // Shared from another app: straight to the shortcut's device, or the chooser.
    fun sendShared(share: Share) {
        scope.launch {
            val picked = withContext(Dispatchers.IO) { PickedFiles.shared(context.contentResolver, share.uris) }
            if (picked.items.isEmpty()) {
                model.lastError = if (share.uris.isEmpty()) {
                    "Passa sends files. Text and links can't be sent."
                } else {
                    "None of these files can be sent. They may have been moved or deleted."
                }
                return@launch
            }
            val wanted = share.deviceId
            if (wanted != null) {
                // Opening Passa announces it again: give the device a moment to answer.
                val device = model.device(wanted) ?: withTimeoutOrNull(SHORTCUT_WAIT_MS) {
                    snapshotFlow { model.device(wanted) }.filterNotNull().first()
                }
                if (device != null) {
                    model.send(device, picked.items, picked.what)
                    return@launch
                }
                val name = controller.shortcuts?.name(wanted) ?: model.device(wanted)?.name ?: "That device"
                chooserNote = "$name isn't nearby right now. Choose another device, or try again when it's on."
            } else {
                chooserNote = null
            }
            chooserFor = picked
        }
    }
    val share = controller.share
    LaunchedEffect(share) {
        if (share != null) {
            controller.share = null
            home()
            sendShared(share)
        }
    }

    fun startActivity(intent: Intent) {
        try {
            context.startActivity(intent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
        } catch (e: ActivityNotFoundException) {
            model.lastError = "There's no app on this phone to open that."
        }
    }
    val actions = HomeActions(
        pickFilesFor = { device: DeviceItem? ->
            targetId = device?.id
            pickFiles.launch(arrayOf("*/*"))
        },
        pickFolderFor = { device ->
            targetId = device.id
            pickFolder.launch(null)
        },
        openPair = { open(Screen.PAIR) },
        openSettings = { open(Screen.SETTINGS) },
        openDownloads = { ReceivedFiles.open(context) },
        openWifiSettings = { startActivity(Intent(Settings.Panel.ACTION_WIFI)) },
    )

    // Errors show on the home screen; the other screens show their own.
    LaunchedEffect(model.lastError, screen) {
        val error = model.lastError
        if (error != null && screen == Screen.HOME) {
            model.lastError = null
            snackbar.showSnackbar(error)
        }
    }

    val reduceMotion = remember { reducedMotion(context) }
    AnimatedContent(
        targetState = stack,
        transitionSpec = { screenTransition(forward = targetState.size >= initialState.size, reduceMotion) },
        contentKey = { it.joinToString("/") },
        label = "screens",
    ) { shown ->
        when (Screen.valueOf(shown.last())) {
            Screen.HOME -> DevicesScreen(model, controller.onLocalNetwork, snackbar, actions)
            Screen.PAIR -> PairScreen(model, onScan = { open(Screen.SCAN) }, onAddress = { open(Screen.ADDRESS) }, onBack = ::back)
            Screen.SCAN -> ScanScreen(model, onPaired = ::home, onBack = ::back)
            Screen.ADDRESS -> AddressScreen(model, onDone = ::home, onBack = ::back)
            Screen.SETTINGS -> SettingsScreen(
                model,
                inBackground = controller.receiveInBackground,
                onInBackground = controller::switchReceiveInBackground,
                onTrusted = { open(Screen.TRUSTED) },
                onBack = ::back,
            )
            Screen.TRUSTED -> TrustedScreen(model, onBack = ::back)
        }
    }

    chooserFor?.let { picked ->
        DeviceChooserSheet(
            picked,
            model.devices,
            chooserNote,
            onChoose = { device ->
                chooserFor = null
                model.send(device, picked.items, picked.what)
            },
            onDismiss = { chooserFor = null },
        )
    }

    when (val prompt = model.currentPrompt) {
        is Prompt.Offer -> OfferSheet(prompt.offer, model, remember(prompt.offer.transferId) { freeSpace() })
        is Prompt.Verification -> VerificationScreen(prompt.code, model)
        null -> {}
    }
}

/**
 * Material's shared-axis motion: the next screen slides in from the end
 * while the current one fades, and back reverses it. With the system's
 * "Remove animations" on, screens just change (branddesign.md §9).
 */
private fun screenTransition(forward: Boolean, reduceMotion: Boolean): ContentTransform {
    if (reduceMotion) {
        return EnterTransition.None togetherWith ExitTransition.None
    }
    val distance = { width: Int -> width / 10 }
    val slide = tween<IntOffset>(SCREEN_MS, easing = FastOutSlowInEasing)
    val fadeIn = fadeIn(tween(SCREEN_MS / 2, delayMillis = SCREEN_MS / 4))
    val fadeOut = fadeOut(tween(SCREEN_MS / 4))
    return if (forward) {
        (slideInHorizontally(slide) { distance(it) } + fadeIn) togetherWith (slideOutHorizontally(slide) { -distance(it) } + fadeOut)
    } else {
        (slideInHorizontally(slide) { -distance(it) } + fadeIn) togetherWith (slideOutHorizontally(slide) { distance(it) } + fadeOut)
    }
}

/** "Remove animations" in the accessibility settings sets the animator scale to 0. */
private fun reducedMotion(context: Context): Boolean =
    Settings.Global.getFloat(context.contentResolver, Settings.Global.ANIMATOR_DURATION_SCALE, 1f) == 0f

private const val SCREEN_MS = 300

/** How long a share shortcut waits for its device to be found. */
private const val SHORTCUT_WAIT_MS = 5_000L

/** Free space where received files go (shared storage). */
private fun freeSpace(): Long? = try {
    StatFs(Environment.getExternalStorageDirectory().path).availableBytes
} catch (e: IllegalArgumentException) {
    null
}

@Composable
private fun StartupError(message: String) {
    Surface(Modifier.fillMaxSize(), color = MaterialTheme.colorScheme.background) {
        Column(Modifier.safeDrawingPadding().padding(24.dp), verticalArrangement = Arrangement.spacedBy(16.dp)) {
            PassaMark(size = 64.dp)
            Text("Passa couldn't start", style = MaterialTheme.typography.headlineSmall)
            Text(message, color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
    }
}
