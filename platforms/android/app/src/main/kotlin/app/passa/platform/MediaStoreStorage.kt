package app.passa.platform

import android.content.ContentResolver
import android.content.ContentValues
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.os.Environment
import android.os.StatFs
import android.provider.MediaStore
import android.provider.MediaStore.MediaColumns
import app.passa.core.OutputFile
import app.passa.core.PlatformFile
import app.passa.core.StorageException
import app.passa.core.StorageProvider
import java.io.File
import java.io.FileNotFoundException

/**
 * Saves received files in Downloads › Passa through MediaStore, and opens
 * files picked to send through the storage access framework
 * (architecture.md §5 and §6).
 *
 * Each incoming file is a MediaStore Downloads entry with IS_PENDING = 1,
 * which hides it from other apps while it arrives. Committing clears the
 * flag; discarding deletes the entry. MediaStore picks a free name when a
 * file with the same name exists ("Notes (1).pdf"), so nothing is ever
 * replaced. A folder in an offer becomes a folder under Downloads › Passa,
 * numbered like the built-in storage ("Photos (1)") if that folder exists
 * already, so two transfers are never merged.
 *
 * The core calls this on its own background threads.
 */
class MediaStoreStorage(
    private val resolver: ContentResolver,
    /** The folder in Downloads. Tests use their own. */
    folder: String = FOLDER,
) : StorageProvider {
    private val collection = MediaStore.Downloads.getContentUri(MediaStore.VOLUME_EXTERNAL_PRIMARY)
    private val root = "${Environment.DIRECTORY_DOWNLOADS}/$folder/"

    private class Output(val transfer: String, val uri: Uri)

    private val lock = Any()
    private val outputs = HashMap<String, Output>()

    /** Per transfer: each top-level folder's name in the offer → the folder it's saved in. */
    private val topLevel = HashMap<String, HashMap<String, String>>()

    // Sending

    override fun openSource(sourceId: String): PlatformFile = translate {
        val file = resolver.openFileDescriptor(Uri.parse(sourceId), "r") ?: throw StorageException.NotFound()
        PlatformFile.Fd(file.detachFd())
    }

    /** The core closes the descriptor; a picked file's permission lasts until the phone restarts. */
    override fun releaseSource(sourceId: String) {}

    // Receiving

    /** MediaStore has no empty folders: the folder appears with its first file. */
    override fun createDirectory(transfer: String, relativePath: String) {
        synchronized(lock) { folderFor(transfer, components(relativePath)) }
    }

    override fun createOutput(transfer: String, relativePath: String, size: ULong): OutputFile {
        val parts = components(relativePath)
        if (parts.isEmpty()) {
            throw StorageException.InvalidPath("empty path")
        }
        return translate {
            // Under the lock, so two files arriving at once can't pick the same free name.
            val uri = synchronized(lock) {
                val folder = folderFor(transfer, parts.dropLast(1))
                val values = ContentValues().apply {
                    put(MediaColumns.DISPLAY_NAME, freeFileName(folder, sanitize(parts.last())))
                    put(MediaColumns.RELATIVE_PATH, folder)
                    put(MediaColumns.IS_PENDING, 1)
                }
                resolver.insert(collection, values)
            } ?: throw StorageException.Io("MediaStore didn't create $relativePath")
            val fd = try {
                val file = resolver.openFileDescriptor(uri, "rw") ?: throw StorageException.Io("couldn't open $relativePath")
                file.detachFd()
            } catch (e: Exception) {
                resolver.delete(uri, null, null)
                throw e
            }
            val id = uri.toString()
            synchronized(lock) { outputs[id] = Output(transfer, uri) }
            OutputFile(id, PlatformFile.Fd(fd))
        }
    }

    /**
     * Makes the file visible. The modification time isn't kept: MediaStore
     * sets it from the file, and keeping it is best effort (protocol.md §6.2).
     */
    override fun commitOutput(outputId: String, modifiedUnixMs: Long?): String {
        val output = synchronized(lock) { outputs[outputId] } ?: throw StorageException.UnknownOutput()
        return translate {
            val values = ContentValues().apply { put(MediaColumns.IS_PENDING, 0) }
            if (resolver.update(output.uri, values, null, null) != 1) {
                throw StorageException.Io("MediaStore didn't finish saving the file")
            }
            synchronized(lock) { outputs.remove(outputId) }
            resolver.query(output.uri, arrayOf(MediaColumns.RELATIVE_PATH, MediaColumns.DISPLAY_NAME), null, null, null)
                ?.use { if (it.moveToFirst()) it.getString(0) + it.getString(1) else null }
                ?: outputId
        }
    }

    override fun discardOutput(outputId: String) {
        val output = synchronized(lock) { outputs.remove(outputId) } ?: return
        delete(output.uri)
    }

    override fun endTransfer(transfer: String) {
        val leftover = synchronized(lock) {
            topLevel.remove(transfer)
            outputs.filterValues { it.transfer == transfer }.keys.map { outputs.remove(it)!! }
        }
        leftover.forEach { delete(it.uri) }
    }

    override fun freeSpace(): ULong? = try {
        StatFs(Environment.getExternalStorageDirectory().path).availableBytes.toULong()
    } catch (e: IllegalArgumentException) {
        null
    }

    /**
     * Deletes files left pending by a transfer that never finished, e.g.
     * because Passa was stopped while receiving. Call once at startup.
     */
    fun deleteLeftovers() {
        val selection = "${MediaColumns.RELATIVE_PATH} LIKE ? ESCAPE '\\' AND ${MediaColumns.IS_PENDING} = 1"
        val args = arrayOf(escapeLike(root) + "%")
        try {
            pendingQuery(selection, args)?.use { cursor ->
                while (cursor.moveToNext()) {
                    delete(Uri.withAppendedPath(collection, cursor.getLong(0).toString()))
                }
            }
        } catch (e: Exception) {
            // Not worth failing for: MediaStore removes old pending files itself after a week.
        }
    }

    // Helpers

    /** The RELATIVE_PATH for a folder in an offer, e.g. "Download/Passa/Photos (1)/2024/". */
    private fun folderFor(transfer: String, dirs: List<String>): String {
        val top = dirs.firstOrNull() ?: return root
        val chosen = topLevel.getOrPut(transfer) { HashMap() }
            .getOrPut(top.lowercase()) { freeFolderName(sanitize(top)) }
        return root + chosen + "/" + dirs.drop(1).joinToString("") { sanitize(it) + "/" }
    }

    /** `name`, or `name (1)`, `name (2)`, … if a folder with that name exists. */
    private fun freeFolderName(name: String): String {
        for (n in 0..MAX_NUMBER) {
            val candidate = if (n == 0) name else "$name ($n)"
            if (!folderExists(root + candidate + "/")) {
                return candidate
            }
        }
        throw StorageException.Io("too many folders named $name")
    }

    /**
     * `name`, or `name (1).ext`, `name (2).ext`, … if a file with that name
     * exists, like the core's built-in storage. MediaStore would pick a free
     * name itself, but Android 10 numbers it after the extension
     * ("notes.txt (1)"), and the file then won't open.
     */
    private fun freeFileName(folder: String, name: String): String {
        for (n in 0..MAX_NUMBER) {
            val candidate = numbered(name, n)
            if (!fileExists(folder, candidate)) {
                return candidate
            }
        }
        throw StorageException.Io("too many files named $name")
    }

    /** Passa's own entries, pending ones included, or any file on disk (Android 11 and later). */
    private fun fileExists(folder: String, name: String): Boolean {
        @Suppress("DEPRECATION")
        if (File(Environment.getExternalStorageDirectory(), folder + name).exists()) {
            return true
        }
        val selection = "${MediaColumns.RELATIVE_PATH} = ? AND ${MediaColumns.DISPLAY_NAME} = ?"
        return pendingQuery(selection, arrayOf(folder, name), includeAll = true)?.use { it.count > 0 } ?: false
    }

    /**
     * MediaStore only shows Passa's own files, so the folder is also
     * checked on disk, which shows folders other apps made.
     */
    private fun folderExists(relativePath: String): Boolean {
        @Suppress("DEPRECATION")
        val onDisk = File(Environment.getExternalStorageDirectory(), relativePath)
        if (onDisk.exists()) {
            return true
        }
        val selection = "${MediaColumns.RELATIVE_PATH} LIKE ? ESCAPE '\\'"
        val args = arrayOf(escapeLike(relativePath) + "%")
        return pendingQuery(selection, args, includeAll = true)?.use { it.count > 0 } ?: false
    }

    /** Queries Passa's entries, pending ones included (or only pending ones). */
    private fun pendingQuery(selection: String, args: Array<String>, includeAll: Boolean = false) =
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            val bundle = Bundle().apply {
                putString(ContentResolver.QUERY_ARG_SQL_SELECTION, selection)
                putStringArray(ContentResolver.QUERY_ARG_SQL_SELECTION_ARGS, args)
                putInt(MediaStore.QUERY_ARG_MATCH_PENDING, if (includeAll) MediaStore.MATCH_INCLUDE else MediaStore.MATCH_ONLY)
            }
            resolver.query(collection, arrayOf(MediaColumns._ID), bundle, null)
        } else {
            @Suppress("DEPRECATION")
            resolver.query(MediaStore.setIncludePending(collection), arrayOf(MediaColumns._ID), selection, args, null)
        }

    private fun delete(uri: Uri) {
        try {
            resolver.delete(uri, null, null)
        } catch (e: Exception) {
            // Already gone, or MediaStore removes it after a week.
        }
    }

    /** Turns the platform's exceptions into the core's storage errors. */
    private inline fun <T> translate(block: () -> T): T = try {
        block()
    } catch (e: StorageException) {
        throw e
    } catch (e: FileNotFoundException) {
        throw StorageException.NotFound()
    } catch (e: SecurityException) {
        throw StorageException.PermissionDenied()
    } catch (e: Exception) {
        if (e.message?.contains("ENOSPC") == true) {
            throw StorageException.NoSpace()
        }
        throw StorageException.Io(e.toString())
    }

    companion object {
        /** Downloads › Passa. */
        const val FOLDER = "Passa"

        /** Like the core's MAX_CONFLICT_NUMBER. */
        private const val MAX_NUMBER = 9999

        /** Offer paths use "/" and the core has checked them; "." and ".." never get here, but never trust that. */
        internal fun components(path: String): List<String> {
            val parts = path.split('/').filter { it.isNotEmpty() }
            if (parts.any { it == "." || it == ".." }) {
                throw StorageException.InvalidPath(path)
            }
            return parts
        }

        /** Characters shared storage can't hold become `_`, as MediaStore would do. */
        internal fun sanitize(name: String): String {
            val fixed = name.map { if (it < ' ' || it in "\"*/:<>?\\|") '_' else it }.joinToString("")
            return fixed.ifBlank { "_" }
        }

        /**
         * The name to try for conflict number [n], as the core's
         * `numbered_name` (protocol.md §8.3): the name itself, then
         * `photo (1).jpg`, `archive.tar (2).gz`, `Photos (3)`. The stem is
         * shortened so the name stays within 255 bytes.
         */
        internal fun numbered(name: String, n: Int): String {
            if (n == 0) {
                return name
            }
            val dot = name.lastIndexOf('.')
            val (stem, extension) = if (dot > 0) name.substring(0, dot) to name.substring(dot) else name to ""
            val insert = " ($n)"
            var shortened = stem
            while (shortened.isNotEmpty() && (shortened + insert + extension).toByteArray().size > MAX_NAME_BYTES) {
                // Drop whole characters, never half a surrogate pair.
                shortened = shortened.dropLast(if (shortened.length >= 2 && shortened[shortened.length - 1].isLowSurrogate()) 2 else 1)
            }
            return shortened + insert + extension
        }

        private const val MAX_NAME_BYTES = 255

        internal fun escapeLike(text: String): String =
            text.replace("\\", "\\\\").replace("%", "\\%").replace("_", "\\_")
    }
}
