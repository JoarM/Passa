package app.passa.core

import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import java.io.File

/**
 * The bindings on a real Android runtime: the library built by cargo-ndk,
 * loaded through JNA's Android AAR (roadmap.md, Milestone 9). There's no
 * passa-cli on the device, so two cores send to each other on loopback.
 */
@RunWith(AndroidJUnit4::class)
class DeviceBindingTest {
    private val dir = File(InstrumentationRegistry.getInstrumentation().targetContext.cacheDir, "binding-test").apply {
        deleteRecursively()
        mkdirs()
    }
    private val cores = mutableListOf<PassaCore>()

    @After
    fun cleanUp() {
        cores.forEach { it.close() }
        dir.deleteRecursively()
    }

    private fun core(name: String, events: Listener, receiveFolder: File = File(dir, "$name-inbox")): PassaCore =
        PassaCore(config(File(dir, name), name, receiveFolder), events, MemorySecrets()).also {
            cores.add(it)
            it.start()
        }

    @Test
    fun libraryLoads() {
        assertTrue(coreVersion().isNotEmpty())
    }

    @Test
    fun sendsBetweenTwoCores() {
        val inbox = File(dir, "inbox")
        val receiverEvents = Listener()
        val receiver = core("Receiver", receiverEvents, inbox)
        val senderEvents = Listener()
        val sender = core("Sender", senderEvents)
        val device = connect(sender, senderEvents, waitForPort(receiver))

        val file = File(dir, "hello.txt").apply { writeText("hello from Android") }
        val transfer = sender.send(device.id, listOf(SendItem.Path(file.path)))

        val offer = receiverEvents.waitFor { it as? Event.IncomingOffer }
        assertEquals("Sender", offer.offer.senderName)
        assertEquals(listOf("hello.txt"), offer.offer.names)
        receiver.respondToOffer(offer.transfer, true)

        val sent = senderEvents.waitFor { (it as? Event.TransferFinished)?.takeIf { f -> f.transfer == transfer } }
        assertEquals(TransferOutcome.Completed(1u, 0u), sent.outcome)
        val received = receiverEvents.waitFor { (it as? Event.TransferFinished)?.takeIf { f -> f.transfer == offer.transfer } }
        assertEquals(TransferOutcome.Completed(1u, 0u), received.outcome)
        assertEquals("hello from Android", File(inbox, "hello.txt").readText())
    }

    @Test
    fun errorsBecomeExceptions() {
        val core = core("Alone", Listener())
        try {
            core.untrustDevice("not-a-device")
            throw AssertionError("expected an exception")
        } catch (e: CoreException.InvalidArgument) {
            assertTrue(e.detail.isNotEmpty())
        }
    }
}
