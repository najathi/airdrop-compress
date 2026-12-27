package com.najathi.dropfold

import android.app.Application
import android.content.ContentValues
import android.content.Context
import android.net.Uri
import android.os.Environment
import android.provider.MediaStore
import android.provider.OpenableColumns
import android.webkit.MimeTypeMap
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.core.content.edit
import androidx.lifecycle.AndroidViewModel
import androidx.lifecycle.viewModelScope
import java.io.IOException
import java.io.OutputStream
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext

class Saved(val name: String, val uri: Uri, val type: String, val size: Int)

sealed interface State {
    data object Waiting : State
    data object Converting : State
    class Done(val before: Int, val files: List<Saved>) : State
    class Received(val from: String, val file: Saved) : State
    class Failed(val reason: String) : State
}

class Item(val id: Long, val name: String) {
    var state by mutableStateOf<State>(State.Waiting)
}

/** Converts files one after the other and saves the results in Download/Dropfold. */
class Work(application: Application) : AndroidViewModel(application) {
    private val resolver = application.contentResolver
    private val preferences = application.getSharedPreferences("settings", Context.MODE_PRIVATE)

    val items = mutableStateListOf<Item>()
    var options by mutableStateOf(Options.fromJson(preferences.getString("options", null)))
        private set

    /** Photos are large; two at once could use up a small phone's memory. */
    private val oneAtATime = Mutex()

    val devices = Devices(application, viewModelScope, ::options, ::receive) { keep(options.with(it)) }

    fun change(new: Options) {
        keep(new)
        devices.share(new)
    }

    private fun keep(new: Options) {
        options = new
        preferences.edit { putString("options", new.toJson()) }
    }

    /** Saves a file from another device next to this phone's own results. */
    private suspend fun receive(file: Arrival) {
        val saved = save(file.name, file.file.length().toInt()) { out -> file.file.inputStream().use { it.copyTo(out) } }
        withContext(Dispatchers.Main) {
            items.add(0, Item(System.nanoTime(), file.name).apply { state = State.Received(file.from, saved) })
        }
    }

    fun add(files: List<Uri>) {
        val chosen = options
        for (file in files) {
            viewModelScope.launch {
                val name = withContext(Dispatchers.IO) { nameOf(file) }
                val item = Item(System.nanoTime(), name)
                items.add(0, item)
                oneAtATime.withLock {
                    item.state = State.Converting
                    item.state = withContext(Dispatchers.Default) { convert(file, name, chosen) }
                }
            }
        }
    }

    private fun convert(file: Uri, name: String, options: Options): State = try {
        val data = resolver.openInputStream(file)?.use { it.readBytes() } ?: throw IOException()
        val files = Converter.run(name, data, options).map { file ->
            save(file.name, file.data.size) { it.write(file.data) }.also { devices.share(file) }
        }
        State.Done(data.size, files)
    } catch (e: ConversionError) {
        State.Failed(e.message.orEmpty())
    } catch (_: SecurityException) {
        State.Failed("The other app didn't allow reading this file")
    } catch (_: OutOfMemoryError) {
        State.Failed("The file is too large for this phone")
    } catch (_: Exception) {
        // Another app's file provider can throw anything; the other files still convert.
        State.Failed("The file couldn't be read or saved")
    }

    private fun nameOf(file: Uri): String {
        val name = try {
            resolver.query(file, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use {
                if (it.moveToFirst()) it.getString(0) else null
            }
        } catch (_: Exception) {
            null
        } ?: file.lastPathSegment ?: "file"
        if ('.' in name) return name
        // Some apps share files without an ending.
        val type = try {
            resolver.getType(file)
        } catch (_: Exception) {
            null
        }
        val ending = MimeTypeMap.getSingleton().getExtensionFromMimeType(type)
        return if (ending == null) name else "$name.$ending"
    }

    private fun save(name: String, size: Int, write: (OutputStream) -> Unit): Saved {
        val ending = name.substringAfterLast('.')
        val type = MimeTypeMap.getSingleton().getMimeTypeFromExtension(ending) ?: "text/markdown"
        val values = ContentValues().apply {
            put(MediaStore.Downloads.DISPLAY_NAME, name)
            put(MediaStore.Downloads.MIME_TYPE, type)
            put(MediaStore.Downloads.RELATIVE_PATH, "${Environment.DIRECTORY_DOWNLOADS}/Dropfold")
            put(MediaStore.Downloads.IS_PENDING, 1)
        }
        val uri = resolver.insert(MediaStore.Downloads.EXTERNAL_CONTENT_URI, values) ?: throw IOException()
        try {
            resolver.openOutputStream(uri)?.use(write) ?: throw IOException()
            values.clear()
            values.put(MediaStore.Downloads.IS_PENDING, 0)
            resolver.update(uri, values, null, null)
        } catch (e: Exception) {
            resolver.delete(uri, null, null)
            throw e
        }
        return Saved(name, uri, type, size)
    }
}
