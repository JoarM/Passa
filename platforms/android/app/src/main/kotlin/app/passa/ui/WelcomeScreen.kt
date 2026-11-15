package app.passa.ui

import android.Manifest
import android.content.pm.PackageManager
import android.os.Build
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.Check
import androidx.compose.material.icons.outlined.NotificationsNone
import androidx.compose.material.icons.outlined.Wifi
import androidx.compose.material3.Button
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.core.content.ContextCompat
import app.passa.logic.AppModel

/**
 * The design canvas board "Android: welcome and permissions". Nothing
 * touches the network until "Continue".
 *
 * Android 13 and later ask for "Nearby devices" and notifications. Older
 * versions need neither: finding devices with mDNS doesn't need the
 * Location permission the board mentions, so Passa never asks for it.
 */
@Composable
fun WelcomeScreen(model: AppModel, onContinue: () -> Unit) {
    val context = LocalContext.current
    fun granted(permission: String) = ContextCompat.checkSelfPermission(context, permission) == PackageManager.PERMISSION_GRANTED
    val asks = Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU
    var nearby by remember { mutableStateOf(!asks || granted(Manifest.permission.NEARBY_WIFI_DEVICES)) }
    var notifications by remember { mutableStateOf(!asks || granted(Manifest.permission.POST_NOTIFICATIONS)) }
    val askNearby = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { nearby = it }
    val askNotifications = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { notifications = it }

    Surface(Modifier.fillMaxSize(), color = MaterialTheme.colorScheme.background) {
        Column(
            Modifier
                .safeDrawingPadding()
                .verticalScroll(rememberScrollState())
                .padding(horizontal = 24.dp, vertical = 32.dp),
            verticalArrangement = Arrangement.spacedBy(20.dp),
        ) {
            PassaMark(size = 120.dp, modifier = Modifier.align(Alignment.CenterHorizontally))
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                Text("Welcome to Passa", style = MaterialTheme.typography.headlineMedium, modifier = Modifier.semantics { heading() })
                Text(
                    "Send files to your other devices on the same Wi-Fi. No account, nothing goes through the internet.",
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }

            if (asks) {
                SectionTitle("Passa needs two permissions", Modifier.padding(top = 8.dp))
                Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
                    PermissionRow(Icons.Outlined.Wifi, "Nearby devices", "To find your devices on this Wi-Fi", nearby) {
                        askNearby.launch(Manifest.permission.NEARBY_WIFI_DEVICES)
                    }
                    PermissionRow(Icons.Outlined.NotificationsNone, "Notifications", "To ask before files arrive, and show progress", notifications) {
                        askNotifications.launch(Manifest.permission.POST_NOTIFICATIONS)
                    }
                }
                Text(
                    "You can change these later in Settings › Apps › Passa.",
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }

            Spacer(Modifier.heightIn(min = 24.dp))
            Text(
                "This phone appears as ${model.thisDeviceName}. You can change it in Settings.",
                textAlign = TextAlign.Center,
                style = MaterialTheme.typography.bodyMedium,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                modifier = Modifier.fillMaxWidth(),
            )
            Button(onClick = onContinue, modifier = Modifier.fillMaxWidth().heightIn(min = 48.dp)) { Text("Continue") }
        }
    }
}

@Composable
private fun PermissionRow(icon: ImageVector, title: String, detail: String, allowed: Boolean, onAllow: () -> Unit) {
    Row(
        Modifier
            .fillMaxWidth()
            .background(MaterialTheme.colorScheme.surfaceContainer, RoundedCornerShape(16.dp))
            .padding(16.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Icon(icon, contentDescription = null, tint = MaterialTheme.colorScheme.onPrimaryContainer)
        Spacer(Modifier.width(16.dp))
        Column(Modifier.weight(1f)) {
            Text(title, fontWeight = FontWeight.Medium)
            Text(detail, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
        Spacer(Modifier.width(8.dp))
        if (allowed) {
            Row(
                Modifier
                    .background(LocalStatusColors.current.success.copy(alpha = 0.15f), RoundedCornerShape(8.dp))
                    .padding(horizontal = 12.dp, vertical = 6.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Icon(Icons.Outlined.Check, contentDescription = null, tint = LocalStatusColors.current.success, modifier = Modifier.size(16.dp))
                Spacer(Modifier.width(4.dp))
                Text("Allowed", style = MaterialTheme.typography.labelLarge)
            }
        } else {
            Button(onClick = onAllow) { Text("Allow") }
        }
    }
}
