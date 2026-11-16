package app.passa.logic

import app.passa.core.CoreException
import app.passa.core.DeclineReason
import app.passa.core.Direction
import app.passa.core.FileFailure
import app.passa.core.OfferStatus
import app.passa.core.TransferError
import app.passa.core.TransferOutcome

/** How a transfer card looks: its icon and color family. */
enum class Severity { IN_PROGRESS, DONE, NEUTRAL, NEEDS_A_LOOK, FAILED }

/** The one follow-up action a card can offer. */
enum class FollowUp {
    NONE,

    /** Open the folder the files were saved in (Downloads › Passa). */
    SHOW_FILES,
    TRY_AGAIN,

    /** The phone may not be on the same Wi-Fi: show how to check. */
    NETWORK_HELP,
}

/** What a transfer card says. */
data class TransferText(
    val title: String,
    val detail: String,
    val severity: Severity,
    val followUp: FollowUp = FollowUp.NONE,
    /** The user ended it here (declined, cancelled): no need to tell them. */
    val byUser: Boolean = false,
)

/** A file that failed, from a FileFinished event. */
data class FailedFile(val path: String, val failure: FileFailure)

/** What happened to the files of a transfer, for its final card. */
data class TransferFacts(
    val direction: Direction,
    val deviceName: String,
    val fileCount: ULong,
    val totalSize: ULong,
    val elapsedSeconds: Double,
    val failedFiles: List<FailedFile>,
    /** Where received files went, as the user knows it: "Downloads › Passa". */
    val savedIn: String?,
)

/**
 * The words for every way a transfer ends, from the design canvas board
 * "Every way a transfer ends" (branddesign.md §11). The same as the Windows
 * app (Wording.cs) and PassaKit (Wording.swift), except where the platform
 * differs: a phone that can't reach a device is usually on another network
 * (mobile data, a guest Wi-Fi), not behind a firewall.
 */
object Wording {
    fun inProgress(direction: Direction, deviceName: String, what: String) = TransferText(
        if (direction == Direction.SENDING) "Sending to $deviceName" else "Receiving from $deviceName",
        what,
        Severity.IN_PROGRESS,
    )

    fun finished(facts: TransferFacts, outcome: TransferOutcome): TransferText {
        val device = facts.deviceName
        val sending = facts.direction == Direction.SENDING
        return when (outcome) {
            is TransferOutcome.Completed -> {
                val succeeded = outcome.filesSucceeded
                val failed = outcome.filesFailed
                if (failed == 0u) {
                    if (sending) {
                        TransferText("Sent ${Format.files(succeeded.toULong())} to $device", sizeAndTime(facts), Severity.DONE)
                    } else {
                        val detail = facts.savedIn?.let { "Saved in $it" } ?: sizeAndTime(facts)
                        TransferText("Received ${Format.files(succeeded.toULong())} from $device", detail, Severity.DONE, FollowUp.SHOW_FILES)
                    }
                } else {
                    val total = succeeded + failed
                    val title = if (sending) {
                        "Sent $succeeded of $total files to $device"
                    } else {
                        "Received $succeeded of $total files from $device"
                    }
                    TransferText(
                        title,
                        failedDetail(facts.failedFiles, failed.toInt()),
                        Severity.NEEDS_A_LOOK,
                        if (sending) FollowUp.TRY_AGAIN else FollowUp.SHOW_FILES,
                    )
                }
            }

            is TransferOutcome.Declined -> declined(facts, outcome.status, outcome.reason)

            is TransferOutcome.Cancelled -> {
                val title = when {
                    outcome.byPeer -> "$device cancelled the transfer"
                    sending -> "You cancelled sending to $device"
                    else -> "You cancelled receiving from $device"
                }
                TransferText(title, "", Severity.NEUTRAL, byUser = !outcome.byPeer)
            }

            is TransferOutcome.Failed -> failedText(outcome.error, device)
        }
    }

    private fun declined(facts: TransferFacts, status: OfferStatus, reason: DeclineReason): TransferText {
        val device = facts.deviceName
        if (facts.direction == Direction.RECEIVING) {
            return if (reason == DeclineReason.TIMEOUT) {
                TransferText("Files from $device weren't accepted in time", Format.files(facts.fileCount), Severity.NEUTRAL)
            } else {
                TransferText("You declined files from $device", Format.files(facts.fileCount), Severity.NEUTRAL, byUser = true)
            }
        }
        return when (status) {
            OfferStatus.INSUFFICIENT_SPACE -> TransferText(
                "$device doesn't have enough space",
                "These files need ${Format.size(facts.totalSize)}. Free up space on it, or send fewer files.",
                Severity.NEEDS_A_LOOK,
            )
            OfferStatus.BUSY -> TransferText("$device is busy", "Try again in a moment.", Severity.NEUTRAL, FollowUp.TRY_AGAIN)
            OfferStatus.INVALID_OFFER ->
                TransferText("$device couldn't accept these files", "Try sending them again.", Severity.FAILED, FollowUp.TRY_AGAIN)
            else -> when (reason) {
                DeclineReason.RATE_LIMITED ->
                    TransferText("$device is busy", "Try again in a moment.", Severity.NEUTRAL, FollowUp.TRY_AGAIN)
                DeclineReason.TIMEOUT ->
                    TransferText("$device didn't answer", "Nobody accepted the files in time.", Severity.NEUTRAL, FollowUp.TRY_AGAIN)
                else -> TransferText("$device declined", Format.files(facts.fileCount), Severity.NEUTRAL)
            }
        }
    }

    internal fun failedText(error: TransferError, device: String): TransferText = when (error) {
        TransferError.Unreachable -> TransferText(
            "Couldn't reach $device",
            "Make sure both devices are on the same Wi-Fi.",
            Severity.FAILED,
            FollowUp.NETWORK_HELP,
        )
        TransferError.IdentityMismatch -> TransferText(
            "This isn't the device you expected",
            "A different device answered as $device. For your safety, nothing was sent.",
            Severity.FAILED,
        )
        TransferError.ConnectionLost, TransferError.TimedOut -> TransferText(
            "The connection was lost",
            "Make sure both devices are still on the same Wi-Fi, then try again.",
            Severity.FAILED,
            FollowUp.TRY_AGAIN,
        )
        TransferError.OfferTooLarge ->
            TransferText("Too many files to send at once", "Send them in a few smaller groups.", Severity.FAILED)
        TransferError.NothingToSend ->
            TransferText("None of these files can be sent", "They may have been moved or deleted.", Severity.FAILED)
        is TransferError.ConnectFailed ->
            TransferText("Couldn't connect to $device", "It may have turned off receiving.", Severity.FAILED, FollowUp.TRY_AGAIN)
        is TransferError.Storage -> TransferText(
            "Couldn't read the files",
            "They may have been moved, or be open in another app.",
            Severity.FAILED,
            FollowUp.TRY_AGAIN,
        )
        TransferError.InvalidOffer ->
            TransferText("$device couldn't accept these files", "Try sending them again.", Severity.FAILED, FollowUp.TRY_AGAIN)
        else -> TransferText(
            "Something went wrong with $device",
            "Try again. If it keeps happening, update Passa on both devices.",
            Severity.FAILED,
            FollowUp.TRY_AGAIN,
        )
    }

    internal fun sizeAndTime(facts: TransferFacts): String {
        val seconds = maxOf(1, Math.round(facts.elapsedSeconds).toInt())
        val time = if (seconds < 60) "$seconds s" else "${(seconds + 30) / 60} min"
        return "${Format.size(facts.totalSize)} in $time"
    }

    internal fun failedDetail(failed: List<FailedFile>, count: Int): String {
        val first = failed.firstOrNull() ?: return if (count == 1) "1 file failed." else "$count files failed."
        // Offer paths always use "/".
        val name = first.path.substringAfterLast('/')
        val why = when (first.failure) {
            FileFailure.ReadFailed, FileFailure.SourceChanged -> "couldn't be read. It may have changed while sending."
            FileFailure.WriteFailed -> "couldn't be saved."
            FileFailure.HashMismatch, FileFailure.SizeMismatch -> "arrived damaged and was removed."
            else -> "failed."
        }
        val more = if (count > 1) " ${count - 1} more failed too." else ""
        return "$name $why$more"
    }

    /** A command that failed straight away, in words for the user. */
    fun message(error: Throwable): String = when (error) {
        is CoreException.InvalidArgument -> "That didn't work: ${error.detail}."
        is CoreException.UnknownDevice -> "That device isn't nearby any more."
        is CoreException.UnknownTransfer -> "That transfer has already ended."
        is CoreException.NotConnected ->
            "Passa needs to be connected to that device first. Send it something, or scan its QR code."
        is CoreException.Stopped -> "Passa has stopped. Close it and open it again."
        is CoreException.Identity -> "Passa couldn't load this device's identity: ${error.detail}."
        is CoreException.Storage -> "Passa couldn't save its settings: ${error.detail}."
        is CoreException.Network -> "Network problem: ${error.detail}."
        else -> error.message ?: error.toString()
    }
}
