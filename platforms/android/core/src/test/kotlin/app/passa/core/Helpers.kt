package app.passa.core

import java.io.File
import java.nio.file.Files
import java.util.concurrent.LinkedBlockingQueue
import java.util.concurrent.TimeUnit

fun tempDir(): File = Files.createTempDirectory("passa-test-").toFile()

/** A passa-cli process: the other device. */
class Cli private constructor(dataDir: File, command: List<String>) : AutoCloseable {
    private val lines = LinkedBlockingQueue<String>()
    private val output = mutableListOf<String>()
    private val process: Process

    init {
        val args = listOf(
            binary(), "--data-dir", dataDir.path, "--bind", "127.0.0.1", "--port", "0",
            "--no-mdns", "--no-udp", "--name", "Cli",
        ) + command
        process = ProcessBuilder(args).redirectErrorStream(true).start()
        Thread {
            process.inputStream.bufferedReader().forEachLine { lines.add(it) }
        }.apply { isDaemon = true }.start()
    }

    fun waitForLine(text: String): String {
        val deadline = System.nanoTime() + TimeUnit.SECONDS.toNanos(30)
        while (true) {
            val left = deadline - System.nanoTime()
            val line = (if (left > 0) lines.poll(left, TimeUnit.NANOSECONDS) else null)
                ?: throw AssertionError("passa-cli printed no line containing \"$text\". Output:\n${output()}")
            synchronized(output) { output.add(line) }
            if (line.contains(text)) return line
        }
    }

    /** Waits for the process to exit and returns its exit code. */
    fun waitForExit(): Int {
        if (!process.waitFor(30, TimeUnit.SECONDS)) {
            throw AssertionError("passa-cli didn't exit. Output:\n${output()}")
        }
        return process.exitValue()
    }

    fun output(): String {
        while (true) {
            val line = lines.poll() ?: break
            synchronized(output) { output.add(line) }
        }
        return synchronized(output) { output.joinToString("\n") }
    }

    override fun close() {
        process.destroyForcibly()
    }

    companion object {
        /** passa-cli, built by scripts/build-android.sh. PASSA_CLI overrides it. */
        private fun binary(): String =
            System.getenv("PASSA_CLI")?.takeIf { it.isNotEmpty() }
                ?: File(System.getProperty("passa.cliPathFile") ?: error("passa.cliPathFile isn't set; run the tests through Gradle")).readText().trim()

        /** `passa-cli listen`, accepting one transfer. Returns the node and its port. */
        fun listen(dataDir: File, folder: File): Pair<Cli, UShort> {
            val cli = Cli(dataDir, listOf("listen", "--folder", folder.path, "--accept-all", "--once"))
            val line = cli.waitForLine("Listening on port ")
            return cli to line.substringAfterLast(' ').toUShort()
        }

        /** `passa-cli send <address> <paths>`. */
        fun send(dataDir: File, port: UShort, vararg paths: File) =
            Cli(dataDir, listOf("send", "127.0.0.1:$port") + paths.map { it.path })
    }
}
