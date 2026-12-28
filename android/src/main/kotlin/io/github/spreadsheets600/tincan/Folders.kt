package io.github.spreadsheets600.tincan

import android.app.Activity
import android.content.ActivityNotFoundException
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.Bundle
import android.os.Environment
import android.os.storage.StorageManager
import android.provider.DocumentsContract
import android.util.Log
import android.widget.Toast
import java.io.File
import java.io.IOException
import java.util.concurrent.CompletableFuture

class Folders : Activity() {
    private var chosen: Uri? = null

    override fun onCreate(state: Bundle?) {
        super.onCreate(state)
        if (state != null) return
        try {
            startActivityForResult(Intent(Intent.ACTION_OPEN_DOCUMENT_TREE), 1)
        } catch (error: ActivityNotFoundException) {
            Log.w("tincan", "nothing chooses folders", error)
            finish()
        }
    }

    override fun onActivityResult(code: Int, result: Int, data: Intent?) {
        super.onActivityResult(code, result, data)
        if (result == RESULT_OK) chosen = data?.data
        finish()
    }

    override fun onDestroy() {
        if (isFinishing) asked?.complete(chosen)
        super.onDestroy()
    }

    companion object {
        @Volatile private var asked: CompletableFuture<Uri?>? = null

        fun usual(): File = Environment.getExternalStoragePublicDirectory(Environment.DIRECTORY_DOWNLOADS)

        fun choose(activity: Activity): String {
            val answer = CompletableFuture<Uri?>()
            asked = answer
            activity.runOnUiThread { activity.startActivity(Intent(activity, Folders::class.java)) }
            val tree = answer.get() ?: return ""
            val folder = find(activity, tree)
            if (folder != null && keeps(folder)) return folder.path
            activity.runOnUiThread { Toast.makeText(activity, R.string.not_this_folder, Toast.LENGTH_LONG).show() }
            return ""
        }

        private fun find(context: Context, tree: Uri): File? {
            val id = DocumentsContract.getTreeDocumentId(tree)
            return when (tree.authority) {
                "com.android.externalstorage.documents" -> {
                    val volumes = context.getSystemService(StorageManager::class.java).storageVolumes
                    val name = id.substringBefore(':')
                    val volume = volumes.find { if (name == "primary") it.isPrimary else name.equals(it.uuid, true) }
                    volume?.directory?.resolve(id.substringAfter(':'))
                }
                "com.android.providers.downloads.documents" -> when {
                    id == "downloads" -> usual()
                    id.startsWith("raw:") -> File(id.removePrefix("raw:"))
                    else -> null
                }
                else -> null
            }
        }

        private fun keeps(folder: File): Boolean {
            val trial = File(folder, "Tincan ${System.nanoTime()}.part")
            return try {
                trial.createNewFile() && trial.delete()
            } catch (error: IOException) {
                Log.i("tincan", "files cannot be saved there", error)
                false
            }
        }
    }
}
