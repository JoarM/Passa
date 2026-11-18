package app.passa.logic

import app.passa.core.CoreException
import app.passa.core.DeclineReason
import app.passa.core.DeviceType
import app.passa.core.Direction
import app.passa.core.FileFailure
import app.passa.core.OfferStatus
import app.passa.core.TransferError
import app.passa.core.TransferOutcome
import app.passa.core.TrustState
import app.passa.core.TrustedDevice
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import java.time.LocalDate
import java.time.ZoneOffset

/**
 * The same expectations as PassaKit's LogicTests.swift and the Windows app's
 * LogicTests.cs: every app says the same things.
 */
class FormatTest {
    @Test
    fun sizesUseDecimalUnitsLikePassaCli() {
        assertEquals("12 B", Format.size(12uL))
        assertEquals("1.5 KB", Format.size(1_500uL))
        assertEquals("320 KB", Format.size(320_000uL))
        assertEquals("18 MB", Format.size(18_000_000uL))
        assertEquals("2.2 GB", Format.size(2_200_000_000uL))
    }

    @Test
    fun speedAndTimeLeft() {
        assertEquals("112.4 MB/s", Format.speed(112_400_000uL))
        assertEquals("320 KB/s", Format.speed(320_000uL))
        assertEquals("8 s left", Format.timeLeft(1_400_000_000uL, 2_200_000_000uL, 100_000_000uL))
        assertEquals("About 3 min left", Format.timeLeft(0uL, 18_000_000_000uL, 100_000_000uL))
        assertEquals("", Format.timeLeft(0uL, 100uL, 0uL))
        // Between 10 s and a minute, in steps of 5 s.
        assertEquals("About 25 s left", Format.timeLeft(0uL, 2_330_000_000uL, 100_000_000uL))
        assertEquals("About 1 min left", Format.timeLeft(0uL, 5_900_000_000uL, 100_000_000uL))
    }

    @Test
    fun timeLeftChangesOnlyEveryFewSeconds() {
        val item = TransferItem("t", Direction.RECEIVING, "Studio PC", "pc", "Big.iso")
        val second = 1_000_000_000L
        item.progress(0uL, 3_000_000_000uL, 100_000_000uL, now = 0)
        assertEquals("About 30 s left", item.timeLeftText)
        // A burst of speed a second later doesn't move it yet…
        item.progress(100_000_000uL, 3_000_000_000uL, 200_000_000uL, now = second)
        assertEquals("About 30 s left", item.timeLeftText)
        // …five seconds after it was shown, it does.
        item.progress(600_000_000uL, 3_000_000_000uL, 200_000_000uL, now = 5 * second)
        assertEquals("About 10 s left", item.timeLeftText)
        assertEquals("200.0 MB/s · About 10 s left", item.speedText)
    }

    @Test
    fun namesListTheFirstThree() {
        assertEquals("Notes.pdf", Format.names(listOf("Notes.pdf")))
        assertEquals("Holiday.jpg, Beach.jpg and Notes.pdf", Format.names(listOf("Holiday.jpg", "Beach.jpg", "Notes.pdf")))
        assertEquals("A, B, C and more", Format.names(listOf("A", "B", "C", "D")))
        assertEquals("", Format.names(emptyList()))
    }

    @Test
    fun deviceSubtitleShowsTrustOrType() {
        assertEquals("Trusted · K7QX", Format.deviceSubtitle(DeviceType.PHONE, TrustState.TRUSTED, "K7QX"))
        assertEquals("Phone · PZ4D", Format.deviceSubtitle(DeviceType.PHONE, TrustState.UNKNOWN, "PZ4D"))
    }

    @Test
    fun sharesAreNamedByWhatTheyAre() {
        assertEquals("Holiday.jpg", Format.sharedWhat(listOf("Holiday.jpg"), listOf("image/jpeg")))
        assertEquals("3 images", Format.sharedWhat(listOf("a", "b", "c"), listOf("image/jpeg", "image/png", "image/heic")))
        assertEquals("2 videos", Format.sharedWhat(listOf("a", "b"), listOf("video/mp4", "video/mp4")))
        assertEquals("2 files", Format.sharedWhat(listOf("a", "b"), listOf("image/jpeg", "application/pdf")))
        assertEquals("2 files", Format.sharedWhat(listOf("a", "b"), listOf(null, null)))
    }

    @Test
    fun codesAndPaths() {
        assertEquals("482 913", Format.verificationCode("482913"))
        assertEquals("Passa", Format.lastComponent("/storage/emulated/0/Download/Passa/"))
        assertEquals("Notes.pdf", Format.lastComponent("/storage/emulated/0/Notes.pdf"))
    }

    @Test
    fun trustedSinceAndLastSeen() {
        val zone = ZoneOffset.UTC
        val since = 1_763_078_400_000L // 14 Nov 2025, 00:00 UTC
        val today = LocalDate.of(2026, 11, 15)
        val seenToday = today.atStartOfDay(zone).toInstant().toEpochMilli() + 3_600_000
        val trusted = TrustedItem.from(
            TrustedDevice("a", "K7QX", "Anna's iPhone", TrustState.TRUSTED, since, seenToday),
            today,
            zone,
        )
        assertEquals("K7QX · trusted since 14 Nov 2025 · seen today", trusted.detail)

        val seenTwoDaysAgo = seenToday - 2 * 86_400_000L
        val older = TrustedItem.from(TrustedDevice("a", "K7QX", "Anna's iPhone", TrustState.TRUSTED, since, seenTwoDaysAgo), today, zone)
        assertTrue(older.detail, older.detail.endsWith(" · seen 2 days ago"))

        val blocked = TrustedItem.from(TrustedDevice("b", "PZ4D", "Erik's Pixel", TrustState.BLOCKED, since, null), today, zone)
        assertTrue(blocked.isBlocked)
        assertTrue(blocked.detail.endsWith("its offers are declined without asking you"))
    }
}

class WordingTest {
    private fun facts(direction: Direction, failed: List<FailedFile> = emptyList()) = TransferFacts(
        direction = direction,
        deviceName = "Anna's iPhone",
        fileCount = 3uL,
        totalSize = 18_000_000uL,
        elapsedSeconds = 2.0,
        failedFiles = failed,
        savedIn = "Downloads › Passa",
    )

    @Test
    fun completedTransfers() {
        val sent = Wording.finished(facts(Direction.SENDING), TransferOutcome.Completed(3u, 0u))
        assertEquals("Sent 3 files to Anna's iPhone", sent.title)
        assertEquals("18 MB in 2 s", sent.detail)
        assertEquals(Severity.DONE, sent.severity)

        val received = Wording.finished(facts(Direction.RECEIVING), TransferOutcome.Completed(3u, 0u))
        assertEquals("Received 3 files from Anna's iPhone", received.title)
        assertEquals("Saved in Downloads › Passa", received.detail)
        assertEquals(FollowUp.SHOW_FILES, received.followUp)
    }

    @Test
    fun partlyFailedNamesTheFile() {
        val text = Wording.finished(
            facts(Direction.SENDING, listOf(FailedFile("Docs/Notes.pdf", FileFailure.ReadFailed))),
            TransferOutcome.Completed(2u, 1u),
        )
        assertEquals("Sent 2 of 3 files to Anna's iPhone", text.title)
        assertEquals("Notes.pdf couldn't be read. It may have changed while sending.", text.detail)
        assertEquals(Severity.NEEDS_A_LOOK, text.severity)
    }

    @Test
    fun declinesAndCancels() {
        assertEquals(
            "Anna's iPhone declined",
            Wording.finished(facts(Direction.SENDING), TransferOutcome.Declined(OfferStatus.DECLINED, DeclineReason.USER)).title,
        )
        assertEquals(
            "Anna's iPhone doesn't have enough space",
            Wording.finished(facts(Direction.SENDING), TransferOutcome.Declined(OfferStatus.INSUFFICIENT_SPACE, DeclineReason.UNSPECIFIED)).title,
        )
        assertEquals(
            "You declined files from Anna's iPhone",
            Wording.finished(facts(Direction.RECEIVING), TransferOutcome.Declined(OfferStatus.DECLINED, DeclineReason.USER)).title,
        )
        assertEquals(
            "Anna's iPhone cancelled the transfer",
            Wording.finished(facts(Direction.RECEIVING), TransferOutcome.Cancelled(true)).title,
        )
        assertEquals(
            "You cancelled sending to Anna's iPhone",
            Wording.finished(facts(Direction.SENDING), TransferOutcome.Cancelled(false)).title,
        )
    }

    @Test
    fun failuresSayWhatToDo() {
        val unreachable = Wording.finished(facts(Direction.SENDING), TransferOutcome.Failed(TransferError.Unreachable))
        assertEquals("Couldn't reach Anna's iPhone", unreachable.title)
        assertEquals(FollowUp.NETWORK_HELP, unreachable.followUp)

        val mismatch = Wording.finished(facts(Direction.SENDING), TransferOutcome.Failed(TransferError.IdentityMismatch))
        assertEquals("This isn't the device you expected", mismatch.title)
        assertTrue(mismatch.detail.contains("nothing was sent"))

        assertEquals(
            "The connection was lost",
            Wording.finished(facts(Direction.RECEIVING), TransferOutcome.Failed(TransferError.ConnectionLost)).title,
        )
    }

    @Test
    fun commandErrorsAreWords() {
        assertEquals("That device isn't nearby any more.", Wording.message(CoreException.UnknownDevice()))
        assertTrue(Wording.message(CoreException.NotConnected()).contains("QR code"))
    }
}
