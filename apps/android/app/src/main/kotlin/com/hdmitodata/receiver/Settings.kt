package com.hdmitodata.receiver

import android.content.Context
import android.net.Uri
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.asStateFlow

enum class Brightness { SYSTEM, LOWEST, CUSTOM }

data class Options(
    val background: Boolean = true,
    val keepScreenOn: Boolean = true,
    val brightness: Brightness = Brightness.SYSTEM,
    /** 0..1, used when brightness = CUSTOM. */
    val level: Float = 0.3f,
    /** Folder chosen by the user; null = Download. */
    val folder: Uri? = null,
    /** Lets Claude Code on the PC use the phone's network. */
    val claude: Boolean = false,
    val network: NetworkChoice = NetworkChoice.AUTO,
)

class Settings(context: Context) {
    private val prefs = context.getSharedPreferences("settings", Context.MODE_PRIVATE)
    private val _options = MutableStateFlow(
        Options(
            background = prefs.getBoolean("background", true),
            keepScreenOn = prefs.getBoolean("keepScreenOn", true),
            brightness = runCatching { Brightness.valueOf(prefs.getString("brightness", null)!!) }.getOrDefault(Brightness.SYSTEM),
            level = prefs.getFloat("level", 0.3f),
            folder = prefs.getString("folder", null)?.let(Uri::parse),
            claude = prefs.getBoolean("claude", false),
            network = runCatching { NetworkChoice.valueOf(prefs.getString("network", null)!!) }.getOrDefault(NetworkChoice.AUTO),
        ),
    )
    val options = _options.asStateFlow()

    var askedNotifications: Boolean
        get() = prefs.getBoolean("askedNotifications", false)
        set(v) = prefs.edit().putBoolean("askedNotifications", v).apply()

    fun update(change: (Options) -> Options) {
        val o = change(_options.value)
        _options.value = o
        prefs.edit().putBoolean("background", o.background).putBoolean("keepScreenOn", o.keepScreenOn)
            .putString("brightness", o.brightness.name).putFloat("level", o.level).putString("folder", o.folder?.toString())
            .putBoolean("claude", o.claude).putString("network", o.network.name).apply()
    }
}
