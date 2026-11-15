package app.passa.platform

import android.content.ContentUris
import android.net.Uri
import android.os.ParcelFileDescriptor
import android.provider.MediaStore
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import app.passa.core.CoreConfig
import app.passa.core.DeviceType
import app.passa.core.DiscoveryMode
import app.passa.core.Event
import app.passa.core.EventListener
import app.passa.core.PassaCore
import app.passa.core.PlatformFile
import app.passa.core.SendItem
import app.passa.core.StorageException
import app.passa.core.TransferOutcome
import org.junit.After
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import java.io.File
import java.util.UUID
import java.util.concurrent.LinkedBlockingQueue
import java.util.concurrent.TimeUnit

/**
 * The Android-only pieces, on a device or emulator: the Keystore secret
 * store, and MediaStore storage with a real transfer into Downloads.
 */
@RunWith(AndroidJUnit4::class)
class PlatformTest {
    private val context = InstrumentationRegistry.getInstrumentation().targetContext
    private val dir = File(context.cacheDir, "platform-test-" + UUID.randomUUID()).apply { mkdirs() }

    /** Its own folder in Downloads, so the test never touches received files. */
    private val folder = "Passa test " + UUID.randomUUID().toString().take(8)
    private val cores = mutableListOf<PassaCore>()

    @After
    fun cleanUp() {
        cores.forEach { it.close() }
        dir.deleteRecursively()
        // Everything this test saved in its Downloads folder.
        val collection = MediaStore.Downloads.getContentUri(MediaStore.VOLUME_EXTERNAL_PRIMARY)
        context.contentResolver.delete(
            collection,
            "${MediaStore.MediaColumns.RELATIVE_PATH} LIKE ?",
            arrayOf("Download/$folder/%"),
        )
    }

    @Test
    fun keystoreRoundTrip() {
        val store = KeystoreSecretStore(File(dir, "secrets"), alias = "app.passa.test." + UUID.randomUUID())
        try {
            assertNull(store.get("identity"))
            store.set("identity", byteArrayOf(1, 2, 3))
            assertArrayEquals(byteArrayOf(1, 2, 3), store.get("identity"))
            store.set("identity", byteArrayOf(4))
            assertArrayEquals(byteArrayOf(4), store.get("identity"))
            // Nothing readable on disk.
            val sealed = File(dir, "secrets/identity.sealed").readBytes()
            assertTrue(sealed.size > 12 + 1)
            store.delete("identity")
            assertNull(store.get("identity"))
            store.delete("identity")
        } finally {
            store.deleteKeystoreKey()
        }
    }

    /** Without its Keystore key a saved value can't be read: it's dropped, and a new identity starts. */
    @Test
    fun keystoreKeyGoneStartsOver() {
        val store = KeystoreSecretStore(File(dir, "secrets"), alias = "app.passa.test." + UUID.randomUUID())
        store.set("identity", byteArrayOf(1, 2, 3))
        store.deleteKeystoreKey()
        assertNull(store.get("identity"))
        assertTrue(!File(dir, "secrets/identity.sealed").exists())
    }

    @Test
    fun keystoreRejectsOddKeyNames() {
        val store = KeystoreSecretStore(File(dir, "secrets"), alias = "app.passa.test." + UUID.randomUUID())
        try {
            store.get("../escape")
            throw AssertionError("expected an exception")
        } catch (e: StorageException.InvalidPath) {
            // Expected.
        }
    }

    @Test
    fun outputsArePendingUntilCommitted() {
        val storage = MediaStoreStorage(context.contentResolver, folder)
        val transfer = "00".repeat(16)
        val output = storage.createOutput(transfer, "Photos/2024/beach.jpg", 5u)
        writeAll(output.handle, "hello".toByteArray())
        val saved = storage.commitOutput(output.outputId, null)
        assertEquals("Download/$folder/Photos/2024/beach.jpg", saved)

        // The same folder in a new transfer isn't merged into the first.
        val again = storage.createOutput("11".repeat(16), "Photos/beach.jpg", 1u)
        writeAll(again.handle, "x".toByteArray())
        assertEquals("Download/$folder/Photos (1)/beach.jpg", storage.commitOutput(again.outputId, null))

        // Same name, same folder: a free name, nothing is replaced.
        val twin = storage.createOutput(transfer, "Photos/2024/beach.jpg", 1u)
        writeAll(twin.handle, "y".toByteArray())
        assertEquals("Download/$folder/Photos/2024/beach (1).jpg", storage.commitOutput(twin.outputId, null))

        // Discarded and unfinished outputs leave nothing behind.
        val dropped = storage.createOutput(transfer, "dropped.bin", 1u)
        storage.discardOutput(dropped.outputId)
        val unfinished = storage.createOutput(transfer, "unfinished.bin", 1u)
        storage.endTransfer(transfer)
        assertTrue(!exists(Uri.parse(dropped.outputId)))
        assertTrue(!exists(Uri.parse(unfinished.outputId)))
        try {
            storage.commitOutput(unfinished.outputId, null)
            throw AssertionError("expected an exception")
        } catch (e: StorageException.UnknownOutput) {
            // Expected.
        }
    }

    /**
     * A whole transfer through MediaStoreStorage on both ends: the sender
     * sends a content:// file (opened by descriptor, as picked files are),
     * and the receiver saves it into Downloads.
     */
    @Test
    fun sendsAndReceivesThroughMediaStore() {
        val storage = MediaStoreStorage(context.contentResolver, folder)
        val receiverEvents = Events()
        val receiver = core("Receiver", receiverEvents) { config, listener, secrets ->
            PassaCore.withStorage(config, listener, storage, secrets)
        }
        val senderEvents = Events()
        val sender = core("Sender", senderEvents) { config, listener, secrets ->
            PassaCore.withStorage(config, listener, storage, secrets)
        }

        repeat(400) { if (receiver.thisDevice().port == null) Thread.sleep(25) }
        sender.connectAddress("127.0.0.1:${receiver.thisDevice().port}")
        val device = senderEvents.waitFor { (it as? Event.DeviceFound)?.device }

        // The file to send: a Downloads entry, like one picked in the Files app.
        val bytes = "saved through MediaStore".toByteArray()
        val source = storage.createOutput("22".repeat(16), "notes.txt", bytes.size.toULong())
        writeAll(source.handle, bytes)
        storage.commitOutput(source.outputId, null)

        sender.send(device.id, listOf(SendItem.Handle(source.outputId, "notes.txt", bytes.size.toULong(), null)))
        val offer = receiverEvents.waitFor { it as? Event.IncomingOffer }
        receiver.respondToOffer(offer.transfer, true)
        val finished = receiverEvents.waitFor { (it as? Event.TransferFinished)?.takeIf { f -> f.transfer == offer.transfer } }
        assertEquals(TransferOutcome.Completed(1u, 0u), finished.outcome)

        // The source is still there, so the copy got a free name, numbered
        // like the core does it on every Android version. Nothing was replaced.
        val collection = MediaStore.Downloads.getContentUri(MediaStore.VOLUME_EXTERNAL_PRIMARY)
        val files = context.contentResolver.query(
            collection,
            arrayOf(MediaStore.MediaColumns._ID, MediaStore.MediaColumns.DISPLAY_NAME),
            "${MediaStore.MediaColumns.RELATIVE_PATH} = ?",
            arrayOf("Download/$folder/"),
            null,
        )!!.use { cursor -> buildMap { while (cursor.moveToNext()) put(cursor.getString(1), cursor.getLong(0)) } }
        assertEquals("two files, not one replaced: ${files.keys}", 2, files.size)
        val copy = files["notes (1).txt"] ?: throw AssertionError("no notes (1).txt: ${files.keys}")
        val text = context.contentResolver.openInputStream(ContentUris.withAppendedId(collection, copy))!!.use { it.readBytes().decodeToString() }
        assertEquals("saved through MediaStore", text)
    }

    private fun core(
        name: String,
        events: EventListener,
        make: (CoreConfig, EventListener, app.passa.core.SecretStore) -> PassaCore,
    ): PassaCore {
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
        val secrets = KeystoreSecretStore(File(dir, "$name-secrets"), alias = "app.passa.test." + UUID.randomUUID())
        return make(config, events, secrets).also {
            cores.add(it)
            it.start()
        }
    }

    private fun writeAll(handle: PlatformFile, bytes: ByteArray) {
        val fd = (handle as PlatformFile.Fd).fd
        ParcelFileDescriptor.AutoCloseOutputStream(ParcelFileDescriptor.adoptFd(fd)).use { it.write(bytes) }
    }

    private fun exists(uri: Uri): Boolean {
        val bundle = android.os.Bundle().apply { putInt(MediaStore.QUERY_ARG_MATCH_PENDING, MediaStore.MATCH_INCLUDE) }
        return context.contentResolver.query(uri, arrayOf(MediaStore.MediaColumns._ID), bundle, null)?.use { it.count > 0 } ?: false
    }

    private class Events : EventListener {
        private val events = LinkedBlockingQueue<Event>()

        override fun onEvent(event: Event) {
            events.add(event)
        }

        fun <T : Any> waitFor(pick: (Event) -> T?): T {
            val deadline = System.nanoTime() + TimeUnit.SECONDS.toNanos(30)
            while (true) {
                val left = deadline - System.nanoTime()
                val event = (if (left > 0) events.poll(left, TimeUnit.NANOSECONDS) else null)
                    ?: throw AssertionError("No matching event")
                pick(event)?.let { return it }
            }
        }
    }
}
