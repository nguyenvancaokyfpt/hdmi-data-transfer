package com.hdmitodata.receiver

import android.Manifest
import android.content.ActivityNotFoundException
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.view.WindowManager
import android.widget.Toast
import androidx.activity.ComponentActivity
import androidx.activity.SystemBarStyle
import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.darkColorScheme
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.graphics.Color
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.lifecycleScope
import androidx.lifecycle.repeatOnLifecycle
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.launch

class MainActivity : ComponentActivity() {
    private val settings get() = (application as App).settings
    private val receiver get() = (application as App).receiver

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge(SystemBarStyle.dark(0), SystemBarStyle.dark(0))
        lifecycleScope.launch { settings.options.collect(::applyScreen) }
        lifecycleScope.launch {
            repeatOnLifecycle(Lifecycle.State.STARTED) {
                combine(receiver.state, settings.options) { s, o -> s.connected && o.background }.distinctUntilChanged().collect { on ->
                    val service = Intent(this@MainActivity, ReceiverService::class.java)
                    if (on) startForegroundService(service) else if (!settings.options.value.background) stopService(service)
                }
            }
        }
        setContent {
            MaterialTheme(darkColorScheme(primary = Lime, onPrimary = Bg, background = Bg, surface = Bg, onBackground = Ink, onSurface = Ink,
                onSurfaceVariant = Muted, surfaceContainerHighest = Cell, outline = Color(0xFF6E8B7A), secondaryContainer = Cell, onSecondaryContainer = Lime)) {
                val s by receiver.state.collectAsStateWithLifecycle()
                val c by receiver.claude.collectAsStateWithLifecycle()
                val o by settings.options.collectAsStateWithLifecycle()
                var inSettings by rememberSaveable { mutableStateOf(false) }
                val camera = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { ok ->
                    if (ok) receiver.connect(ask = true) else toast(getString(R.string.camera_needed))
                }
                val notify = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) {}
                val folder = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocumentTree()) { uri -> if (uri != null) chooseFolder(uri) }

                // Ask for the notification permission once, when a card is connected and background mode is on
                LaunchedEffect(s.connected, o.background) {
                    if (Build.VERSION.SDK_INT >= 33 && s.connected && o.background && !settings.askedNotifications &&
                        checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED) {
                        settings.askedNotifications = true
                        notify.launch(Manifest.permission.POST_NOTIFICATIONS)
                    }
                }
                if (c.code.isNotEmpty()) PairDialog(c.code, receiver::confirmPairing)
                if (inSettings) {
                    BackHandler { inSettings = false }
                    SettingsScreen(o, c, onForget = receiver::forgetPairing, onBack = { inSettings = false }, onChange = settings::update,
                        onPickFolder = { folder.launch(o.folder) }, onResetFolder = { settings.update { it.copy(folder = null) } })
                } else {
                    ReceiveScreen(s, c, onSettings = { inSettings = true }, onCamera = { camera.launch(Manifest.permission.CAMERA) },
                        onConnect = { receiver.connect(ask = true) }, onOpen = ::open)
                }
            }
        }
    }

    override fun onResume() {
        super.onResume()
        receiver.connect(ask = receiver.state.value.phase != Phase.NEED_USB) // after a refusal, wait for the button
    }

    override fun onStop() {
        super.onStop()
        if (!settings.options.value.background && !isChangingConfigurations) receiver.turnOff()
    }

    private fun applyScreen(o: Options) {
        if (o.keepScreenOn) window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
        else window.clearFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
        window.attributes = window.attributes.apply {
            screenBrightness = when (o.brightness) {
                Brightness.SYSTEM -> WindowManager.LayoutParams.BRIGHTNESS_OVERRIDE_NONE
                Brightness.LOWEST -> MIN_LEVEL
                Brightness.CUSTOM -> o.level.coerceIn(MIN_LEVEL, 1f)
            }
        }
    }

    private fun chooseFolder(uri: Uri) {
        try {
            contentResolver.takePersistableUriPermission(uri, Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_GRANT_WRITE_URI_PERMISSION)
            settings.update { it.copy(folder = uri) }
        } catch (_: SecurityException) {
            toast(getString(R.string.folder_unusable))
        }
    }

    private fun open(f: Saved) {
        try {
            startActivity(Intent(Intent.ACTION_VIEW).setDataAndType(f.uri, f.mime).addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION))
        } catch (_: ActivityNotFoundException) {
            toast(getString(R.string.no_app, f.place))
        }
    }

    private fun toast(text: String) = Toast.makeText(this, text, Toast.LENGTH_LONG).show()

    private companion object { const val MIN_LEVEL = 0.004f } // 0 can turn the screen off completely on some phones
}
