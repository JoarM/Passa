package app.passa.logic

import app.passa.core.SecretStore
import java.io.File
import java.nio.file.Files
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.LinkedBlockingQueue
import java.util.concurrent.TimeUnit

/** A main thread for tests: the test runs posted work in order, when it chooses. */
class Pump {
    private val queue = LinkedBlockingQueue<() -> Unit>()

    fun post(work: () -> Unit) {
        queue.put(work)
    }

    /** Runs whatever is queued now. */
    fun pumpPending() {
        while (true) {
            (queue.poll() ?: return)()
        }
    }

    /** Runs posted work until [done] holds. */
    fun pumpUntil(what: String, done: () -> Boolean) {
        val deadline = System.nanoTime() + TimeUnit.SECONDS.toNanos(30)
        while (!done()) {
            val left = deadline - System.nanoTime()
            val work = queue.poll(maxOf(left, 0), TimeUnit.NANOSECONDS)
                ?: throw AssertionError("Timed out waiting for: $what")
            work()
        }
    }
}

/** The key store, in memory. */
class MemorySecrets : SecretStore {
    private val values = ConcurrentHashMap<String, ByteArray>()

    override fun get(key: String): ByteArray? = values[key]

    override fun set(key: String, value: ByteArray) {
        values[key] = value
    }

    override fun delete(key: String) {
        values.remove(key)
    }
}

fun tempDir(): File = Files.createTempDirectory("passa-app-").toFile()

/** Polls [done] until it holds, for state the core changes on its own thread. */
fun eventually(what: String, done: () -> Boolean) {
    val deadline = System.nanoTime() + TimeUnit.SECONDS.toNanos(10)
    while (!done()) {
        if (System.nanoTime() > deadline) {
            throw AssertionError("Timed out waiting for: $what")
        }
        Thread.sleep(25)
    }
}
