package app.passa.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.Close
import androidx.compose.material.icons.outlined.Folder
import androidx.compose.material.icons.outlined.Shield
import androidx.compose.material3.Button
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.SheetValue
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import app.passa.core.DeviceType
import app.passa.logic.AppModel
import app.passa.logic.DeviceItem
import app.passa.logic.Format
import app.passa.logic.OfferPrompt
import app.passa.logic.VerificationPrompt
import app.passa.platform.Picked

/**
 * The design canvas board "Android: incoming offer". It can't be swiped
 * away: the sender waits for a real answer.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun OfferSheet(offer: OfferPrompt, model: AppModel, freeSpace: Long?) {
    val state = rememberModalBottomSheetState(skipPartiallyExpanded = true, confirmValueChange = { it != SheetValue.Hidden })
    ModalBottomSheet(onDismissRequest = {}, sheetState = state) {
        Column(
            Modifier
                .padding(horizontal = 24.dp)
                .padding(bottom = 24.dp)
                .verticalScroll(rememberScrollState()),
            verticalArrangement = Arrangement.spacedBy(16.dp),
        ) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                DeviceBadge(DeviceType.UNSPECIFIED, size = 56.dp)
                Spacer(Modifier.width(16.dp))
                Column {
                    Text(offer.title, style = MaterialTheme.typography.titleLarge, modifier = Modifier.semantics { heading() })
                    Text(offer.detail, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
                }
            }
            Row(
                Modifier
                    .fillMaxWidth()
                    .background(MaterialTheme.colorScheme.surfaceContainer, RoundedCornerShape(16.dp))
                    .padding(horizontal = 16.dp, vertical = 14.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Icon(Icons.Outlined.Folder, contentDescription = null, tint = MaterialTheme.colorScheme.onSurfaceVariant)
                Spacer(Modifier.width(14.dp))
                Text(offer.namesText, modifier = Modifier.weight(1f))
                Spacer(Modifier.width(8.dp))
                Text(Format.files(offer.fileCount), style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
            val savedTo = buildString {
                model.savedInText?.let { append("Saved to $it") }
                freeSpace?.let { append(" · ${Format.size(it.toULong())} free") }
            }
            if (savedTo.isNotEmpty()) {
                Text(savedTo, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
            Column(verticalArrangement = Arrangement.spacedBy(10.dp), modifier = Modifier.padding(top = 8.dp)) {
                Button(onClick = { model.respond(offer, accept = true) }, modifier = Modifier.fillMaxWidth().heightIn(min = 48.dp)) {
                    Text("Accept")
                }
                OutlinedButton(onClick = { model.respond(offer, accept = false) }, modifier = Modifier.fillMaxWidth().heightIn(min = 48.dp)) {
                    Text("Decline")
                }
                if (!offer.senderTrusted) {
                    TextButton(onClick = { model.trustFromOffer(offer) }, modifier = Modifier.fillMaxWidth().heightIn(min = 48.dp)) {
                        Text("Trust ${offer.senderName}…")
                    }
                }
            }
        }
    }
}

/**
 * The design canvas board "Android: verification code": full screen, so
 * the code is big enough to compare across a room.
 */
@Composable
fun VerificationScreen(prompt: VerificationPrompt, model: AppModel) {
    Dialog(
        onDismissRequest = { model.answerVerification(matched = false) },
        properties = DialogProperties(usePlatformDefaultWidth = false, decorFitsSystemWindows = false),
    ) {
        Surface(Modifier.fillMaxSize(), color = MaterialTheme.colorScheme.background) {
            Column(
                Modifier
                    .statusBarsPadding()
                    .navigationBarsPadding()
                    .padding(horizontal = 24.dp, vertical = 8.dp)
                    .verticalScroll(rememberScrollState()),
                horizontalAlignment = Alignment.CenterHorizontally,
                verticalArrangement = Arrangement.spacedBy(20.dp),
            ) {
                Row(Modifier.fillMaxWidth()) {
                    IconButton(onClick = { model.answerVerification(matched = false) }) {
                        Icon(Icons.Outlined.Close, contentDescription = "Close")
                    }
                }
                PassaMark(size = 96.dp)
                Text(
                    if (prompt.requestedByPeer) "${prompt.deviceName} wants to trust this phone" else "Trust ${prompt.deviceName}?",
                    style = MaterialTheme.typography.headlineSmall,
                    fontWeight = FontWeight.Medium,
                    textAlign = TextAlign.Center,
                    modifier = Modifier.semantics { heading() },
                )
                Text(
                    if (prompt.requestedByPeer) {
                        "Check that ${prompt.deviceName} shows the same code, and answer there."
                    } else {
                        "Check that both screens show the same code."
                    },
                    textAlign = TextAlign.Center,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
                Column(
                    Modifier
                        .fillMaxWidth()
                        .background(MaterialTheme.colorScheme.surfaceContainer, RoundedCornerShape(28.dp))
                        .padding(vertical = 32.dp),
                    horizontalAlignment = Alignment.CenterHorizontally,
                    verticalArrangement = Arrangement.spacedBy(6.dp),
                ) {
                    Text("Verification code", style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
                    Text(
                        prompt.groupedCode,
                        fontSize = 56.sp,
                        fontWeight = FontWeight.Medium,
                        letterSpacing = 6.sp,
                        // Read digit by digit, not as "four hundred eighty-two".
                        modifier = Modifier.semantics { contentDescription = prompt.code.toList().joinToString(" ") },
                    )
                }
                if (prompt.requestedByPeer) {
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        CircularProgressIndicator(Modifier.size(20.dp), strokeWidth = 2.5.dp)
                        Spacer(Modifier.width(10.dp))
                        Text("Waiting for ${prompt.deviceName}…", color = MaterialTheme.colorScheme.onSurfaceVariant)
                    }
                    InfoBox("If the codes match, ${prompt.deviceName} will accept files from you without asking. Nothing changes on this phone.")
                } else {
                    Text("Does ${prompt.deviceName} show the same code?", fontWeight = FontWeight.Medium, textAlign = TextAlign.Center)
                    Column(Modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(10.dp)) {
                        Button(onClick = { model.answerVerification(matched = true) }, modifier = Modifier.fillMaxWidth().heightIn(min = 48.dp)) {
                            Text("Yes, it matches")
                        }
                        OutlinedButton(onClick = { model.answerVerification(matched = false) }, modifier = Modifier.fillMaxWidth().heightIn(min = 48.dp)) {
                            Text("No")
                        }
                    }
                    InfoBox("Trusted devices can send to you without asking. You can remove trust at any time in Settings.")
                }
            }
        }
    }
}

@Composable
private fun InfoBox(text: String) {
    Row(
        Modifier
            .fillMaxWidth()
            .background(MaterialTheme.colorScheme.surfaceContainer, RoundedCornerShape(16.dp))
            .padding(16.dp),
    ) {
        Icon(Icons.Outlined.Shield, contentDescription = null, tint = LocalStatusColors.current.success)
        Spacer(Modifier.width(14.dp))
        Text(text, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
    }
}

/** "Send files" without a device yet: files are picked, now pick where they go. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun DeviceChooserSheet(
    picked: Picked,
    devices: List<DeviceItem>,
    note: String?,
    onChoose: (DeviceItem) -> Unit,
    onDismiss: () -> Unit,
) {
    ModalBottomSheet(onDismissRequest = onDismiss) {
        Column(Modifier.padding(bottom = 24.dp)) {
            Text(
                "Send ${picked.what} to",
                style = MaterialTheme.typography.titleLarge,
                modifier = Modifier
                    .padding(horizontal = 24.dp)
                    .padding(top = 8.dp)
                    .semantics { heading() },
            )
            Text(
                Format.size(picked.totalSize),
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                modifier = Modifier.padding(horizontal = 24.dp).padding(bottom = 8.dp),
            )
            if (note != null) {
                Text(note, modifier = Modifier.padding(horizontal = 24.dp, vertical = 8.dp))
            }
            if (devices.isEmpty()) {
                Text(
                    "No devices nearby right now.",
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    modifier = Modifier.padding(24.dp),
                )
            }
            for (device in devices) {
                Row(
                    Modifier
                        .fillMaxWidth()
                        .heightIn(min = 72.dp)
                        .clickable { onChoose(device) }
                        .padding(horizontal = 24.dp, vertical = 12.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    DeviceBadge(device.type)
                    Spacer(Modifier.width(16.dp))
                    Column {
                        Text(device.name)
                        Text(device.subtitle, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
                    }
                }
            }
        }
    }
}
