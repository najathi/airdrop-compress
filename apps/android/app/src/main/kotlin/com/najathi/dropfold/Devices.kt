package com.najathi.dropfold

import android.Manifest
import android.app.Application
import android.content.pm.PackageManager
import android.net.wifi.WifiManager
import android.os.Build
import android.provider.Settings
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import java.io.File
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import org.json.JSONArray
import org.json.JSONObject

/** The Rust part that talks to other devices: commands and answers as JSON. */
private object Sync {
    init {
        System.loadLibrary("dropfold")
    }

    @JvmStatic
    external fun command(text: String): String

    fun ask(what: String, vararg values: Pair<String, Any>): JSONObject {
        val command = JSONObject().put("do", what)
        values.forEach { (key, value) -> command.put(key, value) }
        return JSONObject(command(command.toString()))
    }
}

class Device(val key: String, val name: String, val presence: String, val waiting: Int, val problem: String?)

class Nearby(val id: String, val name: String)

/** A file from another device that isn't in Download/Dropfold yet. */
class Arrival(val id: String, val name: String, val file: File, val from: String)

/** What the devices screen shows. */
class DeviceStatus(json: JSONObject) {
    val revision = json.getLong("revision")
    val name: String = json.getString("name")
    val address = json.text("address")
    val notice = json.text("notice")
    val shareFiles = json.getBoolean("share_files")
    val shareSettings = json.getBoolean("share_settings")
    val devices = json.getJSONArray("devices").map {
        Device(it.getString("key"), it.getString("name"), it.getString("presence"), it.getInt("waiting"), it.text("problem"))
    }
    val nearby = json.getJSONArray("nearby").map { Nearby(it.getString("id"), it.getString("name")) }

    /** `closed`, `open`, `calling` or `asking`; only the last has the three below. */
    val pairing: String
    val asker: String
    val code: String
    val answered: Boolean

    init {
        val state = json.getJSONObject("pairing")
        pairing = state.getString("is")
        asker = state.optString("name")
        code = state.optString("code")
        answered = state.optBoolean("answered")
    }
}

private fun JSONObject.text(key: String) = if (isNull(key)) null else getString(key)

private fun <T> JSONArray.map(make: (JSONObject) -> T) = List(length()) { make(getJSONObject(it)) }

/** Shares results and options with the person's other devices, while the app is open. */
class Devices(
    private val application: Application,
    private val scope: CoroutineScope,
    private val options: () -> Options,
    private val receive: suspend (Arrival) -> Unit,
    private val adopt: (JSONObject) -> Unit,
) {
    var status by mutableStateOf<DeviceStatus?>(null)
        private set

    /** Why the last action didn't work. */
    var problem by mutableStateOf<String?>(null)
        private set

    private val inFront = MutableStateFlow(false)
    private var changes = 0

    /** Without it Android drops the announcements of other devices to save power. */
    private val announcements = application.getSystemService(WifiManager::class.java)
        .createMulticastLock("devices").apply { setReferenceCounted(false) }

    init {
        scope.launch(Dispatchers.IO) { follow() }
    }

    fun show(visible: Boolean) {
        inFront.value = visible
        if (status != null) run(if (visible) "start" else "stop")
        if (!visible) announcements.release()
    }

    private suspend fun follow() {
        inFront.first { it }
        val name = Settings.Global.getString(application.contentResolver, Settings.Global.DEVICE_NAME) ?: Build.MODEL
        val mine = options()
        val opened = Sync.ask(
            "open",
            "folder" to File(application.noBackupFilesDir, "sync").path,
            "name" to name,
            "settings" to JSONObject(mine.toJson()),
            "changed" to (mine != Options()),
        )
        if (opened.has("error")) {
            withContext(Dispatchers.Main) { problem = opened.getString("error") }
            return
        }
        publish(opened)
        if (inFront.value) Sync.ask("start")
        while (scope.isActive) {
            inFront.first { it }
            val answer = Sync.ask("wait", "revision" to (status?.revision ?: 0))
            answer.optJSONObject("settings")?.let { withContext(Dispatchers.Main) { adopt(it) } }
            publish(answer)
            for (file in answer.getJSONArray("received").map(::arrival)) {
                // One that can't be saved now, for example on a full phone, is tried again later.
                runCatching { receive(file) }.onSuccess { Sync.ask("taken", "id" to file.id) }
            }
        }
    }

    private fun arrival(json: JSONObject) =
        Arrival(json.getString("id"), json.getString("name"), File(json.getString("path")), json.getString("from"))

    private suspend fun publish(json: JSONObject) {
        val new = DeviceStatus(json)
        withContext(Dispatchers.Main) {
            status = new
            val needed = inFront.value && (new.devices.isNotEmpty() || new.pairing != "closed")
            if (needed) announcements.acquire() else announcements.release()
        }
    }

    fun run(what: String, vararg values: Pair<String, Any>) {
        problem = null
        scope.launch(Dispatchers.IO) {
            val answer = Sync.ask(what, *values)
            if (answer.has("error")) withContext(Dispatchers.Main) { problem = answer.getString("error") }
        }
    }

    /** Sends a finished file to the other devices, now or when they are nearby. */
    fun share(file: Finished) {
        if (status?.devices.isNullOrEmpty()) return
        val copy = File.createTempFile("share", null, application.cacheDir)
        try {
            copy.writeBytes(file.data)
            Sync.ask("share", "path" to copy.path, "name" to file.name)
        } finally {
            copy.delete()
        }
    }

    /** Sends the options once they stay the same for a moment: a slider changes them all the time. */
    fun share(options: Options) {
        val change = ++changes
        scope.launch {
            delay(600)
            if (change == changes) run("settings", "values" to JSONObject(options.toJson()))
        }
    }

    companion object {
        /** Android 17 and later ask the person before an app may talk to devices nearby. */
        const val PERMISSION = Manifest.permission.ACCESS_LOCAL_NETWORK
    }

    fun mayConnect() = Build.VERSION.SDK_INT < 37 ||
        application.checkSelfPermission(PERMISSION) == PackageManager.PERMISSION_GRANTED
}
