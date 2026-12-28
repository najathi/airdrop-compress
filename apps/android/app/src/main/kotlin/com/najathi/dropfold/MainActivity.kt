package com.najathi.dropfold

import android.content.ActivityNotFoundException
import android.content.Intent
import android.net.Uri
import android.os.Bundle
import android.text.format.Formatter
import android.widget.Toast
import androidx.activity.ComponentActivity
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.result.contract.ActivityResultContracts
import androidx.activity.viewModels
import androidx.compose.foundation.clickable
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilterChip
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Slider
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TopAppBar
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.core.content.IntentCompat
import kotlin.math.abs
import kotlin.math.roundToInt

private val Light = lightColorScheme(
    primary = Color(0xFF0B7F6C), onPrimary = Color.White,
    secondaryContainer = Color(0xFFCDEDE5), onSecondaryContainer = Color(0xFF06231E),
    background = Color(0xFFF4F7F6), surface = Color(0xFFF4F7F6),
    onBackground = Color(0xFF14211F), onSurface = Color(0xFF14211F), onSurfaceVariant = Color(0xFF566662),
    surfaceContainerLow = Color.White, surfaceContainerHighest = Color(0xFFE3EAE8), outlineVariant = Color(0xFFD3DCD9),
)
private val Dark = darkColorScheme(
    primary = Color(0xFF2CCFB3), onPrimary = Color(0xFF06231E),
    secondaryContainer = Color(0xFF1F4A42), onSecondaryContainer = Color(0xFFD5F5EE),
    background = Color(0xFF121716), surface = Color(0xFF121716),
    onBackground = Color(0xFFEEF3F2), onSurface = Color(0xFFEEF3F2), onSurfaceVariant = Color(0xFFA0ADAA),
    surfaceContainerLow = Color(0xFF1D2423), surfaceContainerHighest = Color(0xFF36403E), outlineVariant = Color(0xFF36403E),
)

class MainActivity : ComponentActivity() {
    private val work: Work by viewModels()

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        // After a rotation the same intent comes again; its files are already in the list.
        if (savedInstanceState == null) receive(intent)
        setContent {
            MaterialTheme(colorScheme = if (isSystemInDarkTheme()) Dark else Light) { App(work) }
        }
    }

    override fun onStart() {
        super.onStart()
        work.devices.show(true)
    }

    override fun onStop() {
        super.onStop()
        work.devices.show(false)
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        receive(intent)
    }

    /** Files shared from another app. */
    private fun receive(intent: Intent) {
        val extra = Intent.EXTRA_STREAM
        val files = when (intent.action) {
            Intent.ACTION_SEND -> listOfNotNull(IntentCompat.getParcelableExtra(intent, extra, Uri::class.java))
            Intent.ACTION_SEND_MULTIPLE ->
                IntentCompat.getParcelableArrayListExtra(intent, extra, Uri::class.java).orEmpty()
            else -> emptyList()
        }
        // Only what other apps offer: a file path could point at this app's own data.
        work.add(files.filter { it.scheme == "content" })
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun App(work: Work) {
    var showOptions by rememberSaveable { mutableStateOf(false) }
    var showDevices by rememberSaveable { mutableStateOf(false) }
    val context = LocalContext.current
    val choose = rememberLauncherForActivityResult(ActivityResultContracts.OpenMultipleDocuments(), work::add)
    Scaffold(
        topBar = {
            TopAppBar(
                title = { Text("Dropfold") },
                actions = {
                    TextButton(onClick = { showDevices = true }) { Text("Devices") }
                    TextButton(onClick = { showOptions = true }) { Text("Options") }
                },
            )
        },
        bottomBar = {
            Button(
                onClick = {
                    try {
                        choose.launch(arrayOf("*/*"))
                    } catch (_: ActivityNotFoundException) {
                        val text = "This device has no file picker. Share files to Dropfold from another app instead."
                        Toast.makeText(context, text, Toast.LENGTH_LONG).show()
                    }
                },
                modifier = Modifier.fillMaxWidth().navigationBarsPadding().padding(16.dp),
            ) { Text("Choose files", Modifier.padding(vertical = 6.dp)) }
        },
    ) { space ->
        if (work.items.isEmpty()) {
            Column(
                Modifier.padding(space).padding(32.dp).fillMaxWidth(),
                horizontalAlignment = Alignment.CenterHorizontally,
                verticalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                Text("Smaller photos, readable documents", style = MaterialTheme.typography.headlineSmall, textAlign = TextAlign.Center)
                Muted(
                    "Choose files here, or share them to Dropfold from any app. Photos become ${label(work.options.format)}, " +
                        "documents become Markdown.",
                    TextAlign.Center,
                )
                Muted("Results are saved in Download/Dropfold. Nothing is uploaded: files go only to your own devices, if you add them.", TextAlign.Center)
            }
        } else {
            LazyColumn(contentPadding = space) {
                items(work.items, key = Item::id) { Entry(it) }
            }
        }
    }
    if (showOptions) {
        ModalBottomSheet(onDismissRequest = { showOptions = false }) { OptionsSheet(work.options, work::change) }
    }
    if (showDevices) {
        val close = {
            showDevices = false
            work.devices.run("close_pairing")
        }
        ModalBottomSheet(close, sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)) {
            DevicesSheet(work.devices)
        }
    }
}

@Composable
fun Muted(text: String, align: TextAlign = TextAlign.Start) {
    Text(text, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant, textAlign = align)
}

@Composable
private fun Entry(item: Item) {
    val context = LocalContext.current
    val state = item.state
    val files = when (state) {
        is State.Done -> state.files
        is State.Received -> listOf(state.file)
        else -> emptyList()
    }
    fun open() {
        val file = files.firstOrNull() ?: return
        val view = Intent(Intent.ACTION_VIEW).setDataAndType(file.uri, file.type)
            .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
        context.startActivity(Intent.createChooser(view, null))
    }
    fun share() {
        val send = Intent(Intent.ACTION_SEND_MULTIPLE)
            .setType(files.map(Saved::type).distinct().singleOrNull() ?: "*/*")
            .putParcelableArrayListExtra(Intent.EXTRA_STREAM, ArrayList(files.map(Saved::uri)))
            .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
        context.startActivity(Intent.createChooser(send, null))
    }
    Row(
        Modifier.fillMaxWidth().clickable(enabled = files.isNotEmpty(), onClick = ::open).padding(16.dp, 12.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(4.dp)) {
            Text(item.name, maxLines = 1, overflow = TextOverflow.Ellipsis)
            when (state) {
                State.Waiting -> Muted("Waiting")
                State.Converting -> LinearProgressIndicator(Modifier.fillMaxWidth())
                is State.Failed ->
                    Text(state.reason, color = MaterialTheme.colorScheme.error, style = MaterialTheme.typography.bodyMedium)
                is State.Received -> Muted("From ${state.from}")
                is State.Done -> {
                    val first = state.files.first()
                    if (first.type.startsWith("image/")) {
                        val saved = (100 - first.size * 100.0 / state.before).roundToInt()
                        val change = "${abs(saved)}% ${if (saved >= 0) "smaller" else "larger"}"
                        fun size(bytes: Int) = Formatter.formatShortFileSize(context, bytes.toLong())
                        Muted("${size(state.before)} to ${size(first.size)}, $change")
                    } else {
                        Muted("Saved as ${first.name}")
                    }
                }
            }
        }
        if (files.isNotEmpty()) TextButton(onClick = ::share) { Text("Share") }
    }
    HorizontalDivider()
}

private fun label(format: String) = when (format) {
    "webp" -> "WebP"
    "avif" -> "AVIF"
    "jpeg" -> "JPEG"
    else -> "the smallest format"
}

@Composable
private fun OptionsSheet(options: Options, change: (Options) -> Unit) {
    Column(
        Modifier.verticalScroll(rememberScrollState()).padding(horizontal = 24.dp).padding(bottom = 24.dp).navigationBarsPadding(),
        verticalArrangement = Arrangement.spacedBy(16.dp),
    ) {
        val formats = listOf("webp" to "WebP", "avif" to "AVIF", "jpeg" to "JPEG", "auto" to "Smallest")
        Choice("Format", formats, options.format) { change(options.copy(format = it)) }
        options.quality[options.format]?.let { quality ->
            Column {
                Text("Quality $quality", style = MaterialTheme.typography.titleSmall)
                Slider(
                    value = quality.toFloat(),
                    onValueChange = { change(options.copy(quality = options.quality + (options.format to it.roundToInt()))) },
                    valueRange = 1f..100f,
                )
            }
        }
        val edges = listOf(0 to "Original", 2560 to "2560 px", 1920 to "1920 px", 1280 to "1280 px", 800 to "800 px")
        Choice("Longest edge", edges, options.maxDimension) { change(options.copy(maxDimension = it)) }
        val sizes = listOf(0 to "None", 100 to "100 KB", 200 to "200 KB", 500 to "500 KB", 1000 to "1 MB")
        Choice("Target size", sizes, options.targetSizeKb) { change(options.copy(targetSizeKb = it)) }
        val details = listOf("keep" to "Keep", "no_location" to "Remove location", "strip" to "Remove all")
        Choice("Photo details", details, options.metadata) { change(options.copy(metadata = it)) }
        Row(verticalAlignment = Alignment.CenterVertically) {
            Column(Modifier.weight(1f)) {
                Text("Web-friendly names", style = MaterialTheme.typography.titleSmall)
                Muted("“Beach Day.heic” becomes “beach-day.webp”")
            }
            Switch(options.seoNames, { change(options.copy(seoNames = it)) })
        }
        val context = LocalContext.current
        Muted("Dropfold ${context.packageManager.getPackageInfo(context.packageName, 0).versionName}")
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun <T> Choice(title: String, options: List<Pair<T, String>>, chosen: T, choose: (T) -> Unit) {
    Column {
        Text(title, style = MaterialTheme.typography.titleSmall)
        FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            for ((value, label) in options) FilterChip(value == chosen, { choose(value) }, { Text(label) })
        }
    }
}
