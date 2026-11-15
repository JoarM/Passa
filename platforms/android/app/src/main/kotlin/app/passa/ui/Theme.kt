package app.passa.ui

import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.graphics.Color

/**
 * Passa's colors from branddesign.md §7 and the Android boards on the design
 * canvas. Built from Ember, the same on every phone: no dynamic color (§7,
 * "Accent color and platform theming"). Light and dark follow the system.
 */
private val Light = lightColorScheme(
    primary = Color(0xFFB8441C), // Ember Deep: 5.4:1 on white
    onPrimary = Color(0xFFFFFFFF),
    primaryContainer = Color(0xFFFDDCCF),
    onPrimaryContainer = Color(0xFF8F3414),
    secondaryContainer = Color(0xFFFDDCCF),
    onSecondaryContainer = Color(0xFF8F3414),
    background = Color(0xFFFFF8F5),
    onBackground = Color(0xFF1F1A24), // Ink
    surface = Color(0xFFFFF8F5),
    onSurface = Color(0xFF1F1A24),
    surfaceVariant = Color(0xFFF7ECE8),
    onSurfaceVariant = Color(0xFF5E5357),
    surfaceContainerLowest = Color(0xFFFFFFFF),
    surfaceContainerLow = Color(0xFFFBF1ED),
    surfaceContainer = Color(0xFFF7ECE8),
    surfaceContainerHigh = Color(0xFFF3E6E1),
    surfaceContainerHighest = Color(0xFFEFE0DA),
    outline = Color(0xFF85736E),
    outlineVariant = Color(0xFFE2D3C6),
    error = Color(0xFFC62828),
    onError = Color(0xFFFFFFFF),
    errorContainer = Color(0xFFFCE4E2),
    onErrorContainer = Color(0xFF8C1D18),
)

private val Dark = darkColorScheme(
    primary = Color(0xFFFF8A5C), // Ember Light: 7.6:1 on Night
    onPrimary = Color(0xFF1F1A24),
    primaryContainer = Color(0xFF3A2A28),
    onPrimaryContainer = Color(0xFFFF8A5C),
    secondaryContainer = Color(0xFF3A2A28),
    onSecondaryContainer = Color(0xFFFFAD8A),
    background = Color(0xFF1A1720), // Night
    onBackground = Color(0xFFF3EEE9),
    surface = Color(0xFF1A1720),
    onSurface = Color(0xFFF3EEE9),
    surfaceVariant = Color(0xFF26222D),
    onSurfaceVariant = Color(0xFFC9C2CE),
    surfaceContainerLowest = Color(0xFF141217),
    surfaceContainerLow = Color(0xFF211E27),
    surfaceContainer = Color(0xFF26222D), // Night Surface
    surfaceContainerHigh = Color(0xFF2E2935),
    surfaceContainerHighest = Color(0xFF3A3440),
    outline = Color(0xFF9A90A0),
    outlineVariant = Color(0xFF3A3440),
    error = Color(0xFFFF8A80),
    onError = Color(0xFF1A1720),
    errorContainer = Color(0xFF4A2326),
    onErrorContainer = Color(0xFFFFDAD6),
)

/** Colors Material 3 doesn't have: success and warning (branddesign.md §7). */
@Immutable
data class StatusColors(val success: Color, val warning: Color, val ember: Color, val ink: Color)

private val LightStatus = StatusColors(Color(0xFF2E7D5B), Color(0xFF8A6100), Color(0xFFF2683C), Color(0xFF1F1A24))
private val DarkStatus = StatusColors(Color(0xFF5CC495), Color(0xFFF2B84B), Color(0xFFFF8A5C), Color(0xFFF3EEE9))

val LocalStatusColors = staticCompositionLocalOf { LightStatus }

@Composable
fun PassaTheme(content: @Composable () -> Unit) {
    val dark = isSystemInDarkTheme()
    androidx.compose.runtime.CompositionLocalProvider(LocalStatusColors provides if (dark) DarkStatus else LightStatus) {
        MaterialTheme(colorScheme = if (dark) Dark else Light, content = content)
    }
}
