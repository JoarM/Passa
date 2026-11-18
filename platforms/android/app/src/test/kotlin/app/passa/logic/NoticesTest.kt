package app.passa.logic

import app.passa.core.Direction
import app.passa.core.TransferOutcome
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

/** The notifications' words (design canvas: "Android: notifications"). */
class NoticesTest {
    private fun facts(direction: Direction) =
        TransferFacts(direction, "Erik's Pixel", 3uL, 24_000_000uL, 4.0, emptyList(), "Downloads › Passa")

    @Test
    fun offerListsSizeNamesAndCode() {
        val offer = OfferPrompt(
            "t1", "anna", "Anna's iPhone", "K7QX", 3uL, 24_000_000uL,
            listOf("Holiday.jpg", "Beach.jpg", "Notes.pdf"), senderTrusted = false,
        )
        assertEquals(
            Notice("Anna's iPhone wants to send you 3 files", "24 MB · Holiday.jpg, Beach.jpg and Notes.pdf · Device code K7QX"),
            Notices.offer(offer),
        )
    }

    @Test
    fun verificationAsksToAnswerOnTheOtherDevice() {
        val notice = Notices.verification(VerificationPrompt("d", "Studio PC", "123456", requestedByPeer = true), "this phone")
        assertEquals("Studio PC wants to trust this phone", notice.title)
        assertEquals("Verification code 123 456. Check that Studio PC shows the same code, and answer there.", notice.text)
    }

    @Test
    fun standbyNamesThisDevice() {
        assertEquals(Notice("Ready to receive", "Nearby devices can send files to Joar's Pixel."), Notices.standby("Joar's Pixel", "this phone"))
        assertEquals("Nearby devices can send files to this phone.", Notices.standby("", "this phone").text)
    }

    @Test
    fun oneTransferShowsItsProgressAndCanBeCancelled() {
        val item = TransferItem("t1", Direction.RECEIVING, "Studio PC", "pc", "Holiday photos")
        assertEquals(ProgressNotice("Receiving from Studio PC", "Holiday photos", null, "t1"), Notices.progress(listOf(item)))

        item.progress(880_000_000uL, 2_200_000_000uL, 52_800_000uL)
        val notice = Notices.progress(listOf(item))!!
        assertEquals("Holiday photos · 880 MB of 2.2 GB · About 25 s left", notice.text)
        assertEquals(0.4f, notice.fraction!!, 0.001f)
        assertEquals("t1", notice.cancels)
    }

    @Test
    fun severalTransfersAddUp() {
        val a = TransferItem("a", Direction.SENDING, "Studio PC", "pc", "Notes.pdf")
        val b = TransferItem("b", Direction.RECEIVING, "Anna's iPhone", "anna", "2 files")
        assertEquals(ProgressNotice("Sending and receiving files", "2 transfers", null, null), Notices.progress(listOf(a, b)))

        a.progress(100_000_000uL, 200_000_000uL, 0uL)
        b.progress(0uL, 200_000_000uL, 0uL)
        val notice = Notices.progress(listOf(a, b))!!
        assertEquals("2 transfers · 100 MB of 400 MB", notice.text)
        assertEquals(0.25f, notice.fraction!!, 0.001f)
        assertNull(notice.cancels)

        val c = TransferItem("c", Direction.SENDING, "Anna's iPhone", "anna", "Photo.jpg")
        assertEquals("Sending to 2 devices", Notices.progress(listOf(a, c))!!.title)
        assertNull(Notices.progress(emptyList()))
    }

    @Test
    fun finishedTellsWhatTheUserDidntDo() {
        val received = TransferItem("r", Direction.RECEIVING, "Erik's Pixel", "erik", "3 files")
        assertNull(Notices.finished(received))
        received.apply(Wording.finished(facts(Direction.RECEIVING), TransferOutcome.Completed(3u, 0u)))
        assertEquals(Notice("Received 3 files from Erik's Pixel", "Saved in Downloads › Passa"), Notices.finished(received))

        val sent = TransferItem("s", Direction.SENDING, "Erik's Pixel", "erik", "3 files")
        sent.apply(Wording.finished(facts(Direction.SENDING), TransferOutcome.Completed(3u, 0u)))
        assertNull(Notices.finished(sent))

        val cancelledThere = TransferItem("c", Direction.SENDING, "Erik's Pixel", "erik", "3 files")
        cancelledThere.apply(Wording.finished(facts(Direction.SENDING), TransferOutcome.Cancelled(byPeer = true)))
        assertEquals("Erik's Pixel cancelled the transfer", Notices.finished(cancelledThere)?.title)

        val cancelledHere = TransferItem("h", Direction.RECEIVING, "Erik's Pixel", "erik", "3 files")
        cancelledHere.apply(Wording.finished(facts(Direction.RECEIVING), TransferOutcome.Cancelled(byPeer = false)))
        assertNull(Notices.finished(cancelledHere))
    }
}
