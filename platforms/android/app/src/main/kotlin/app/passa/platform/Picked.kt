package app.passa.platform

import android.content.ContentResolver
import android.net.Uri
import android.provider.DocumentsContract
import android.provider.DocumentsContract.Document
import android.provider.OpenableColumns
import app.passa.core.SendItem
import app.passa.logic.Format

/** What the user picked to send, ready for the core, and what the card calls it. */
data class Picked(val items: List<SendItem>, val what: String) {
    val totalSize: ULong get() = items.sumOf { (it as? SendItem.Handle)?.size ?: 0uL }
}

/**
 * Turns files and folders from the system picker (the storage access
 * framework) into `SendItem.Handle`s. MediaStoreStorage opens them when
 * their turn comes. Picking grants access until the phone restarts, so no
 * persistable permission is kept.
 *
 * Folders are walked here, not in the core (architecture.md §4.2), keeping
 * the folder structure in each file's relative path. Call off the main
 * thread: a big folder takes a while.
 */
object PickedFiles {
    /** Files from ACTION_OPEN_DOCUMENT (one or more). */
    fun files(resolver: ContentResolver, uris: List<Uri>): Picked {
        val items = uris.mapNotNull { handle(resolver, it) }
        val what = when (items.size) {
            1 -> items[0].relativePath
            else -> "${items.size} items"
        }
        return Picked(items, what)
    }

    /**
     * Files another app shared (ACTION_SEND, ACTION_SEND_MULTIPLE), from
     * any content provider. "3 images" when they're all images.
     */
    fun shared(resolver: ContentResolver, uris: List<Uri>): Picked {
        val readable = uris.filter { it.scheme == ContentResolver.SCHEME_CONTENT }
        val items = readable.mapNotNull { handle(resolver, it) }
        val types = readable.map { resolver.getType(it) }
        return Picked(items, Format.sharedWhat(items.map { it.relativePath }, types))
    }

    private fun handle(resolver: ContentResolver, uri: Uri): SendItem.Handle? = try {
        // Only the columns every provider has: some throw on others.
        resolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME, OpenableColumns.SIZE), null, null, null)
            ?.use { cursor ->
                if (!cursor.moveToFirst()) {
                    return@use null
                }
                val name = cursor.getString(0) ?: uri.lastPathSegment ?: "file"
                val size = if (cursor.isNull(1)) sizeByOpening(resolver, uri) else cursor.getLong(1)
                size?.let { SendItem.Handle(uri.toString(), clean(name), it.toULong(), lastModified(resolver, uri)) }
            }
    } catch (e: Exception) {
        // Gone, or the sharing app took back the permission.
        null
    }

    /** Document providers know when a file changed; others may not. */
    private fun lastModified(resolver: ContentResolver, uri: Uri): Long? = try {
        resolver.query(uri, arrayOf(Document.COLUMN_LAST_MODIFIED), null, null, null)
            ?.use { if (it.moveToFirst() && !it.isNull(0)) it.getLong(0) else null }
    } catch (e: Exception) {
        null
    }

    /** Every file in a folder from ACTION_OPEN_DOCUMENT_TREE, under the folder's name. */
    fun folder(resolver: ContentResolver, tree: Uri): Picked {
        val rootId = DocumentsContract.getTreeDocumentId(tree)
        val rootUri = DocumentsContract.buildDocumentUriUsingTree(tree, rootId)
        val rootName = resolver.query(rootUri, arrayOf(Document.COLUMN_DISPLAY_NAME), null, null, null)
            ?.use { if (it.moveToFirst()) it.getString(0) else null }
            ?: "Folder"
        val items = mutableListOf<SendItem>()
        walk(resolver, tree, rootId, clean(rootName), items)
        return Picked(items, clean(rootName))
    }

    private fun walk(resolver: ContentResolver, tree: Uri, parentId: String, path: String, into: MutableList<SendItem>) {
        val children = DocumentsContract.buildChildDocumentsUriUsingTree(tree, parentId)
        val columns = arrayOf(
            Document.COLUMN_DOCUMENT_ID,
            Document.COLUMN_DISPLAY_NAME,
            Document.COLUMN_MIME_TYPE,
            Document.COLUMN_SIZE,
            Document.COLUMN_LAST_MODIFIED,
        )
        resolver.query(children, columns, null, null, null)?.use { cursor ->
            while (cursor.moveToNext()) {
                val id = cursor.getString(0)
                val name = clean(cursor.getString(1) ?: id)
                val childPath = "$path/$name"
                if (cursor.getString(2) == Document.MIME_TYPE_DIR) {
                    walk(resolver, tree, id, childPath, into)
                } else {
                    val uri = DocumentsContract.buildDocumentUriUsingTree(tree, id)
                    val size = if (cursor.isNull(3)) sizeByOpening(resolver, uri) else cursor.getLong(3)
                    val modified = if (cursor.isNull(4)) null else cursor.getLong(4)
                    if (size != null) {
                        into.add(SendItem.Handle(uri.toString(), childPath, size.toULong(), modified))
                    }
                }
            }
        }
    }

    /** Some providers don't know a file's size until it's opened. */
    private fun sizeByOpening(resolver: ContentResolver, uri: Uri): Long? = try {
        resolver.openFileDescriptor(uri, "r")?.use { it.statSize.takeIf { size -> size >= 0 } }
    } catch (e: Exception) {
        null
    }

    /** A name can't hold "/", which separates folders in an offer path. */
    private fun clean(name: String): String = name.replace('/', '_').ifBlank { "_" }
}
