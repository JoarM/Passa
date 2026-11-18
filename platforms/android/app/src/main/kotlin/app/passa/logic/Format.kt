package app.passa.logic

import app.passa.core.DeviceType
import app.passa.core.TrustState
import java.util.Locale

/**
 * Numbers and labels shown in the UI, the same on every platform
 * (PassaKit's Format.swift, Passa.Windows' Format.cs).
 */
object Format {
    private val units = listOf("B", "KB", "MB", "GB", "TB")

    /** "1.5 MB", "320 KB", "12 B". Decimal units, like passa-cli. */
    fun size(bytes: ULong): String {
        var value = bytes.toDouble()
        var unit = 0
        while (value >= 1000 && unit < units.size - 1) {
            value /= 1000
            unit += 1
        }
        if (unit == 0) {
            return "$bytes B"
        }
        // Locale.ROOT: always a decimal point (English only for now, branddesign.md §11).
        return if (value < 10) {
            String.format(Locale.ROOT, "%.1f %s", value, units[unit])
        } else {
            String.format(Locale.ROOT, "%.0f %s", value, units[unit])
        }
    }

    /** "112.4 MB/s". */
    fun speed(bytesPerSecond: ULong): String {
        val mb = bytesPerSecond.toDouble() / 1_000_000
        return if (mb >= 1) {
            String.format(Locale.ROOT, "%.1f MB/s", mb)
        } else {
            String.format(Locale.ROOT, "%.0f KB/s", bytesPerSecond.toDouble() / 1000)
        }
    }

    /**
     * "8 s left", "About 25 s left" (in steps of 5 s), "About 3 min left",
     * or empty when unknown.
     */
    fun timeLeft(done: ULong, total: ULong, bytesPerSecond: ULong): String {
        if (bytesPerSecond == 0uL || done >= total) {
            return ""
        }
        val seconds = (total - done) / bytesPerSecond
        if (seconds < 10uL) {
            return "${maxOf(seconds, 1uL)} s left"
        }
        if (seconds < 58uL) {
            return "About ${(seconds + 2uL) / 5uL * 5uL} s left"
        }
        return "About ${(seconds + 30uL) / 60uL} min left"
    }

    /** How long a time left stays on screen before it changes, so it can be read. */
    const val TIME_LEFT_HOLD_NANOS = 5_000_000_000L

    /** "3 files", "1 file". */
    fun files(count: ULong): String = if (count == 1uL) "1 file" else "$count files"

    /**
     * What a share is called: the file's name, or "3 images", "2 videos",
     * "4 files".
     *
     * @param types the MIME types, null where unknown.
     */
    fun sharedWhat(names: List<String>, types: List<String?>): String {
        names.singleOrNull()?.let { return it }
        val count = names.size
        return when {
            types.isNotEmpty() && types.all { it?.startsWith("image/") == true } -> "$count images"
            types.isNotEmpty() && types.all { it?.startsWith("video/") == true } -> "$count videos"
            else -> files(count.toULong())
        }
    }

    fun deviceType(type: DeviceType): String = when (type) {
        DeviceType.DESKTOP -> "Desktop"
        DeviceType.LAPTOP -> "Laptop"
        DeviceType.PHONE -> "Phone"
        DeviceType.TABLET -> "Tablet"
        else -> "Device"
    }

    /** The second line of a device: "Trusted · K7QX" or "Phone · PZ4D". */
    fun deviceSubtitle(type: DeviceType, trust: TrustState, shortFingerprint: String): String =
        if (trust == TrustState.TRUSTED) "Trusted · $shortFingerprint" else "${deviceType(type)} · $shortFingerprint"

    /**
     * The top-level names in an offer: "Holiday.jpg, Beach.jpg and Notes.pdf",
     * or "A, B, C and more" when there are more than three. (A folder is one
     * name, however many files it holds.)
     */
    fun names(names: List<String>): String = when {
        names.isEmpty() -> ""
        names.size > 3 -> names.take(3).joinToString(", ") + " and more"
        names.size == 1 -> names[0]
        else -> names.dropLast(1).joinToString(", ") + " and " + names.last()
    }

    /** "482 913": two groups, easy to compare (branddesign.md §8). */
    fun verificationCode(code: String): String =
        if (code.length == 6) "${code.take(3)} ${code.takeLast(3)}" else code

    /**
     * The last part of a path: "Passa" for "/storage/emulated/0/Download/Passa/".
     * Takes "\" too, for the unit tests on Windows.
     */
    fun lastComponent(path: String): String = path.trimEnd('/', '\\').substringAfterLast('/').substringAfterLast('\\')
}
