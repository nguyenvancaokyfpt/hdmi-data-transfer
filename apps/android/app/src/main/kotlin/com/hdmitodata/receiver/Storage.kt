package com.hdmitodata.receiver

import android.content.ContentValues
import android.content.Context
import android.net.Uri
import android.os.Environment
import android.provider.DocumentsContract
import android.provider.MediaStore
import android.webkit.MimeTypeMap

/** [warning]: had to save to Download because the chosen folder could not be used. */
data class Saved(val uri: Uri, val mime: String, val place: String, val warning: Boolean = false)

object Storage {
    /** `write` takes ownership of the file descriptor and returns true if everything was written. */
    fun save(context: Context, name: String, folder: Uri?, write: (Int) -> Boolean): Saved {
        val clean = name.trim().ifEmpty { "hdmi.bin" }
        val mime = MimeTypeMap.getSingleton().getMimeTypeFromExtension(clean.substringAfterLast('.', "").lowercase()) ?: "application/octet-stream"
        if (folder != null) {
            runCatching { return saveInTree(context, clean, mime, folder, write) }
        }
        return saveInDownload(context, clean, mime, write).copy(warning = folder != null)
    }

    private fun saveInTree(context: Context, name: String, mime: String, tree: Uri, write: (Int) -> Boolean): Saved {
        val cr = context.contentResolver
        val dir = DocumentsContract.buildDocumentUriUsingTree(tree, DocumentsContract.getTreeDocumentId(tree))
        val uri = DocumentsContract.createDocument(cr, dir, mime, name) ?: error(context.getString(R.string.create_failed))
        try {
            check(write(cr.openFileDescriptor(uri, "w")!!.detachFd()))
        } catch (e: Exception) {
            runCatching { DocumentsContract.deleteDocument(cr, uri) }
            throw e
        }
        return Saved(uri, mime, label(context, tree))
    }

    private fun saveInDownload(context: Context, name: String, mime: String, write: (Int) -> Boolean): Saved {
        val cr = context.contentResolver
        val uri = cr.insert(MediaStore.Downloads.EXTERNAL_CONTENT_URI, ContentValues().apply {
            put(MediaStore.Downloads.DISPLAY_NAME, name)
            put(MediaStore.Downloads.MIME_TYPE, mime)
            put(MediaStore.Downloads.RELATIVE_PATH, Environment.DIRECTORY_DOWNLOADS)
            put(MediaStore.Downloads.IS_PENDING, 1)
        }) ?: error(context.getString(R.string.create_failed))
        try {
            check(write(cr.openFileDescriptor(uri, "w")!!.detachFd())) { context.getString(R.string.write_failed) }
            cr.update(uri, ContentValues().apply { put(MediaStore.Downloads.IS_PENDING, 0) }, null, null)
        } catch (e: Exception) {
            cr.delete(uri, null, null)
            throw e
        }
        return Saved(uri, mime, label(context, null))
    }

    /** Folder name shown to the user, for example "Documents/HDMI". */
    fun label(context: Context, tree: Uri?): String = tree?.let { DocumentsContract.getTreeDocumentId(it).substringAfter(':').ifEmpty { context.getString(R.string.internal_storage) } } ?: "Download"
}
