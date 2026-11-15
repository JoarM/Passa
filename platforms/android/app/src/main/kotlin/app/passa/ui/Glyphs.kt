package app.passa.ui

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.Block
import androidx.compose.material.icons.outlined.Computer
import androidx.compose.material.icons.outlined.Devices
import androidx.compose.material.icons.outlined.Laptop
import androidx.compose.material.icons.outlined.Smartphone
import androidx.compose.material.icons.outlined.TabletAndroid
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.FilterQuality
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import app.passa.core.DeviceType
import com.google.zxing.BarcodeFormat
import com.google.zxing.EncodeHintType
import com.google.zxing.qrcode.QRCodeWriter
import com.google.zxing.qrcode.decoder.ErrorCorrectionLevel
import android.graphics.Bitmap
import android.graphics.Color as AndroidColor

/**
 * The arc mark (branddesign.md §5): two dots joined by a high arc, with the
 * Ember dot at the top. [lift] moves the Ember dot along the arc, from 0
 * (leaving) to 1 (arriving); 0.5 is the top.
 */
@Composable
fun PassaMark(modifier: Modifier = Modifier, size: Dp = 28.dp, lift: Float = 0.5f, ink: Color = LocalStatusColors.current.ink) {
    val ember = LocalStatusColors.current.ember
    Canvas(modifier.size(size)) {
        val s = this.size.width / 100f
        val start = Offset(16 * s, 78 * s)
        val control = Offset(50 * s, -10 * s)
        val end = Offset(84 * s, 78 * s)
        val arc = Path().apply {
            moveTo(start.x, start.y)
            quadraticTo(control.x, control.y, end.x, end.y)
        }
        drawPath(arc, ink, style = Stroke(width = 7 * s, cap = StrokeCap.Round))
        drawCircle(ink, 9 * s, start)
        drawCircle(ink, 9 * s, end)
        // A point on the quadratic curve.
        val t = lift.coerceIn(0f, 1f)
        val u = 1 - t
        val dot = Offset(
            u * u * start.x + 2 * u * t * control.x + t * t * end.x,
            u * u * start.y + 2 * u * t * control.y + t * t * end.y,
        )
        drawCircle(ember, 14 * s, dot)
    }
}

fun deviceIcon(type: DeviceType): ImageVector = when (type) {
    DeviceType.PHONE -> Icons.Outlined.Smartphone
    DeviceType.TABLET -> Icons.Outlined.TabletAndroid
    DeviceType.LAPTOP -> Icons.Outlined.Laptop
    DeviceType.DESKTOP -> Icons.Outlined.Computer
    else -> Icons.Outlined.Devices
}

/** A device's icon in a tinted circle, as on the Android boards. */
@Composable
fun DeviceBadge(type: DeviceType, blocked: Boolean = false, size: Dp = 40.dp) {
    val colors = MaterialTheme.colorScheme
    Box(
        Modifier
            .size(size)
            .background(if (blocked) colors.surfaceContainerHighest else colors.primaryContainer, CircleShape),
        contentAlignment = Alignment.Center,
    ) {
        Icon(
            if (blocked) Icons.Outlined.Block else deviceIcon(type),
            contentDescription = null,
            tint = if (blocked) colors.onSurfaceVariant else colors.onPrimaryContainer,
            modifier = Modifier.size(size * 0.55f),
        )
    }
}

/** A QR code, black on white whatever the theme, so every camera reads it. */
@Composable
fun QrCode(text: String, contentDescription: String, modifier: Modifier = Modifier, size: Dp = 220.dp) {
    val bitmap = remember(text) { qrBitmap(text) }
    Box(
        modifier
            .background(Color.White, RoundedCornerShape(16.dp))
            .padding(16.dp),
    ) {
        Image(
            bitmap,
            contentDescription,
            modifier = Modifier.size(size),
            filterQuality = FilterQuality.None,
        )
    }
}

private fun qrBitmap(text: String): ImageBitmap {
    val hints = mapOf(EncodeHintType.ERROR_CORRECTION to ErrorCorrectionLevel.M, EncodeHintType.MARGIN to 0)
    val matrix = QRCodeWriter().encode(text, BarcodeFormat.QR_CODE, 0, 0, hints)
    val pixels = IntArray(matrix.width * matrix.height) { i ->
        if (matrix.get(i % matrix.width, i / matrix.width)) AndroidColor.BLACK else AndroidColor.WHITE
    }
    return Bitmap.createBitmap(pixels, matrix.width, matrix.height, Bitmap.Config.ARGB_8888).asImageBitmap()
}
