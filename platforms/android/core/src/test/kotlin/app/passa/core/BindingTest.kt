package app.passa.core

import java.io.File
import org.junit.After
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * Loads passa_ffi through the generated Kotlin bindings and transfers files
 * with a passa-cli process as the other device (roadmap.md, Milestone 6).
 * Runs on the JVM against the library built for this computer.
 */
class BindingTest {
    private val dir = tempDir()
    private val closeables = mutableListOf<AutoCloseable>()

    private fun <T : AutoCloseable> T.closeLater(): T = also { closeables.add(it) }

    @After
    fun cleanUp() {
        closeables.asReversed().forEach { runCatching { it.close() } }
        dir.deleteRecursively()
    }

    private val oneFile = TransferOutcome.Completed(filesSucceeded = 1u, filesFailed = 0u)

    @Test
    fun libraryLoads() {
        assertFalse(coreVersion().isEmpty())
        assertTrue(transferErrorMessage(TransferError.Unreachable).contains("firewall"))
    }

    @Test
    fun identityIsKeptInTheSecretStore() {
        val secrets = MemorySecrets()
        val first = PassaCore(config(File(dir, "a"), "A", dir), Listener(), secrets).use { core ->
            val me = core.thisDevice()
            assertEquals(52, me.id.length)
            assertTrue(me.fingerprint.startsWith(me.shortFingerprint))
            me.id
        }
        assertEquals(1, secrets.count)
        PassaCore(config(File(dir, "b"), "A", dir), Listener(), secrets).use {
            assertEquals(first, it.thisDevice().id)
        }
    }

    @Test
    fun sendsToCliPeer() {
        val inbox = File(dir, "inbox")
        val (cli, port) = Cli.listen(File(dir, "cli"), inbox)
        cli.closeLater()

        val album = File(dir, "outbox/Album").apply { mkdirs() }
        File(album, "a.txt").writeText("alpha")
        File(album, "b.bin").writeBytes(ByteArray(300_000) { 7 })

        val events = Listener()
        val core = PassaCore(config(File(dir, "core"), "Kotlin", File(dir, "unused")), events, MemorySecrets()).closeLater()
        core.start()
        val device = connect(core, events, port)

        val transfer = core.send(device.id, listOf(SendItem.Path(album.path)))
        val finished = events.waitFor { (it as? Event.TransferFinished)?.takeIf { f -> f.transfer == transfer } }
        assertEquals(Direction.SENDING, finished.direction)
        val outcome = finished.outcome as? TransferOutcome.Completed ?: throw AssertionError("not completed: $finished")
        assertEquals(0u, outcome.filesFailed)

        assertEquals(cli.output(), 0, cli.waitForExit())
        assertEquals("alpha", File(inbox, "Album/a.txt").readText())
        assertEquals(300_000L, File(inbox, "Album/b.bin").length())
    }

    @Test
    fun receivesFromCliPeer() {
        val inbox = File(dir, "inbox")
        val events = Listener()
        val core = PassaCore(config(File(dir, "core"), "Kotlin", inbox), events, MemorySecrets()).closeLater()
        core.start()
        val port = waitForPort(core)

        val file = File(dir, "hello.txt").apply { writeText("hello from the CLI") }
        val cli = Cli.send(File(dir, "cli"), port, file).closeLater()

        val offer = events.waitFor { it as? Event.IncomingOffer }
        assertEquals("Cli", offer.offer.senderName)
        assertEquals(1uL, offer.offer.fileCount)
        assertEquals(listOf("hello.txt"), offer.offer.names)
        core.respondToOffer(offer.transfer, true)

        val finished = events.waitFor { (it as? Event.TransferFinished)?.takeIf { f -> f.transfer == offer.transfer } }
        assertEquals(Direction.RECEIVING, finished.direction)
        assertEquals(oneFile, finished.outcome)
        assertEquals(cli.output(), 0, cli.waitForExit())
        assertEquals("hello from the CLI", File(inbox, "hello.txt").readText())
    }

    @Test
    fun sendsThroughAKotlinStorageProvider() {
        val inbox = File(dir, "inbox")
        val (cli, port) = Cli.listen(File(dir, "cli"), inbox)
        cli.closeLater()

        val source = File(dir, "picked.bin").apply { writeBytes(ByteArray(50_000) { 1 }) }
        val storage = AppStorage(mapOf("content://picked" to source))
        val events = Listener()
        val core = PassaCore.withStorage(config(File(dir, "core"), "Phone", null), events, storage, MemorySecrets()).closeLater()
        core.start()
        val device = connect(core, events, port)

        val transfer = core.send(
            device.id,
            listOf(SendItem.Handle("content://picked", "Shared/picked.bin", 50_000uL, null)),
        )
        val finished = events.waitFor { (it as? Event.TransferFinished)?.takeIf { f -> f.transfer == transfer } }
        assertEquals(oneFile, finished.outcome)
        assertEquals(cli.output(), 0, cli.waitForExit())
        assertArrayEquals(source.readBytes(), File(inbox, "Shared/picked.bin").readBytes())

        // The source is released on a background thread once it's sent.
        val deadline = System.currentTimeMillis() + 5_000
        while (storage.released.isEmpty() && System.currentTimeMillis() < deadline) Thread.sleep(25)
        assertEquals(listOf("content://picked"), storage.released.toList())
    }

    @Test
    fun errorsBecomeExceptions() {
        PassaCore(config(dir, "A", dir), Listener(), MemorySecrets()).use { core ->
            assertThrows<CoreException.InvalidArgument> { core.send("not-a-device", emptyList()) }
            assertThrows<CoreException.UnknownTransfer> { core.respondToOffer("xyz", true) }
            assertThrows<CoreException.NotConnected> { core.trustDevice("a".repeat(52)) }
        }
        val badAddress = config(File(dir, "b"), "A", dir).copy(bindAddress = "not-an-ip")
        assertThrows<CoreException.InvalidArgument> { PassaCore(badAddress, Listener(), MemorySecrets()) }
    }

    @Test
    fun exceptionsFromKotlinCallbacksReachTheCore() {
        // A key store that fails, e.g. the Android Keystore refusing.
        val error = assertThrows<CoreException.Identity> {
            PassaCore(config(dir, "A", dir), Listener(), FailingSecrets())
        }
        assertTrue(error.detail, error.detail.contains("key store unavailable"))
    }

    private inline fun <reified E : Throwable> assertThrows(block: () -> Unit): E {
        try {
            block()
        } catch (e: Throwable) {
            if (e is E) return e
            throw AssertionError("expected ${E::class.simpleName}, got $e", e)
        }
        throw AssertionError("expected ${E::class.simpleName}, nothing was thrown")
    }

    private class FailingSecrets : SecretStore {
        override fun get(key: String): ByteArray? = throw StorageException.Io("key store unavailable")
        override fun set(key: String, value: ByteArray) = throw StorageException.Io("key store unavailable")
        override fun delete(key: String) = throw StorageException.Io("key store unavailable")
    }

    /** Like the Android app's provider: sources are content:// IDs it maps to files. */
    private class AppStorage(private val sources: Map<String, File>) : StorageProvider {
        val released: MutableList<String> = java.util.Collections.synchronizedList(mutableListOf())

        override fun openSource(sourceId: String): PlatformFile =
            PlatformFile.Path(sources[sourceId]?.path ?: throw StorageException.NotFound())

        override fun releaseSource(sourceId: String) {
            released.add(sourceId)
        }

        override fun createDirectory(transfer: String, relativePath: String) = throw StorageException.Unsupported()
        override fun createOutput(transfer: String, relativePath: String, size: ULong): OutputFile = throw StorageException.Unsupported()
        override fun commitOutput(outputId: String, modifiedUnixMs: Long?): String = throw StorageException.Unsupported()
        override fun discardOutput(outputId: String) {}
        override fun endTransfer(transfer: String) {}
        override fun freeSpace(): ULong? = null
    }
}
