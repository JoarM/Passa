package app.passa.platform

import android.app.DownloadManager
import android.content.ActivityNotFoundException
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.Environment
import android.provider.DocumentsContract

/**
 * Opens Downloads › Passa in the system Files app, as a folder.
 *
 * The Downloads view (DownloadManager.ACTION_VIEW_DOWNLOADS) is the
 * fallback only: on many phones it lists every downloaded file in one flat
 * list, so a received folder looks like loose files.
 */
object ReceivedFiles {
    fun intent(): Intent {
        val document = "primary:${Environment.DIRECTORY_DOWNLOADS}/${MediaStoreStorage.FOLDER}"
        val uri: Uri = DocumentsContract.buildDocumentUri(EXTERNAL_STORAGE, document)
        return Intent(Intent.ACTION_VIEW)
            .setDataAndType(uri, DocumentsContract.Document.MIME_TYPE_DIR)
            .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
    }

    fun fallback(): Intent = Intent(DownloadManager.ACTION_VIEW_DOWNLOADS)

    /** For a notification, where nothing can catch a missing app: the folder if a files app opens it. */
    fun best(context: Context): Intent =
        if (intent().resolveActivity(context.packageManager) != null) intent() else fallback()

    fun open(context: Context) {
        try {
            context.startActivity(intent())
        } catch (e: ActivityNotFoundException) {
            try {
                context.startActivity(fallback())
            } catch (e: ActivityNotFoundException) {
                // No files app at all: nothing to open.
            }
        } catch (e: SecurityException) {
            context.startActivity(fallback())
        }
    }

    /** The system storage provider's authority. */
    private const val EXTERNAL_STORAGE = "com.android.externalstorage.documents"
}
