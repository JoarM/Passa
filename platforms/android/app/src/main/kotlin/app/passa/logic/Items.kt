package app.passa.logic

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import app.passa.core.Device
import app.passa.core.DeviceType
import app.passa.core.Direction
import app.passa.core.SendItem
import app.passa.core.TrustState
import app.passa.core.TrustedDevice
import java.time.Instant
import java.time.LocalDate
import java.time.ZoneId
import java.time.format.DateTimeFormatter
import java.time.temporal.ChronoUnit
import java.util.Locale

/** A device in the device list. */
data class DeviceItem(
    val id: String,
    val name: String,
    val type: DeviceType,
    val trust: TrustState,
    val shortFingerprint: String,
) {
    constructor(device: Device) : this(device.id, device.name, device.deviceType, device.trust, device.shortFingerprint)

    val isTrusted: Boolean get() = trust == TrustState.TRUSTED
    val subtitle: String get() = Format.deviceSubtitle(type, trust, shortFingerprint)
}

/** A trusted or blocked device in settings. */
data class TrustedItem(
    val id: String,
    val name: String,
    val trust: TrustState,
    val shortFingerprint: String,
    /** "MFRG · trusted since 2 Nov 2026 · seen today". */
    val detail: String,
) {
    val isBlocked: Boolean get() = trust == TrustState.BLOCKED

    companion object {
        fun from(device: TrustedDevice, today: LocalDate = LocalDate.now(), zone: ZoneId = ZoneId.systemDefault()): TrustedItem {
            val since = date(device.sinceUnixMs, zone)
            val detail = if (device.trust == TrustState.BLOCKED) {
                "${device.shortFingerprint} · blocked since $since · its offers are declined without asking you"
            } else {
                "${device.shortFingerprint} · trusted since $since${lastSeen(device.lastSeenUnixMs, today, zone)}"
            }
            return TrustedItem(device.id, device.name, device.trust, device.shortFingerprint, detail)
        }

        /** "14 Nov 2026". English only for now (branddesign.md §11), so not the system's month names. */
        internal fun date(unixMs: Long, zone: ZoneId): String =
            DateTimeFormatter.ofPattern("d MMM yyyy", Locale.US).format(Instant.ofEpochMilli(unixMs).atZone(zone))

        internal fun lastSeen(unixMs: Long?, today: LocalDate, zone: ZoneId): String {
            unixMs ?: return ""
            val seen = Instant.ofEpochMilli(unixMs).atZone(zone).toLocalDate()
            return when (val days = ChronoUnit.DAYS.between(seen, today)) {
                in Long.MIN_VALUE..0L -> " · seen today"
                1L -> " · seen yesterday"
                else -> " · seen $days days ago"
            }
        }
    }
}

/** A transfer card, live while the transfer runs. */
class TransferItem(
    val id: String,
    val direction: Direction,
    val deviceName: String,
    /** The other device, when known: the receiver, or the sender of an offer. */
    val deviceId: String?,
    what: String,
    /** What was sent, so "Try again" can send it again. */
    val sentItems: List<SendItem> = emptyList(),
    /** What the card calls the sent items: "Notes.pdf", "3 items". */
    val sentWhat: String = what,
) {
    val startedAtNanos: Long = System.nanoTime()
    var fileCount: ULong = 0uL
    var totalSize: ULong = 0uL
    val failedFiles = mutableListOf<FailedFile>()

    /** A received offer the user hasn't answered yet: nothing to keep running for. */
    var waitingForAnswer: Boolean = false
        internal set
    var bytesDone: ULong = 0uL
        private set
    var bytesTotal: ULong = 0uL
        private set

    var title by mutableStateOf("")
        private set
    var detail by mutableStateOf("")
        private set
    var severity by mutableStateOf(Severity.IN_PROGRESS)
        private set
    var followUp by mutableStateOf(FollowUp.NONE)
        private set

    /** Declined or cancelled on this device. */
    var endedByUser: Boolean = false
        private set

    /** 0 to 1, or null before the first progress report. */
    var fraction by mutableStateOf<Float?>(null)
        private set
    var progressText by mutableStateOf("")
        private set
    var speedText by mutableStateOf("")
        private set

    /** "25 s left", or empty when unknown. */
    var timeLeftText by mutableStateOf("")
        private set

    init {
        apply(Wording.inProgress(direction, deviceName, what))
    }

    val isActive: Boolean get() = severity == Severity.IN_PROGRESS

    private var timeLeftSince = 0L

    internal fun progress(done: ULong, total: ULong, bytesPerSecond: ULong, now: Long = System.nanoTime()) {
        bytesDone = done
        bytesTotal = total
        fraction = if (total == 0uL) null else minOf(1f, (done.toDouble() / total.toDouble()).toFloat())
        progressText = "${Format.size(done)} of ${Format.size(total)}"
        // The estimate moves with every report: change it only every few seconds.
        val estimate = Format.timeLeft(done, total, bytesPerSecond)
        if (estimate.isEmpty() || timeLeftText.isEmpty() || now - timeLeftSince >= Format.TIME_LEFT_HOLD_NANOS) {
            if (estimate != timeLeftText) {
                timeLeftText = estimate
            }
            timeLeftSince = now
        }
        val left = timeLeftText
        speedText = if (left.isEmpty()) Format.speed(bytesPerSecond) else "${Format.speed(bytesPerSecond)} · $left"
    }

    internal fun apply(text: TransferText) {
        title = text.title
        detail = text.detail
        severity = text.severity
        followUp = text.followUp
        endedByUser = text.byUser
        if (text.severity != Severity.IN_PROGRESS) {
            fraction = null
            speedText = ""
            timeLeftText = ""
        }
    }
}

/** An offer waiting for the user's answer. */
data class OfferPrompt(
    val transferId: String,
    val senderId: String,
    val senderName: String,
    val shortFingerprint: String,
    val fileCount: ULong,
    val totalSize: ULong,
    val names: List<String>,
    /** Whether the sender is trusted already (then there's no "Trust…" button). */
    val senderTrusted: Boolean,
) {
    val title: String get() = "$senderName wants to send you ${Format.files(fileCount)}"
    val detail: String get() = "${Format.size(totalSize)} · Device code $shortFingerprint"
    val namesText: String get() = Format.names(names)
}

/** A verification code to show (protocol.md §7.3). */
data class VerificationPrompt(
    val deviceId: String,
    val deviceName: String,
    val code: String,
    val requestedByPeer: Boolean,
) {
    val groupedCode: String get() = Format.verificationCode(code)
}

/** What the app asks the user, one at a time. */
sealed class Prompt {
    data class Offer(val offer: OfferPrompt) : Prompt()
    data class Verification(val code: VerificationPrompt) : Prompt()
}
