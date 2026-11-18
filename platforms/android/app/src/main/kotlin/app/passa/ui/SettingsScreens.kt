package app.passa.ui

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.outlined.KeyboardArrowRight
import androidx.compose.material.icons.outlined.Block
import androidx.compose.material.icons.outlined.MoreVert
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.unit.dp
import app.passa.BuildConfig
import app.passa.core.DeviceType
import app.passa.core.coreVersion
import app.passa.logic.AppModel
import app.passa.logic.TrustedItem

@Composable
fun SettingsScreen(
    model: AppModel,
    inBackground: Boolean,
    onInBackground: (Boolean) -> Unit,
    onTrusted: () -> Unit,
    onBack: () -> Unit,
) {
    val context = LocalContext.current
    val focus = LocalFocusManager.current
    var name by rememberSaveable { mutableStateOf(model.thisDeviceName) }
    SubScreen("Settings", onBack) { modifier ->
        Column(modifier, verticalArrangement = Arrangement.spacedBy(20.dp)) {
            OutlinedTextField(
                value = name,
                onValueChange = { name = it },
                label = { Text("Device name") },
                supportingText = { Text("What others see in their device list") },
                singleLine = true,
                keyboardOptions = KeyboardOptions(imeAction = ImeAction.Done),
                keyboardActions = KeyboardActions(onDone = { model.rename(name); focus.clearFocus() }),
                modifier = Modifier
                    .fillMaxWidth()
                    .onFocusChanged { if (!it.isFocused) model.rename(name) },
            )

            Row(verticalAlignment = Alignment.CenterVertically) {
                Column(Modifier.weight(1f)) {
                    Text("Receiving", fontWeight = FontWeight.Medium)
                    Text(
                        "When off, Passa isn't visible on the network and nobody can send to you",
                        style = MaterialTheme.typography.bodyMedium,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
                Spacer(Modifier.width(12.dp))
                Switch(
                    checked = model.receiving,
                    onCheckedChange = model::switchReceiving,
                    modifier = Modifier.semantics { contentDescription = "Receiving" },
                )
            }

            Row(verticalAlignment = Alignment.CenterVertically) {
                Column(Modifier.weight(1f)) {
                    Text("Receive with Passa closed", fontWeight = FontWeight.Medium)
                    Text(
                        if (inBackground) {
                            "Others can send to you any time. Android shows a notification while this is on."
                        } else {
                            "Off: others see this phone only while Passa is open"
                        },
                        style = MaterialTheme.typography.bodyMedium,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
                Spacer(Modifier.width(12.dp))
                Switch(
                    checked = inBackground && model.receiving,
                    onCheckedChange = onInBackground,
                    enabled = model.receiving,
                    modifier = Modifier.semantics { contentDescription = "Receive with Passa closed" },
                )
            }

            Setting("Received files", model.savedInText ?: "Downloads")

            Column {
                Text("Identity", fontWeight = FontWeight.Medium)
                Text(
                    "Others can check this when they trust you",
                    style = MaterialTheme.typography.bodyMedium,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
                Text(model.fingerprint, fontFamily = FontFamily.Monospace, modifier = Modifier.padding(top = 4.dp))
            }

            ThisPhonesAddress(model, context)

            HorizontalDivider()
            Row(
                Modifier
                    .fillMaxWidth()
                    .heightIn(min = 56.dp)
                    .clickable(onClick = onTrusted),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Column(Modifier.weight(1f)) {
                    Text("Trusted and blocked devices", fontWeight = FontWeight.Medium)
                    val trusted = model.trustedDevices.count { !it.isBlocked }
                    val blocked = model.trustedDevices.count { it.isBlocked }
                    Text(
                        "$trusted trusted · $blocked blocked",
                        style = MaterialTheme.typography.bodyMedium,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
                Icon(Icons.AutoMirrored.Outlined.KeyboardArrowRight, contentDescription = null)
            }
            HorizontalDivider()

            Text(
                "Passa ${BuildConfig.VERSION_NAME} · Core ${coreVersion()}",
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
    }
}

@Composable
private fun Setting(title: String, value: String) {
    Column {
        Text(title, fontWeight = FontWeight.Medium)
        Text(value, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
    }
}

/** The design canvas board "Android: trusted and blocked devices". */
@Composable
fun TrustedScreen(model: AppModel, onBack: () -> Unit) {
    var blocking by remember { mutableStateOf<TrustedItem?>(null) }
    val trusted = model.trustedDevices.filter { !it.isBlocked }
    val blocked = model.trustedDevices.filter { it.isBlocked }
    SubScreen("Trusted and blocked", onBack) { modifier ->
        Column(modifier) {
            SectionTitle("Trusted")
            Text(
                "These can send to this phone without asking.",
                style = MaterialTheme.typography.bodyMedium,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                modifier = Modifier.padding(top = 4.dp, bottom = 8.dp),
            )
            if (trusted.isEmpty()) {
                Text("No trusted devices yet.", modifier = Modifier.padding(vertical = 12.dp))
            }
            for (device in trusted) {
                TrustedRow(device) {
                    var menu by remember { mutableStateOf(false) }
                    Box {
                        IconButton(onClick = { menu = true }) {
                            Icon(Icons.Outlined.MoreVert, contentDescription = "More options for ${device.name}")
                        }
                        DropdownMenu(expanded = menu, onDismissRequest = { menu = false }) {
                            DropdownMenuItem(text = { Text("Remove trust") }, onClick = { menu = false; model.untrust(device.id) })
                            DropdownMenuItem(text = { Text("Block") }, onClick = { menu = false; blocking = device })
                        }
                    }
                }
            }

            SectionTitle("Blocked", Modifier.padding(top = 20.dp))
            Text(
                "Their offers are declined without asking you.",
                style = MaterialTheme.typography.bodyMedium,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                modifier = Modifier.padding(top = 4.dp, bottom = 8.dp),
            )
            if (blocked.isEmpty()) {
                Text("No blocked devices.", modifier = Modifier.padding(vertical = 12.dp))
            }
            for (device in blocked) {
                TrustedRow(device) {
                    TextButton(onClick = { model.untrust(device.id) }) { Text("Unblock") }
                }
            }
        }
    }

    blocking?.let { device ->
        AlertDialog(
            onDismissRequest = { blocking = null },
            icon = { Icon(Icons.Outlined.Block, contentDescription = null) },
            title = { Text("Block ${device.name}?") },
            text = {
                Text(
                    "${device.name} won't be able to send you files: its offers are declined automatically, and you won't see them. " +
                        "You can unblock it here at any time.",
                )
            },
            confirmButton = {
                TextButton(onClick = { model.block(device.id); blocking = null }) {
                    Text("Block", color = MaterialTheme.colorScheme.error)
                }
            },
            dismissButton = { TextButton(onClick = { blocking = null }) { Text("Cancel") } },
        )
    }
}

@Composable
private fun TrustedRow(device: TrustedItem, trailing: @Composable () -> Unit) {
    Row(
        Modifier
            .fillMaxWidth()
            .heightIn(min = 72.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        DeviceBadge(DeviceType.UNSPECIFIED, blocked = device.isBlocked)
        Spacer(Modifier.width(16.dp))
        Column(Modifier.weight(1f)) {
            Text(device.name)
            Text(device.detail, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
        trailing()
    }
}
