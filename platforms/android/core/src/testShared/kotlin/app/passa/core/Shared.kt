package app.passa.core

import java.io.File
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.LinkedBlockingQueue
import java.util.concurrent.TimeUnit

// Shared by the JVM unit tests (src/test) and the device tests
// (src/androidTest): see build.gradle.kts.

/** Collects events from the core's event thread. */
class Listener : EventListener {
    private val events = LinkedBlockingQueue<Event>()

    override fun onEvent(event: Event) {
        events.add(event)
    }

    /** Waits for the first event [pick] returns a value for. */
    fun <T : Any> waitFor(pick: (Event) -> T?): T {
        val seen = mutableListOf<Event>()
        val deadline = System.nanoTime() + TimeUnit.SECONDS.toNanos(30)
        while (true) {
            val left = deadline - System.nanoTime()
            val event = (if (left > 0) events.poll(left, TimeUnit.NANOSECONDS) else null)
                ?: throw AssertionError("No matching event. Seen:\n" + seen.joinToString("\n"))
            seen.add(event)
            pick(event)?.let { return it }
        }
    }
}

/** The key store, in memory. The app uses the Android Keystore. */
class MemorySecrets : SecretStore {
    private val values = ConcurrentHashMap<String, ByteArray>()

    val count get() = values.size

    override fun get(key: String): ByteArray? = values[key]

    override fun set(key: String, value: ByteArray) {
        values[key] = value
    }

    override fun delete(key: String) {
        values.remove(key)
    }
}

/** A node on loopback with no network discovery. */
fun config(dataDir: File, name: String, receiveFolder: File?) = CoreConfig(
    dataDir = dataDir.path,
    defaultDeviceName = name,
    deviceType = DeviceType.PHONE,
    os = "android",
    appVersion = "0.0.0-test",
    discovery = DiscoveryMode.EXTERNAL,
    bindAddress = "127.0.0.1",
    port = 0u,
    defaultReceiveFolder = receiveFolder?.path,
)

fun waitForPort(core: PassaCore): UShort {
    repeat(400) {
        core.thisDevice().port?.let { return it }
        Thread.sleep(25)
    }
    throw AssertionError("the core didn't start listening")
}

/** Connects by address and returns the device it found. */
fun connect(core: PassaCore, events: Listener, port: UShort): Device {
    core.connectAddress("127.0.0.1:$port")
    return events.waitFor { (it as? Event.DeviceFound)?.device }
}
