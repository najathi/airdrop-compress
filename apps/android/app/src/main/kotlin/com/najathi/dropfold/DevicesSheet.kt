package com.najathi.dropfold

import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp

@Composable
fun DevicesSheet(devices: Devices) {
    val status = devices.status
    var denied by remember { mutableStateOf(false) }
    val ask = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { granted ->
        denied = !granted
        if (granted) devices.run("open_pairing")
    }
    val add = { if (devices.mayConnect()) devices.run("open_pairing") else ask.launch(Devices.PERMISSION) }
    Column(
        Modifier.verticalScroll(rememberScrollState()).padding(horizontal = 24.dp).padding(bottom = 24.dp).navigationBarsPadding(),
        verticalArrangement = Arrangement.spacedBy(16.dp),
    ) {
        Text("Devices", style = MaterialTheme.typography.headlineSmall)
        if (status == null) {
            Problem(devices.problem)
            return@Column
        }
        when (status.pairing) {
            "open" -> Looking(devices, status)
            "calling" -> {
                Text("Connecting…")
                LinearProgressIndicator(Modifier.fillMaxWidth())
                OutlinedButton({ devices.run("close_pairing") }) { Text("Cancel") }
            }
            "asking" -> Compare(devices, status)
            else -> {
                Muted(
                    "Add your computer or another phone, and what one of them converts appears on the others. Files go " +
                        "directly from device to device, encrypted, on your own network, while Dropfold is open here.",
                )
                Button(add, Modifier.fillMaxWidth()) { Text("Add a device") }
            }
        }
        status.notice?.let { Text(it) }
        Problem(devices.problem)
        if (denied || status.devices.isNotEmpty() && !devices.mayConnect()) {
            Problem("Dropfold isn't allowed to find nearby devices. You can allow it in Android's settings under Apps, Dropfold, Permissions.")
        }
        if (status.devices.isNotEmpty()) {
            HorizontalDivider()
            status.devices.forEach { Paired(devices, it) }
            HorizontalDivider()
            Toggle("Share new results", "Files you convert appear on your other devices", status.shareFiles) {
                devices.run("sharing", "files" to it, "settings" to status.shareSettings)
            }
            Toggle("Same options everywhere", "The latest change wins", status.shareSettings) {
                devices.run("sharing", "files" to status.shareFiles, "settings" to it)
            }
        }
    }
}

@Composable
private fun Problem(text: String?) {
    if (text != null) Text(text, color = MaterialTheme.colorScheme.error, style = MaterialTheme.typography.bodyMedium)
}

@Composable
private fun Looking(devices: Devices, status: DeviceStatus) {
    var address by rememberSaveable { mutableStateOf("") }
    Text("Looking for devices…", style = MaterialTheme.typography.titleMedium)
    LinearProgressIndicator(Modifier.fillMaxWidth())
    Muted("On the other device, open Devices in Dropfold and choose Add a device. This one is called ${status.name}.")
    for (other in status.nearby) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Text(other.name, Modifier.weight(1f))
            Button({ devices.run("pair", "id" to other.id) }) { Text("Pair") }
        }
    }
    OutlinedTextField(
        value = address,
        onValueChange = { address = it.trim() },
        modifier = Modifier.fillMaxWidth(),
        label = { Text("Not listed? Enter its address") },
        placeholder = { Text("As shown on the other device") },
        singleLine = true,
        keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Uri),
        trailingIcon = {
            TextButton({ devices.run("pair_address", "address" to address) }, enabled = address.isNotEmpty()) { Text("Connect") }
        },
    )
    status.address?.let { Muted("This phone's address is $it.") }
    OutlinedButton({ devices.run("close_pairing") }) { Text("Cancel") }
}

@Composable
private fun Compare(devices: Devices, status: DeviceStatus) {
    Text(if (status.answered) "Waiting for ${status.asker}…" else "Does ${status.asker} show the same number?")
    Text(
        status.code,
        Modifier.fillMaxWidth(),
        style = MaterialTheme.typography.displayMedium,
        textAlign = TextAlign.Center,
    )
    if (status.answered) return
    Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(12.dp)) {
        OutlinedButton({ devices.run("answer", "same" to false) }, Modifier.weight(1f)) { Text("No") }
        Button({ devices.run("answer", "same" to true) }, Modifier.weight(1f)) { Text("Yes, pair") }
    }
}

@Composable
private fun Paired(devices: Devices, device: Device) {
    var removing by remember { mutableStateOf(false) }
    val files = if (device.waiting == 1) "1 file waiting" else "${device.waiting} files waiting"
    Row(verticalAlignment = Alignment.CenterVertically) {
        Column(Modifier.weight(1f)) {
            Text(device.name, style = MaterialTheme.typography.titleSmall)
            Muted(
                device.problem ?: when {
                    device.presence == "syncing" -> "Syncing…"
                    device.presence == "nearby" -> if (device.waiting > 0) "Nearby, $files" else "Up to date"
                    else -> if (device.waiting > 0) "Not here now, $files" else "Not here now"
                },
            )
        }
        TextButton({ removing = true }) { Text("Remove") }
    }
    if (removing) {
        AlertDialog(
            onDismissRequest = { removing = false },
            title = { Text("Remove ${device.name}?") },
            text = { Text("It no longer sends files here or gets any. Files that were shared stay on both devices.") },
            confirmButton = {
                TextButton({
                    removing = false
                    devices.run("remove", "key" to device.key)
                }) { Text("Remove") }
            },
            dismissButton = { TextButton({ removing = false }) { Text("Cancel") } },
        )
    }
}

@Composable
private fun Toggle(title: String, hint: String, on: Boolean, change: (Boolean) -> Unit) {
    Row(verticalAlignment = Alignment.CenterVertically) {
        Column(Modifier.weight(1f)) {
            Text(title, style = MaterialTheme.typography.titleSmall)
            Muted(hint)
        }
        Switch(on, change)
    }
}
