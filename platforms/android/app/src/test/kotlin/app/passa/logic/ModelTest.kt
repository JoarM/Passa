package app.passa.logic

import app.passa.core.CoreConfig
import app.passa.core.DeviceType
import app.passa.core.DiscoveryMode
import app.passa.core.SendItem
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File

/**
 * Two models on loopback, doing what the app's screens do (like PassaKit's
 * ModelTests.swift and the Windows app's ViewModelTests.cs). They use the
 * core's built-in storage; the MediaStore storage is tested on a device.
 */
class ModelTest {
    private val dir = tempDir()
    private val pump = Pump()
    private val models = mutableListOf<AppModel>()

    @After
    fun cleanUp() {
        models.forEach { it.close() }
        dir.deleteRecursively()
    }

    private fun makeModel(name: String): AppModel {
        val config = CoreConfig(
            dataDir = File(dir, name).path,
            defaultDeviceName = name,
            deviceType = DeviceType.PHONE,
            os = "android",
            appVersion = "0.0.0-test",
            discovery = DiscoveryMode.EXTERNAL,
            bindAddress = "127.0.0.1",
            port = 0u,
            defaultReceiveFolder = File(dir, "$name-inbox").path,
        )
        val model = AppModel(config, MemorySecrets(), storage = null, savedIn = null, post = pump::post)
        models.add(model)
        model.start()
        return model
    }

    /** The port appears once the core has bound its socket; nothing announces it. */
    private fun waitForPort(model: AppModel): UShort {
        repeat(400) {
            model.refreshThisDevice()
            pump.pumpPending()
            val port = model.port
            if (port != null && port > 0u) {
                return port
            }
            Thread.sleep(25)
        }
        throw AssertionError("the core didn't start listening")
    }

    private fun file(name: String, size: Int): SendItem {
        val file = File(dir, name)
        file.writeBytes(ByteArray(size) { 7 })
        return SendItem.Path(file.path)
    }

    private data class Pair(val sender: AppModel, val receiver: AppModel, val device: DeviceItem)

    /** Sender connected to receiver by address, as on the address screen. */
    private fun pair(): Pair {
        val receiver = makeModel("Studio PC")
        val sender = makeModel("Erik's Pixel")
        val port = waitForPort(receiver)
        assertTrue(sender.connect("127.0.0.1:$port"))
        pump.pumpUntil("device found") { sender.devices.isNotEmpty() }
        return Pair(sender, receiver, sender.devices[0])
    }

    @Test
    fun sendAcceptAndFinish() {
        val (sender, receiver, device) = pair()
        assertEquals("Studio PC", receiver.thisDeviceName)
        assertEquals("Studio PC-inbox", receiver.savedInText)

        assertTrue(sender.lastError ?: "", sender.send(device, listOf(file("Notes.pdf", 50_000)), "Notes.pdf"))
        val outgoing = sender.transfers[0]
        // Found by address: the name arrives with the first transfer, so
        // until then it's "Device XXXX".
        assertEquals("Sending to ${device.name}", outgoing.title)
        assertEquals(device.id, outgoing.deviceId)

        pump.pumpUntil("offer prompt") { receiver.currentPrompt != null }
        val offer = (receiver.currentPrompt as Prompt.Offer).offer
        assertEquals("Erik's Pixel wants to send you 1 file", offer.title)
        assertEquals("Notes.pdf", offer.namesText)
        assertFalse(offer.senderTrusted)
        receiver.respond(offer, accept = true)
        assertNull(receiver.currentPrompt)

        val incoming = receiver.transfers[0]
        pump.pumpUntil("both finished") { !incoming.isActive && !outgoing.isActive }
        assertEquals("Received 1 file from Erik's Pixel", incoming.title)
        assertEquals("Saved in Studio PC-inbox", incoming.detail)
        assertEquals(Severity.DONE, incoming.severity)
        assertEquals(FollowUp.SHOW_FILES, incoming.followUp)
        assertEquals("Sent 1 file to ${device.name}", outgoing.title)
        assertFalse(sender.hasActiveTransfers)
        assertTrue(File(dir, "Studio PC-inbox/Notes.pdf").exists())

        sender.dismiss(outgoing)
        assertTrue(sender.transfers.isEmpty())
    }

    @Test
    fun declineShowsOnTheSender() {
        val (sender, receiver, device) = pair()
        sender.send(device, listOf(file("Report.docx", 10)), "Report.docx")

        pump.pumpUntil("offer prompt") { receiver.offers.isNotEmpty() }
        receiver.respond(receiver.offers[0], accept = false)
        val outgoing = sender.transfers[0]
        pump.pumpUntil("sender finished") { !outgoing.isActive }
        assertEquals("${device.name} declined", outgoing.title)
        assertEquals(Severity.NEUTRAL, outgoing.severity)
        assertEquals("You declined files from Erik's Pixel", receiver.transfers[0].title)
    }

    /** "Trust…" on an offer: compare codes, then the offer comes back, and the sender is trusted. */
    @Test
    fun trustFromAnOffer() {
        val (sender, receiver, device) = pair()
        sender.send(device, listOf(file("Photo.jpg", 1_000)), "Photo.jpg")
        pump.pumpUntil("offer prompt") { receiver.offers.isNotEmpty() }
        val offer = receiver.offers[0]

        receiver.trustFromOffer(offer)
        assertTrue(receiver.offers.isEmpty())
        pump.pumpUntil("codes on both screens") { receiver.verification != null && sender.verification != null }
        val code = (receiver.currentPrompt as Prompt.Verification).code
        assertFalse(code.requestedByPeer)
        assertEquals("Erik's Pixel", code.deviceName)
        assertTrue(sender.verification!!.requestedByPeer)
        assertEquals(code.code, sender.verification!!.code)

        receiver.answerVerification(matched = true)
        pump.pumpUntil("offer back") { receiver.offers.isNotEmpty() && receiver.isTrusted(offer.senderId) }
        assertEquals(offer.transferId, receiver.offers[0].transferId)
        assertTrue(receiver.offers[0].senderTrusted)
        pump.pumpUntil("code closed on the sender") { sender.verification == null }

        receiver.respond(receiver.offers[0], accept = true)
        val outgoing = sender.transfers[0]
        pump.pumpUntil("sent") { !outgoing.isActive }
        assertEquals(Severity.DONE, outgoing.severity)
        assertEquals(listOf("Erik's Pixel"), receiver.trustedDevices.map { it.name })
    }

    /**
     * What the notifications use: Accept by transfer ID, an unanswered offer
     * that doesn't count as running, and the hooks firing as transfers move.
     */
    @Test
    fun notificationsFollowTheTransfer() {
        val (sender, receiver, device) = pair()
        var changes = 0
        val arrived = mutableListOf<String>()
        val closed = mutableListOf<String>()
        val ended = mutableListOf<String>()
        receiver.onTransfersChanged = { changes++ }
        receiver.onOfferArrived = { arrived.add(it.transferId) }
        receiver.onOfferClosed = { closed.add(it) }
        receiver.onTransferEnded = { ended.add(it.id) }

        sender.send(device, listOf(file("Holiday.jpg", 200_000)), "Holiday.jpg")
        assertEquals(1, sender.runningTransfers.size)
        pump.pumpUntil("offer") { arrived.isNotEmpty() }
        val transfer = arrived[0]
        assertEquals(transfer, receiver.offer(transfer)?.transferId)
        assertTrue("an unanswered offer keeps nothing running", receiver.runningTransfers.isEmpty())
        val before = changes

        receiver.respond(transfer, accept = true)
        assertNull(receiver.offer(transfer))
        assertEquals("accepted counts as running at once", listOf(transfer), receiver.runningTransfers.map { it.id })
        assertTrue(changes > before)

        pump.pumpUntil("finished") { ended.isNotEmpty() }
        assertEquals(listOf(transfer), closed)
        assertEquals(listOf(transfer), ended)
        assertTrue(receiver.runningTransfers.isEmpty())
        pump.pumpUntil("sender finished") { sender.runningTransfers.isEmpty() }
    }

    /** What the share shortcuts follow: sends, and blocks. */
    @Test
    fun sendsAndBlocksAreReported() {
        val (sender, _, device) = pair()
        val sent = mutableListOf<String>()
        val blocked = mutableListOf<String>()
        sender.onSent = { sent.add(it.id) }
        sender.onBlocked = { blocked.add(it) }

        sender.send(device, listOf(file("Notes.pdf", 10)), "Notes.pdf")
        assertEquals(listOf(device.id), sent)
        assertEquals(device, sender.device(device.id))

        sender.block(device.id)
        assertEquals(listOf(device.id), blocked)
    }

    @Test
    fun verificationHooks() {
        val (sender, receiver, device) = pair()
        val started = mutableListOf<VerificationPrompt>()
        val ended = mutableListOf<String>()
        sender.onVerificationStarted = { started.add(it) }
        sender.onVerificationEnded = { ended.add(it) }

        // The receiver presses "Trust…": the sender is asked to compare.
        sender.send(device, listOf(file("Photo.jpg", 1_000)), "Photo.jpg")
        pump.pumpUntil("offer") { receiver.offers.isNotEmpty() }
        receiver.trustFromOffer(receiver.offers[0])
        pump.pumpUntil("code on the sender") { started.isNotEmpty() }
        assertTrue("asked by the other device", started[0].requestedByPeer)
        assertEquals(device.id, started[0].deviceId)
        pump.pumpUntil("receiver's code") { receiver.verification != null }
        receiver.answerVerification(matched = false)
        pump.pumpUntil("ended on the sender") { ended.isNotEmpty() }
        assertEquals(device.id, ended[0])
    }

    /** Scanning a QR code trusts the device straight away (protocol.md §7.4). */
    @Test
    fun scannedCodeTrustsTheDevice() {
        val receiver = makeModel("Studio PC")
        val phone = makeModel("Erik's Pixel")
        waitForPort(receiver)
        waitForPort(phone) // connectUri needs a started core.
        val uri = receiver.pairingUri ?: throw AssertionError("no pairing link")
        val id = phone.connectScanned(uri) ?: throw AssertionError(phone.lastError)
        pump.pumpUntil("trusted and found") { phone.isTrusted(id) && phone.devices.any { it.id == id && it.isTrusted } }
    }

    @Test
    fun settingsChanges() {
        val model = makeModel("Erik's Pixel")
        model.rename("  Anna's Pixel  ")
        assertEquals("Anna's Pixel", model.thisDeviceName)
        model.switchReceiving(false)
        assertFalse(model.receiving)
        assertEquals(4, model.shortFingerprint.length)
        assertTrue(model.fingerprint.startsWith(model.shortFingerprint))

        // The core catches up and keeps them.
        eventually("the core applied the settings") {
            model.refreshThisDevice()
            model.thisDeviceName == "Anna's Pixel" && !model.receiving
        }
    }

    @Test
    fun commandErrorsSetLastError() {
        val model = makeModel("Erik's Pixel")
        model.untrust("not-a-device")
        assertNotNull(model.lastError)
        assertFalse(model.lastError!!, model.lastError!!.contains("CoreException"))
        assertFalse(model.connect("   "))
        assertNull(model.connectScanned("passa://nonsense"))
    }
}
