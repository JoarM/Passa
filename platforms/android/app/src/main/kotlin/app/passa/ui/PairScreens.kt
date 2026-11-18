package app.passa.ui

import android.Manifest
import android.content.ClipData
import android.content.Context
import android.content.pm.PackageManager
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.camera.core.CameraSelector
import androidx.camera.core.ImageAnalysis
import androidx.camera.core.ImageProxy
import androidx.camera.core.Preview
import androidx.camera.lifecycle.ProcessCameraProvider
import androidx.camera.view.PreviewView
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.outlined.ArrowBack
import androidx.compose.material.icons.outlined.ContentCopy
import androidx.compose.material.icons.outlined.QrCodeScanner
import androidx.compose.material.icons.outlined.Wifi
import androidx.compose.material3.Button
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Text
import androidx.compose.material3.TopAppBar
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalClipboard
import androidx.compose.ui.platform.toClipEntry
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.core.content.ContextCompat
import androidx.lifecycle.compose.LocalLifecycleOwner
import app.passa.logic.AppModel
import app.passa.platform.DeviceInfo
import com.google.zxing.BarcodeFormat
import com.google.zxing.BinaryBitmap
import com.google.zxing.DecodeHintType
import com.google.zxing.MultiFormatReader
import com.google.zxing.NotFoundException
import com.google.zxing.PlanarYUVLuminanceSource
import com.google.zxing.common.HybridBinarizer
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import java.util.concurrent.Executors

/** A screen with a back arrow and a title, like the Android boards. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun SubScreen(title: String, onBack: () -> Unit, content: @Composable (Modifier) -> Unit) {
    Scaffold(
        topBar = {
            TopAppBar(
                title = { Text(title) },
                navigationIcon = {
                    IconButton(onClick = onBack) { Icon(Icons.AutoMirrored.Outlined.ArrowBack, contentDescription = "Back") }
                },
            )
        },
    ) { padding ->
        content(
            Modifier
                .padding(padding)
                .fillMaxSize()
                .verticalScroll(rememberScrollState())
                .padding(horizontal = 24.dp, vertical = 16.dp),
        )
    }
}

/** This phone's QR code, scanning another device's, and connecting by address. */
@Composable
fun PairScreen(model: AppModel, onScan: () -> Unit, onAddress: () -> Unit, onBack: () -> Unit) {
    LaunchedEffect(Unit) { model.refreshThisDevice() }
    SubScreen("Pair with a QR code", onBack) { modifier ->
        Column(modifier, verticalArrangement = Arrangement.spacedBy(20.dp)) {
            Text(
                "Scan the QR code on your other device, or let it scan this one. The device that scans trusts the other " +
                    "straight away, because you're standing right there.",
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
            Button(onClick = onScan, modifier = Modifier.fillMaxWidth().heightIn(min = 48.dp)) {
                Icon(Icons.Outlined.QrCodeScanner, contentDescription = null)
                Spacer(Modifier.width(8.dp))
                Text("Scan a QR code")
            }
            val uri = model.pairingUri
            Column(Modifier.fillMaxWidth(), horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(8.dp)) {
                if (uri != null) {
                    QrCode(uri, contentDescription = "QR code for pairing with ${model.thisDeviceName}")
                    Text("${model.thisDeviceName} · ${model.shortFingerprint}", style = MaterialTheme.typography.bodyMedium)
                } else {
                    Text(
                        "This phone's QR code appears once Passa is connected to a network.",
                        textAlign = TextAlign.Center,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        modifier = Modifier.padding(vertical = 48.dp),
                    )
                }
            }
            HorizontalDivider()
            Text("Connect by address", style = MaterialTheme.typography.titleMedium)
            Text(
                "For when a device doesn't show up by itself. Connecting doesn't trust the device: Passa asks before any files arrive, as usual.",
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
            OutlinedButton(onClick = onAddress, modifier = Modifier.heightIn(min = 48.dp)) { Text("Connect by address") }
        }
    }
}

/** The design canvas board "Android: connect by address". */
@Composable
fun AddressScreen(model: AppModel, onDone: () -> Unit, onBack: () -> Unit) {
    val context = LocalContext.current
    var address by rememberSaveable { mutableStateOf("") }
    var tried by remember { mutableStateOf<String?>(null) }
    var failed by remember { mutableStateOf(false) }

    // A device that wasn't in the list before is the one at the address.
    LaunchedEffect(tried) {
        val target = tried ?: return@LaunchedEffect
        val before = model.devices.map { it.id }.toSet()
        if (!model.connect(target)) {
            failed = true
            tried = null
            return@LaunchedEffect
        }
        repeat(150) {
            if (model.devices.any { it.id !in before }) {
                onDone()
                return@LaunchedEffect
            }
            // The core reports a failed connection as an error event.
            if (model.lastError != null) {
                model.lastError = null
                failed = true
                tried = null
                return@LaunchedEffect
            }
            delay(100)
        }
        failed = true
        tried = null
    }

    SubScreen("Connect by address", onBack) { modifier ->
        Column(modifier, verticalArrangement = Arrangement.spacedBy(20.dp)) {
            Text(
                "For when a device doesn't show up by itself. You'll find its address in Passa's settings on that device.",
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
            val connect = { if (address.isNotBlank()) { failed = false; tried = address.trim() } }
            OutlinedTextField(
                value = address,
                onValueChange = { address = it; failed = false },
                label = { Text("Address") },
                singleLine = true,
                isError = failed,
                supportingText = if (failed) {
                    { Text("Couldn't reach ${address.trim()}. Check the address, and that Passa is open on that device.") }
                } else {
                    null
                },
                keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Uri, imeAction = ImeAction.Go),
                keyboardActions = KeyboardActions(onGo = { connect() }),
                modifier = Modifier.fillMaxWidth(),
            )
            Button(
                onClick = connect,
                enabled = tried == null && address.isNotBlank(),
                modifier = Modifier.fillMaxWidth().heightIn(min = 48.dp),
            ) {
                if (tried != null) {
                    CircularProgressIndicator(Modifier.size(18.dp), strokeWidth = 2.dp)
                    Spacer(Modifier.width(10.dp))
                    Text("Connecting…")
                } else {
                    Text(if (failed) "Try again" else "Connect")
                }
            }
            Column(
                Modifier
                    .fillMaxWidth()
                    .background(MaterialTheme.colorScheme.surfaceContainer, RoundedCornerShape(16.dp))
                    .padding(16.dp),
                verticalArrangement = Arrangement.spacedBy(10.dp),
            ) {
                Text("Addresses that work", fontWeight = FontWeight.Medium)
                Example("An IP address: ", "192.168.1.42")
                Example("A name: ", "studio-pc.local")
                Example("With a port, if it isn't the usual one: ", "192.168.1.42:47470")
            }
            ThisPhonesAddress(model, context)
        }
    }
}

@Composable
private fun Example(label: String, value: String) {
    Text(
        androidx.compose.ui.text.buildAnnotatedString {
            append(label)
            pushStyle(androidx.compose.ui.text.SpanStyle(fontFamily = FontFamily.Monospace, color = MaterialTheme.colorScheme.onSurface))
            append(value)
            pop()
        },
        style = MaterialTheme.typography.bodyMedium,
        color = MaterialTheme.colorScheme.onSurfaceVariant,
    )
}

/** "This phone's address", to type on the other device. */
@Composable
fun ThisPhonesAddress(model: AppModel, context: Context) {
    val ip = remember { DeviceInfo.address(context) } ?: return
    val port = model.port
    val text = if (port == null || port.toInt() == DEFAULT_PORT) ip else "$ip:$port"
    val clipboard = LocalClipboard.current
    val scope = androidx.compose.runtime.rememberCoroutineScope()
    Row(
        Modifier
            .fillMaxWidth()
            .border(1.dp, MaterialTheme.colorScheme.outlineVariant, RoundedCornerShape(16.dp))
            .padding(start = 16.dp, top = 8.dp, bottom = 8.dp, end = 4.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Icon(Icons.Outlined.Wifi, contentDescription = null, tint = MaterialTheme.colorScheme.onSurfaceVariant)
        Spacer(Modifier.width(14.dp))
        Column(Modifier.weight(1f)) {
            Text("This phone's address", style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
            Text(text, fontFamily = FontFamily.Monospace)
        }
        IconButton(onClick = { scope.launch { clipboard.setClipEntry(ClipData.newPlainText("Address", text).toClipEntry()) } }) {
            Icon(Icons.Outlined.ContentCopy, contentDescription = "Copy this phone's address")
        }
    }
}

/** The port Passa tries first (protocol.md). Shown only when it's another one. */
private const val DEFAULT_PORT = 47470

/**
 * Scans another device's QR code with the camera. Scanning in person is
 * enough to trust it (protocol.md §7.4).
 */
@Composable
fun ScanScreen(model: AppModel, onPaired: () -> Unit, onBack: () -> Unit) {
    val context = LocalContext.current
    var allowed by remember {
        mutableStateOf(ContextCompat.checkSelfPermission(context, Manifest.permission.CAMERA) == PackageManager.PERMISSION_GRANTED)
    }
    var asked by rememberSaveable { mutableStateOf(false) }
    val ask = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { granted ->
        allowed = granted
        asked = true
    }
    LaunchedEffect(Unit) {
        if (!allowed && !asked) {
            ask.launch(Manifest.permission.CAMERA)
        }
    }
    var message by remember { mutableStateOf<String?>(null) }
    var handled by remember { mutableStateOf(false) }

    SubScreen("Scan a QR code", onBack) { modifier ->
        Column(modifier, verticalArrangement = Arrangement.spacedBy(20.dp)) {
            Text(
                "Point the camera at the QR code in Passa on your other device. On a computer, it's under Pair with QR code.",
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
            if (allowed) {
                val shape = RoundedCornerShape(24.dp)
                Box(
                    Modifier
                        .fillMaxWidth()
                        .aspectRatio(1f)
                        .clip(shape)
                        .background(MaterialTheme.colorScheme.surfaceContainerHighest, shape),
                ) {
                    CameraPreview(Modifier.fillMaxSize()) { text ->
                        if (handled) {
                            return@CameraPreview
                        }
                        if (!text.startsWith("passa://")) {
                            message = "That's not a Passa QR code."
                            return@CameraPreview
                        }
                        handled = true
                        if (model.connectScanned(text) != null) {
                            onPaired()
                        } else {
                            message = model.lastError
                            model.lastError = null
                            handled = false
                        }
                    }
                    Viewfinder(MaterialTheme.colorScheme.primary, Modifier.fillMaxSize().padding(40.dp))
                }
            } else {
                Text("Passa needs the camera to scan a QR code. It only reads the code, and keeps no pictures.")
                Button(onClick = { ask.launch(Manifest.permission.CAMERA) }, modifier = Modifier.heightIn(min = 48.dp)) {
                    Text("Allow the camera")
                }
                if (asked) {
                    Text(
                        "If Android doesn't ask, allow the camera in Settings › Apps › Passa › Permissions.",
                        style = MaterialTheme.typography.bodyMedium,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
            }
            message?.let { Text(it, color = MaterialTheme.colorScheme.error) }
        }
    }
}

/** The back camera, reading QR codes; [onCode] runs on the main thread. */
@Composable
private fun CameraPreview(modifier: Modifier, onCode: (String) -> Unit) {
    val context = LocalContext.current
    val owner = LocalLifecycleOwner.current
    val analysisThread = remember { Executors.newSingleThreadExecutor() }
    val provider = remember { ProcessCameraProvider.getInstance(context) }
    DisposableEffect(Unit) {
        onDispose {
            if (provider.isDone) provider.get().unbindAll()
            analysisThread.shutdown()
        }
    }
    AndroidView(
        modifier = modifier,
        factory = { ctx ->
            // A TextureView, not the default SurfaceView: a SurfaceView draws
            // outside the rounded box, over the text above it.
            val view = PreviewView(ctx).apply {
                implementationMode = PreviewView.ImplementationMode.COMPATIBLE
                scaleType = PreviewView.ScaleType.FILL_CENTER
            }
            provider.addListener({
                val cameras = provider.get()
                val preview = Preview.Builder().build().also { it.surfaceProvider = view.surfaceProvider }
                val analysis = ImageAnalysis.Builder()
                    .setBackpressureStrategy(ImageAnalysis.STRATEGY_KEEP_ONLY_LATEST)
                    .build()
                    .also { it.setAnalyzer(analysisThread, QrAnalyzer { text -> view.post { onCode(text) } }) }
                cameras.unbindAll()
                cameras.bindToLifecycle(owner, CameraSelector.DEFAULT_BACK_CAMERA, preview, analysis)
            }, ContextCompat.getMainExecutor(ctx))
            view
        },
    )
}

/** Rounded corner brackets where the code goes (design canvas: "iOS: scan a QR code"). */
@Composable
private fun Viewfinder(color: Color, modifier: Modifier) {
    Canvas(modifier) {
        val stroke = 5.dp.toPx()
        val arm = size.minDimension * 0.18f
        val radius = 12.dp.toPx()
        val inset = stroke / 2
        val (l, t, r, b) = listOf(inset, inset, size.width - inset, size.height - inset)
        val path = Path().apply {
            // Each corner: along one edge, round the corner, along the other.
            moveTo(l, t + arm); lineTo(l, t + radius); quadraticTo(l, t, l + radius, t); lineTo(l + arm, t)
            moveTo(r - arm, t); lineTo(r - radius, t); quadraticTo(r, t, r, t + radius); lineTo(r, t + arm)
            moveTo(r, b - arm); lineTo(r, b - radius); quadraticTo(r, b, r - radius, b); lineTo(r - arm, b)
            moveTo(l + arm, b); lineTo(l + radius, b); quadraticTo(l, b, l, b - radius); lineTo(l, b - arm)
        }
        drawPath(path, color, style = Stroke(width = stroke, cap = StrokeCap.Round))
    }
}

/** Reads QR codes from the camera's brightness plane with ZXing. */
private class QrAnalyzer(private val onCode: (String) -> Unit) : ImageAnalysis.Analyzer {
    private val reader = MultiFormatReader().apply {
        setHints(mapOf(DecodeHintType.POSSIBLE_FORMATS to listOf(BarcodeFormat.QR_CODE)))
    }
    private var last: String? = null

    override fun analyze(image: ImageProxy) {
        image.use {
            val plane = it.planes[0]
            val buffer = plane.buffer
            val bytes = ByteArray(buffer.remaining()).also(buffer::get)
            val source = PlanarYUVLuminanceSource(bytes, plane.rowStride, it.height, 0, 0, it.width, it.height, false)
            try {
                val text = reader.decodeWithState(BinaryBitmap(HybridBinarizer(source))).text
                // The same code stays in view for a while: report it once.
                if (text != last) {
                    last = text
                    onCode(text)
                }
            } catch (e: NotFoundException) {
                // No code in this frame.
            } finally {
                reader.reset()
            }
        }
    }
}
