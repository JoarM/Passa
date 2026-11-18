package app.passa.ui

import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.CheckCircle
import androidx.compose.material.icons.outlined.Close
import androidx.compose.material.icons.outlined.ErrorOutline
import androidx.compose.material.icons.outlined.FileDownload
import androidx.compose.material.icons.outlined.FileUpload
import androidx.compose.material.icons.outlined.Info
import androidx.compose.material.icons.outlined.MoreVert
import androidx.compose.material.icons.outlined.QrCode2
import androidx.compose.material.icons.outlined.Settings
import androidx.compose.material.icons.outlined.Shield
import androidx.compose.material.icons.outlined.WarningAmber
import androidx.compose.material.icons.outlined.WifiOff
import androidx.compose.material3.Button
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.ExtendedFloatingActionButton
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Scaffold
import androidx.compose.material3.SnackbarHost
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.Surface
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TopAppBar
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import app.passa.core.Direction
import app.passa.logic.AppModel
import app.passa.logic.DeviceItem
import app.passa.logic.FollowUp
import app.passa.logic.Severity
import app.passa.logic.TransferItem

/** What the home screen can ask the app to do outside the model. */
class HomeActions(
    val pickFilesFor: (DeviceItem?) -> Unit,
    val pickFolderFor: (DeviceItem) -> Unit,
    val openPair: () -> Unit,
    val openSettings: () -> Unit,
    val openDownloads: () -> Unit,
    val openWifiSettings: () -> Unit,
)

/** The design canvas boards "Android: devices" and "Android: not on Wi-Fi". */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun DevicesScreen(model: AppModel, onLocalNetwork: Boolean, snackbar: SnackbarHostState, actions: HomeActions) {
    Scaffold(
        topBar = {
            TopAppBar(
                title = {
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        PassaMark()
                        Spacer(Modifier.width(12.dp))
                        Text("Passa")
                    }
                },
                actions = {
                    IconButton(onClick = actions.openPair) {
                        Icon(Icons.Outlined.QrCode2, contentDescription = "Pair with a QR code")
                    }
                    IconButton(onClick = actions.openSettings) {
                        Icon(Icons.Outlined.Settings, contentDescription = "Settings")
                    }
                },
            )
        },
        floatingActionButton = {
            if (onLocalNetwork && model.devices.isNotEmpty()) {
                ExtendedFloatingActionButton(
                    onClick = { actions.pickFilesFor(null) },
                    icon = { Icon(Icons.Outlined.FileUpload, contentDescription = null) },
                    text = { Text("Send files") },
                    containerColor = MaterialTheme.colorScheme.primary,
                    contentColor = MaterialTheme.colorScheme.onPrimary,
                )
            }
        },
        snackbarHost = { SnackbarHost(snackbar) },
    ) { padding ->
        LazyColumn(
            Modifier.fillMaxSize(),
            contentPadding = PaddingValues(
                start = 16.dp,
                end = 16.dp,
                top = padding.calculateTopPadding() + 8.dp,
                bottom = padding.calculateBottomPadding() + 96.dp,
            ),
            verticalArrangement = Arrangement.spacedBy(2.dp),
        ) {
            items(model.transfers, key = { "t-" + it.id }) { item ->
                TransferCard(item, model, actions, Modifier.animateItem().padding(bottom = 8.dp))
            }

            if (!onLocalNetwork) {
                item { NotOnWifi(actions.openWifiSettings) }
            } else {
                item {
                    SectionTitle("Nearby devices", Modifier.padding(start = 16.dp, top = 16.dp, bottom = 8.dp))
                }
                if (model.devices.isEmpty()) {
                    item(key = "looking") { LookingForDevices(actions.openPair, Modifier.animateItem()) }
                } else {
                    items(model.devices, key = { "d-" + it.id }) { device ->
                        DeviceRow(
                            device,
                            model,
                            actions,
                            first = device == model.devices.first(),
                            last = device == model.devices.last(),
                            modifier = Modifier.animateItem(),
                        )
                    }
                    item {
                        Row(
                            Modifier.padding(start = 16.dp, top = 6.dp, end = 16.dp),
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            Text(
                                "Don't see a device? Open Passa on it too.",
                                style = MaterialTheme.typography.bodyMedium,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                                modifier = Modifier.weight(1f, fill = false),
                            )
                        }
                        TextButton(onClick = actions.openPair, modifier = Modifier.padding(start = 4.dp)) {
                            Text("Pair with a QR code")
                        }
                    }
                }
            }

            item { ReceivingCard(model, onLocalNetwork, Modifier.padding(top = 24.dp)) }
        }
    }
}

@Composable
fun SectionTitle(text: String, modifier: Modifier = Modifier) {
    Text(
        text,
        style = MaterialTheme.typography.titleSmall,
        color = MaterialTheme.colorScheme.onSurfaceVariant,
        modifier = modifier.semantics { heading() },
    )
}

@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun DeviceRow(
    device: DeviceItem,
    model: AppModel,
    actions: HomeActions,
    first: Boolean,
    last: Boolean,
    modifier: Modifier = Modifier,
) {
    var menu by remember { mutableStateOf(false) }
    val corner = 16.dp
    val shape = RoundedCornerShape(
        topStart = if (first) corner else 4.dp,
        topEnd = if (first) corner else 4.dp,
        bottomStart = if (last) corner else 4.dp,
        bottomEnd = if (last) corner else 4.dp,
    )
    Surface(modifier, shape = shape, color = MaterialTheme.colorScheme.surfaceContainer) {
        Row(
            Modifier
                .fillMaxWidth()
                .heightIn(min = 72.dp)
                .combinedClickable(
                    onClickLabel = "Send files to ${device.name}",
                    onClick = { actions.pickFilesFor(device) },
                    onLongClickLabel = "More options",
                    onLongClick = { menu = true },
                )
                .padding(start = 16.dp, end = 4.dp, top = 12.dp, bottom = 12.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            DeviceBadge(device.type)
            Spacer(Modifier.width(16.dp))
            Column(Modifier.weight(1f)) {
                Text(device.name, maxLines = 2, overflow = TextOverflow.Ellipsis)
                Row(verticalAlignment = Alignment.CenterVertically) {
                    if (device.isTrusted) {
                        Icon(
                            Icons.Outlined.Shield,
                            contentDescription = null,
                            tint = LocalStatusColors.current.success,
                            modifier = Modifier.size(14.dp),
                        )
                        Spacer(Modifier.width(4.dp))
                    }
                    Text(device.subtitle, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
                }
            }
            Box {
                IconButton(onClick = { menu = true }) {
                    Icon(Icons.Outlined.MoreVert, contentDescription = "More options for ${device.name}")
                }
                DropdownMenu(expanded = menu, onDismissRequest = { menu = false }) {
                    DropdownMenuItem(text = { Text("Send files") }, onClick = { menu = false; actions.pickFilesFor(device) })
                    DropdownMenuItem(text = { Text("Send a folder") }, onClick = { menu = false; actions.pickFolderFor(device) })
                    if (device.isTrusted) {
                        DropdownMenuItem(text = { Text("Remove trust") }, onClick = { menu = false; model.untrust(device.id) })
                    } else {
                        DropdownMenuItem(text = { Text("Trust ${device.name}…") }, onClick = { menu = false; model.trust(device.id) })
                    }
                    DropdownMenuItem(text = { Text("Block ${device.name}") }, onClick = { menu = false; model.block(device.id) })
                }
            }
        }
    }
}

/** No devices yet: searching, with what to try. */
@Composable
private fun LookingForDevices(openPair: () -> Unit, modifier: Modifier = Modifier) {
    Column(
        modifier
            .fillMaxWidth()
            .background(MaterialTheme.colorScheme.surfaceContainer, RoundedCornerShape(16.dp))
            .padding(20.dp),
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            androidx.compose.material3.CircularProgressIndicator(Modifier.size(20.dp), strokeWidth = 2.5.dp)
            Spacer(Modifier.width(12.dp))
            Text("Looking for devices…", fontWeight = FontWeight.Medium)
        }
        Text(
            "Open Passa on your other device, on the same Wi-Fi as this phone.",
            style = MaterialTheme.typography.bodyMedium,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
        TextButton(onClick = openPair, contentPadding = PaddingValues(0.dp)) { Text("Pair with a QR code") }
    }
}

/** The design canvas board "Android: not on Wi-Fi". */
@Composable
private fun NotOnWifi(openWifiSettings: () -> Unit) {
    Column(
        Modifier
            .fillMaxWidth()
            .padding(horizontal = 16.dp, vertical = 48.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(16.dp),
    ) {
        Icon(Icons.Outlined.WifiOff, contentDescription = null, tint = MaterialTheme.colorScheme.primary, modifier = Modifier.size(56.dp))
        Text("You're not on Wi-Fi", style = MaterialTheme.typography.headlineSmall, modifier = Modifier.semantics { heading() })
        Text(
            "Passa finds devices on the same Wi-Fi or network. Mobile data can't reach them.",
            textAlign = TextAlign.Center,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
        Button(onClick = openWifiSettings, modifier = Modifier.heightIn(min = 48.dp)) { Text("Open Wi-Fi settings") }
        Text(
            "Sharing this phone's hotspot? Devices connected to it can use Passa too.",
            textAlign = TextAlign.Center,
            style = MaterialTheme.typography.bodyMedium,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
    }
}

@Composable
private fun ReceivingCard(model: AppModel, onLocalNetwork: Boolean, modifier: Modifier = Modifier) {
    val detail = when {
        !model.receiving -> "Off: other devices can't see this phone or send to it. You can still send."
        !onLocalNetwork -> "On, but no one can see this phone until it's on Wi-Fi"
        else -> "Others see you as ${model.thisDeviceName}"
    }
    Row(
        modifier
            .fillMaxWidth()
            .background(MaterialTheme.colorScheme.surfaceContainerLow, RoundedCornerShape(16.dp))
            .padding(horizontal = 16.dp, vertical = 12.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Column(Modifier.weight(1f)) {
            Text("Receiving", fontWeight = FontWeight.Medium)
            Text(detail, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
        Spacer(Modifier.width(12.dp))
        Switch(
            checked = model.receiving,
            onCheckedChange = model::switchReceiving,
            modifier = Modifier.semantics { contentDescription = "Receiving" },
        )
    }
}

/** One transfer, live while it runs (design canvas: "Every way a transfer ends"). */
@Composable
fun TransferCard(item: TransferItem, model: AppModel, actions: HomeActions, modifier: Modifier = Modifier) {
    val status = LocalStatusColors.current
    val colors = MaterialTheme.colorScheme
    val (icon, tint, label) = when (item.severity) {
        Severity.IN_PROGRESS ->
            Triple(if (item.direction == Direction.SENDING) Icons.Outlined.FileUpload else Icons.Outlined.FileDownload, colors.primary, null)
        Severity.DONE -> Triple(Icons.Outlined.CheckCircle, status.success, "Done")
        Severity.NEUTRAL -> Triple(Icons.Outlined.Info, colors.onSurfaceVariant, null)
        Severity.NEEDS_A_LOOK -> Triple(Icons.Outlined.WarningAmber, status.warning, "Needs a look")
        Severity.FAILED -> Triple(Icons.Outlined.ErrorOutline, colors.error, "Failed")
    }
    Column(
        modifier
            .fillMaxWidth()
            .background(colors.surfaceContainer, RoundedCornerShape(16.dp))
            .padding(start = 16.dp, top = 12.dp, bottom = 12.dp, end = 4.dp)
            .semantics(mergeDescendants = true) { if (label != null) stateDescription = label },
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Box(
                Modifier
                    .size(40.dp)
                    .background(colors.primaryContainer, RoundedCornerShape(20.dp)),
                contentAlignment = Alignment.Center,
            ) {
                Icon(icon, contentDescription = null, tint = tint, modifier = Modifier.size(22.dp))
            }
            Spacer(Modifier.width(12.dp))
            Column(Modifier.weight(1f)) {
                Text(item.title, fontWeight = FontWeight.Medium)
                if (item.detail.isNotEmpty()) {
                    Text(item.detail, style = MaterialTheme.typography.bodyMedium, color = colors.onSurfaceVariant)
                }
            }
            if (item.isActive) {
                IconButton(onClick = { model.cancel(item) }) {
                    Icon(
                        Icons.Outlined.Close,
                        contentDescription = if (item.direction == Direction.SENDING) "Cancel sending to ${item.deviceName}" else "Cancel receiving from ${item.deviceName}",
                    )
                }
            } else {
                IconButton(onClick = { model.dismiss(item) }) {
                    Icon(Icons.Outlined.Close, contentDescription = "Dismiss")
                }
            }
        }
        // Only once bytes move: before that the card says what it's waiting for.
        val fraction = item.fraction
        if (item.isActive && fraction != null) {
            Column(Modifier.padding(end = 12.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                val progressLabel = if (item.direction == Direction.SENDING) "Sending progress" else "Receiving progress"
                // Progress arrives in steps; glide between them.
                val shown by animateFloatAsState(fraction, label = "progress")
                LinearProgressIndicator(
                    progress = { shown },
                    modifier = Modifier.fillMaxWidth().semantics { contentDescription = progressLabel },
                )
                Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween) {
                    Text(item.progressText, style = MaterialTheme.typography.bodySmall, color = colors.onSurfaceVariant)
                    Text(item.speedText, style = MaterialTheme.typography.bodySmall, color = colors.onSurfaceVariant)
                }
            }
        }
        when (item.followUp) {
            FollowUp.SHOW_FILES -> OutlinedButton(onClick = actions.openDownloads) { Text("Open folder") }
            FollowUp.TRY_AGAIN -> OutlinedButton(onClick = { model.retry(item) }) { Text("Try again") }
            FollowUp.NETWORK_HELP -> OutlinedButton(onClick = actions.openWifiSettings) { Text("Wi-Fi settings") }
            FollowUp.NONE -> Spacer(Modifier.height(0.dp))
        }
    }
}
