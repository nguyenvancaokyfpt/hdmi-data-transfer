package com.hdmitodata.receiver

import android.app.LocaleManager
import android.content.Context
import android.os.Build
import android.os.LocaleList
import androidx.annotation.RequiresApi
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import java.util.Locale

internal val Bg = Color(0xFF0E1B16)
internal val Cell = Color(0xFF1D3329)
internal val Lime = Color(0xFFB8EE4A)
internal val Ink = Color(0xFFE6F2EA)
internal val Muted = Color(0xFF9DB8A8)
private val Alert = Color(0xFFFFB59A)

@Composable
fun ReceiveScreen(s: State, c: ClaudeState, onSettings: () -> Unit, onCamera: () -> Unit, onConnect: () -> Unit, onOpen: (Saved) -> Unit) {
    val title = when (s.phase) {
        Phase.NO_CARD -> stringResource(R.string.title_no_card)
        Phase.NEED_CAMERA -> stringResource(R.string.title_need_camera)
        Phase.NEED_USB -> stringResource(R.string.title_need_usb)
        Phase.READY -> stringResource(R.string.ready)
        Phase.RECEIVING -> stringResource(R.string.title_receiving)
        Phase.SAVING -> stringResource(R.string.title_saving)
        Phase.DONE -> stringResource(R.string.title_done)
        Phase.OFF -> stringResource(R.string.title_off)
        Phase.ERROR -> stringResource(R.string.title_error)
    }
    val detail = when (s.phase) {
        Phase.NO_CARD -> stringResource(R.string.detail_no_card)
        Phase.NEED_CAMERA -> stringResource(R.string.detail_need_camera)
        Phase.NEED_USB -> stringResource(R.string.detail_need_usb)
        Phase.READY -> s.message.ifEmpty { stringResource(R.string.detail_ready) }
        Phase.RECEIVING, Phase.ERROR -> s.message
        Phase.SAVING -> ""
        Phase.DONE -> s.saved?.let {
            stringResource(if (it.warning) R.string.saved_fallback else R.string.saved_to, it.place) + " " + stringResource(R.string.ready_next)
        } ?: ""
        Phase.OFF -> stringResource(R.string.detail_off)
    }
    val busy = s.phase == Phase.RECEIVING || s.phase == Phase.SAVING || s.phase == Phase.DONE
    Column(Modifier.fillMaxSize().background(Bg).safeDrawingPadding(), horizontalAlignment = Alignment.CenterHorizontally) {
        Row(Modifier.fillMaxWidth().padding(start = 24.dp, end = 12.dp, top = 8.dp), verticalAlignment = Alignment.CenterVertically) {
            Text("HDMI Data", Modifier.weight(1f), color = Ink, fontSize = 18.sp, fontWeight = FontWeight.SemiBold)
            IconButton(onSettings) { Icon(painterResource(R.drawable.ic_settings), stringResource(R.string.settings), tint = Ink) }
        }
        if (s.connected && (c.paired || c.link != ClaudeLink.OFF)) ClaudeRow(c)
        Column(Modifier.fillMaxSize().padding(horizontal = 24.dp).padding(top = 8.dp, bottom = 20.dp), horizontalAlignment = Alignment.CenterHorizontally) {
            DataGrid(s.progress, Modifier.weight(1f).fillMaxWidth())
            // Fixed height so the grid does not jump between states
            Column(Modifier.heightIn(min = 270.dp).padding(top = 20.dp), horizontalAlignment = Alignment.CenterHorizontally) {
                if (busy) Text("${(s.progress * 100).toInt()}%", color = Lime, fontSize = 60.sp, fontWeight = FontWeight.SemiBold, lineHeight = 64.sp)
                Text(title, color = if (s.phase == Phase.ERROR) Alert else Ink, fontSize = 22.sp, fontWeight = FontWeight.Medium)
                Text(detail, Modifier.padding(top = 6.dp).heightIn(min = 44.dp), color = Muted, fontSize = 15.sp, lineHeight = 21.sp, textAlign = TextAlign.Center)
                if (busy) {
                    Text(s.name, Modifier.padding(top = 12.dp), color = Ink, fontSize = 17.sp, maxLines = 1, overflow = TextOverflow.MiddleEllipsis)
                    Row(Modifier.fillMaxWidth().padding(top = 16.dp)) {
                        Stat(stringResource(R.string.stat_size), bytes(s.size.toDouble()))
                        Stat(stringResource(R.string.stat_speed), bytes(s.bytesPerSec) + "/s")
                        Stat(stringResource(R.string.stat_time), num(s.seconds) + " s")
                        Stat(stringResource(R.string.stat_bad), num(s.badPercent) + "%")
                    }
                }
            }
            Box(Modifier.heightIn(min = 52.dp).fillMaxWidth(), contentAlignment = Alignment.Center) {
                when (s.phase) {
                    Phase.NEED_CAMERA -> Action(stringResource(R.string.allow_camera), onCamera)
                    Phase.NEED_USB -> Action(stringResource(R.string.allow_card), onConnect)
                    Phase.OFF -> Action(stringResource(R.string.turn_on), onConnect)
                    Phase.DONE -> s.saved?.let { f -> Action(stringResource(R.string.open_file)) { onOpen(f) } }
                    else -> {}
                }
            }
        }
    }
}

/** One phrase about Claude's state, shared by the screen and the notification. */
fun claudeText(context: Context, c: ClaudeState): String = when {
    c.link == ClaudeLink.PAIRING -> if (c.confirmed) context.getString(R.string.claude_confirm_pc) else context.getString(R.string.claude_pairing)
    c.link == ClaudeLink.OFF -> context.getString(R.string.claude_off)
    c.network.isEmpty() -> context.getString(R.string.claude_no_network)
    c.active > 0 -> context.getString(R.string.claude_replying, networkLabel(context, c.network))
    else -> context.getString(R.string.claude_ready, networkLabel(context, c.network))
}

@Composable
private fun ClaudeRow(c: ClaudeState) {
    val good = c.link == ClaudeLink.ON && c.network.isNotEmpty()
    Row(Modifier.fillMaxWidth().padding(horizontal = 24.dp, vertical = 8.dp), verticalAlignment = Alignment.CenterVertically) {
        Icon(painterResource(R.drawable.ic_link), null, Modifier.size(20.dp), tint = if (good) Lime else Muted)
        Column(Modifier.weight(1f).padding(start = 12.dp)) {
            Text(stringResource(R.string.claude_status, claudeText(LocalContext.current, c)), color = Ink, fontSize = 15.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
            if (c.error.isNotEmpty()) Text(c.error, color = Alert, fontSize = 13.sp, lineHeight = 18.sp, maxLines = 2, overflow = TextOverflow.Ellipsis)
            else if (c.total > 0) Text(stringResource(R.string.claude_usage, c.total, bytes(c.bytes.toDouble())), color = Muted, fontSize = 13.sp)
        }
        if (c.active > 0) CircularProgressIndicator(Modifier.size(18.dp), color = Lime, strokeWidth = 2.dp)
    }
}

@Composable
fun PairDialog(code: String, onAnswer: (Boolean) -> Unit) = AlertDialog(
    onDismissRequest = {},
    containerColor = Cell,
    title = { Text(stringResource(R.string.pair_title)) },
    text = {
        Column(Modifier.fillMaxWidth(), horizontalAlignment = Alignment.CenterHorizontally) {
            Text(stringResource(R.string.pair_question), color = Ink, fontSize = 16.sp)
            Text(code, Modifier.padding(vertical = 16.dp), color = Lime, fontSize = 40.sp, fontWeight = FontWeight.Bold)
            Text(stringResource(R.string.pair_effect), color = Muted, fontSize = 14.sp, lineHeight = 20.sp)
        }
    },
    confirmButton = { Button({ onAnswer(true) }) { Text(stringResource(R.string.pair_yes)) } },
    dismissButton = { TextButton({ onAnswer(false) }) { Text(stringResource(R.string.pair_no)) } },
)

@Composable
fun SettingsScreen(o: Options, c: ClaudeState, onForget: () -> Unit, onBack: () -> Unit, onChange: ((Options) -> Options) -> Unit, onPickFolder: () -> Unit, onResetFolder: () -> Unit) {
    Column(Modifier.fillMaxSize().background(Bg).safeDrawingPadding()) {
        Row(Modifier.fillMaxWidth().padding(start = 12.dp, end = 24.dp, top = 8.dp), verticalAlignment = Alignment.CenterVertically) {
            IconButton(onBack) { Icon(painterResource(R.drawable.ic_back), stringResource(R.string.back), tint = Ink) }
            Text(stringResource(R.string.settings), Modifier.padding(start = 4.dp), color = Ink, fontSize = 18.sp, fontWeight = FontWeight.SemiBold)
        }
        Column(Modifier.verticalScroll(rememberScrollState()).padding(horizontal = 24.dp).padding(bottom = 24.dp)) {
            Heading(stringResource(R.string.save_location))
            Text(Storage.label(LocalContext.current, o.folder), color = Ink, fontSize = 17.sp)
            Row(Modifier.padding(top = 10.dp), horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                OutlinedButton(onPickFolder) { Text(stringResource(R.string.choose_folder)) }
                if (o.folder != null) TextButton(onResetFolder) { Text(stringResource(R.string.use_download)) }
            }

            Heading(stringResource(R.string.receiving_files))
            Toggle(stringResource(R.string.background), stringResource(R.string.background_detail), o.background) { v -> onChange { it.copy(background = v) } }

            Heading(stringResource(R.string.claude_on_pc))
            if (c.paired) {
                Toggle(stringResource(R.string.claude_allow), stringResource(R.string.claude_allow_detail), o.claude) { v -> onChange { it.copy(claude = v) } }
                if (o.claude) {
                    Text(stringResource(R.string.which_network), Modifier.padding(top = 12.dp, bottom = 4.dp), color = Ink, fontSize = 17.sp)
                    Column(Modifier.selectableGroup()) {
                        Choice(stringResource(R.string.automatic), o.network == NetworkChoice.AUTO) { onChange { it.copy(network = NetworkChoice.AUTO) } }
                        Choice(stringResource(R.string.wifi_only), o.network == NetworkChoice.WIFI) { onChange { it.copy(network = NetworkChoice.WIFI) } }
                        Choice(stringResource(R.string.mobile_only), o.network == NetworkChoice.MOBILE) { onChange { it.copy(network = NetworkChoice.MOBILE) } }
                    }
                    Text(if (c.network.isEmpty()) stringResource(R.string.no_network_now) else stringResource(R.string.using_network, networkLabel(LocalContext.current, c.network)), color = Muted, fontSize = 14.sp)
                }
                OutlinedButton(onForget, Modifier.padding(top = 12.dp)) { Text(stringResource(R.string.unpair)) }
            } else {
                Text(stringResource(R.string.not_paired), color = Muted, fontSize = 15.sp, lineHeight = 21.sp)
            }

            Heading(stringResource(R.string.screen_section))
            Toggle(stringResource(R.string.keep_on), stringResource(R.string.keep_on_detail), o.keepScreenOn) { v -> onChange { it.copy(keepScreenOn = v) } }
            Text(stringResource(R.string.brightness), Modifier.padding(top = 12.dp, bottom = 4.dp), color = Ink, fontSize = 17.sp)
            Column(Modifier.selectableGroup()) {
                Choice(stringResource(R.string.follow_system), o.brightness == Brightness.SYSTEM) { onChange { it.copy(brightness = Brightness.SYSTEM) } }
                Choice(stringResource(R.string.lowest), o.brightness == Brightness.LOWEST) { onChange { it.copy(brightness = Brightness.LOWEST) } }
                Choice(stringResource(R.string.custom), o.brightness == Brightness.CUSTOM) { onChange { it.copy(brightness = Brightness.CUSTOM) } }
            }
            if (o.brightness == Brightness.CUSTOM) {
                val level = stringResource(R.string.brightness_level)
                Slider(o.level, { v -> onChange { it.copy(level = v) } }, Modifier.semantics { contentDescription = level })
            }

            if (Build.VERSION.SDK_INT >= 33) LanguageSection()
        }
    }
}

/** Android 13 and later keep a language per app; older versions follow the system. */
@RequiresApi(33)
@Composable
private fun LanguageSection() {
    val manager = LocalContext.current.getSystemService(LocaleManager::class.java)
    var chosen by remember { mutableStateOf(manager.applicationLocales.toLanguageTags().substringBefore('-')) }
    Heading(stringResource(R.string.language))
    Column(Modifier.selectableGroup()) {
        for ((tag, name) in listOf("" to stringResource(R.string.follow_system), "en" to "English", "vi" to "Tiếng Việt")) {
            Choice(name, chosen == tag) {
                chosen = tag
                manager.applicationLocales = LocaleList.forLanguageTags(tag)
            }
        }
    }
}

@Composable
private fun Heading(text: String) = Text(text, Modifier.padding(top = 28.dp, bottom = 10.dp), color = Lime, fontSize = 14.sp, fontWeight = FontWeight.Medium)

@Composable
private fun Toggle(title: String, detail: String, on: Boolean, onChange: (Boolean) -> Unit) =
    Row(Modifier.fillMaxWidth().toggleable(on, role = Role.Switch, onValueChange = onChange).padding(vertical = 8.dp), verticalAlignment = Alignment.CenterVertically) {
        Column(Modifier.weight(1f).padding(end = 16.dp)) {
            Text(title, color = Ink, fontSize = 17.sp)
            Text(detail, color = Muted, fontSize = 14.sp, lineHeight = 20.sp)
        }
        Switch(on, null)
    }

@Composable
private fun Choice(title: String, selected: Boolean, onSelect: () -> Unit) =
    Row(Modifier.fillMaxWidth().selectable(selected, role = Role.RadioButton, onClick = onSelect).heightIn(min = 48.dp), verticalAlignment = Alignment.CenterVertically) {
        RadioButton(selected, null)
        Text(title, Modifier.padding(start = 12.dp), color = Ink, fontSize = 16.sp)
    }

@Composable
private fun Action(text: String, onClick: () -> Unit) =
    Button(onClick, Modifier.fillMaxWidth().height(52.dp)) { Text(text, fontSize = 16.sp) }

@Composable
private fun RowScope.Stat(label: String, value: String) = Column(Modifier.weight(1f), horizontalAlignment = Alignment.CenterHorizontally) {
    Text(value, color = Ink, fontSize = 15.sp, fontWeight = FontWeight.Medium, maxLines = 1)
    Text(label, color = Muted, fontSize = 12.sp, maxLines = 1)
}

/** A grid that lights up with progress, echoing the data frames running over HDMI. */
@Composable
private fun DataGrid(progress: Float, modifier: Modifier) {
    val order = remember { (0 until GRID * GRID).shuffled(kotlin.random.Random(4)) }
    Canvas(modifier.clearAndSetSemantics {}) {
        val side = minOf(size.width, size.height)
        val step = side / GRID
        val gap = step * 0.1f
        val at = Offset((size.width - side) / 2, (size.height - side) / 2)
        val lit = (progress * order.size).toInt()
        for (i in order.indices) {
            drawRoundRect(if (order[i] < lit) Lime else Cell,
                Offset(at.x + i % GRID * step + gap / 2, at.y + i / GRID * step + gap / 2),
                Size(step - gap, step - gap), CornerRadius(step * 0.08f))
        }
    }
}

private const val GRID = 16
private fun num(v: Double) = String.format(Locale.getDefault(), "%.1f", v)
private fun bytes(v: Double) = when {
    v >= 1e6 -> num(v / 1e6) + " MB"
    v >= 1e3 -> num(v / 1e3) + " KB"
    else -> v.toInt().toString() + " B"
}
