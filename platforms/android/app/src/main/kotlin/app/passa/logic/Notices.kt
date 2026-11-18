package app.passa.logic

import app.passa.core.Direction

/** What a notification says. Android draws it; Passa sets the words. */
data class Notice(val title: String, val text: String)

/** The transfer notification: one transfer, or several at once. */
data class ProgressNotice(
    val title: String,
    val text: String,
    /** 0 to 1, or null before the first progress report. */
    val fraction: Float?,
    /** The transfer that "Cancel" stops; null when there are several. */
    val cancels: String?,
)

/**
 * The words of Passa's notifications (design canvas: "Android:
 * notifications"), next to the cards' words in [Wording]. The same as the
 * Windows app's notifications (Notifier.cs), with the offer's details in the
 * order of the Android board.
 */
object Notices {
    /** "Anna's iPhone wants to send you 3 files" · "24 MB · Holiday.jpg, Beach.jpg, Notes.pdf · Device code K7QX". */
    fun offer(offer: OfferPrompt): Notice = Notice(
        offer.title,
        listOf(Format.size(offer.totalSize), offer.namesText, "Device code ${offer.shortFingerprint}")
            .filter { it.isNotEmpty() }
            .joinToString(" · "),
    )

    /**
     * Another device started comparing codes while Passa wasn't on screen.
     * The answer is given on that device.
     *
     * @param thisDevice "this phone" or "this tablet".
     */
    fun verification(prompt: VerificationPrompt, thisDevice: String): Notice = Notice(
        "${prompt.deviceName} wants to trust $thisDevice",
        "Verification code ${prompt.groupedCode}. Check that ${prompt.deviceName} shows the same code, and answer there.",
    )

    /**
     * Receiving in the background, between transfers.
     *
     * @param name this device's name, as others see it.
     * @param thisDevice "this phone" or "this tablet".
     */
    fun standby(name: String, thisDevice: String): Notice = Notice(
        "Ready to receive",
        if (name.isEmpty()) "Nearby devices can send files to $thisDevice." else "Nearby devices can send files to $name.",
    )

    /**
     * The foreground service's notification while [running] transfers
     * (oldest first) run, or null when there are none.
     */
    fun progress(running: List<TransferItem>): ProgressNotice? {
        val only = running.singleOrNull()
        if (only != null) {
            // "Receiving from Studio PC" · "3 files · 880 MB of 2.2 GB · 25 s left".
            val text = listOf(only.detail, only.progressText, only.timeLeftText)
                .filter { it.isNotEmpty() }
                .joinToString(" · ")
            return ProgressNotice(only.title, text, only.fraction, only.id)
        }
        if (running.isEmpty()) {
            return null
        }
        val sending = running.count { it.direction == Direction.SENDING }
        val title = when (sending) {
            running.size -> "Sending to ${running.size} devices"
            0 -> "Receiving from ${running.size} devices"
            else -> "Sending and receiving files"
        }
        val reported = running.filter { it.bytesTotal > 0uL }
        val done = reported.fold(0uL) { sum, item -> sum + item.bytesDone }
        val total = reported.fold(0uL) { sum, item -> sum + item.bytesTotal }
        val text = if (total == 0uL) "${running.size} transfers" else "${running.size} transfers · ${Format.size(done)} of ${Format.size(total)}"
        val fraction = if (total == 0uL) null else minOf(1f, (done.toDouble() / total.toDouble()).toFloat())
        return ProgressNotice(title, text, fraction, null)
    }

    /**
     * A transfer that ended while Passa wasn't on screen: received files, and
     * anything that didn't go to plan. A successful send needs none, and
     * neither does an offer the user declined from the notification.
     */
    fun finished(item: TransferItem): Notice? = when {
        item.isActive -> null
        item.direction == Direction.SENDING && item.severity == Severity.DONE -> null
        item.endedByUser -> null
        else -> Notice(item.title, item.detail)
    }
}
