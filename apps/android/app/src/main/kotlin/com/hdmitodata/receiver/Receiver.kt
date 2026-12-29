package com.hdmitodata.receiver

import android.Manifest
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.content.pm.PackageManager
import android.hardware.usb.UsbConstants
import android.hardware.usb.UsbDevice
import android.hardware.usb.UsbDeviceConnection
import android.hardware.usb.UsbManager
import android.os.Build
import android.os.ParcelFileDescriptor
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

enum class Phase { NO_CARD, NEED_CAMERA, NEED_USB, READY, RECEIVING, SAVING, DONE, OFF, ERROR }

data class State(
    val phase: Phase = Phase.NO_CARD,
    val message: String = "",
    val name: String = "",
    val size: Long = 0,
    val progress: Float = 0f,
    val bytesPerSec: Double = 0.0,
    val seconds: Double = 0.0,
    val badPercent: Double = 0.0,
    val saved: Saved? = null,
) {
    /** Holding the card, with or without a file. */
    val connected get() = phase == Phase.READY || phase == Phase.RECEIVING || phase == Phase.SAVING || phase == Phase.DONE
}

enum class ClaudeLink { OFF, PAIRING, ON }

data class ClaudeState(
    val link: ClaudeLink = ClaudeLink.OFF,
    val paired: Boolean = false,
    /** 6-digit code waiting to be compared, empty if none. */
    val code: String = "",
    val confirmed: Boolean = false,
    val network: String = "",
    val active: Int = 0,
    val total: Long = 0,
    /** Network data used. */
    val bytes: Long = 0,
    val error: String = "",
)

/** Keeps the card connected while the app runs and is always ready for the next file. Main thread only. */
class Receiver(private val app: Context, private val settings: Settings) {
    private val usb = app.getSystemService(UsbManager::class.java)
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)
    private val _state = MutableStateFlow(State())
    val state = _state.asStateFlow()

    private val _claude = MutableStateFlow(ClaudeState(paired = java.io.File(app.filesDir, "claude.key").exists()))
    val claude = _claude.asStateFlow()
    private var network = ""
    private val networks = ClaudeNetwork(app) { name ->
        network = name
        if (handle != 0L) Native.claudeNetwork(handle, name)
        _claude.value = _claude.value.copy(network = name)
    }

    private var connection: UsbDeviceConnection? = null
    private val nativeLock = Any()
    @Volatile private var handle = 0L
    private var watcher: Job? = null
    private var retry: Job? = null

    init {
        val events = object : BroadcastReceiver() {
            override fun onReceive(context: Context, intent: Intent) {
                when (intent.action) {
                    UsbManager.ACTION_USB_DEVICE_DETACHED -> if (card() == null) close(State())
                    UsbManager.ACTION_USB_DEVICE_ATTACHED, PERMISSION -> connect(ask = false)
                }
            }
        }
        val filter = IntentFilter(PERMISSION).apply {
            addAction(UsbManager.ACTION_USB_DEVICE_ATTACHED)
            addAction(UsbManager.ACTION_USB_DEVICE_DETACHED)
        }
        if (Build.VERSION.SDK_INT >= 33) app.registerReceiver(events, filter, Context.RECEIVER_NOT_EXPORTED)
        else @Suppress("UnspecifiedRegisterReceiverFlag") app.registerReceiver(events, filter)
        // Hold a network only when it is allowed and a card is present, to save battery
        scope.launch {
            combine(settings.options, state) { o, s -> o.network.takeIf { o.claude && s.connected } }.distinctUntilChanged().collect(networks::use)
        }
    }

    /** USB device with a video streaming interface (class 14, subclass 2). */
    private fun card(): UsbDevice? = usb.deviceList.values.firstOrNull { videoInterface(it) != null }

    private fun videoInterface(d: UsbDevice) = (0 until d.interfaceCount).map(d::getInterface)
        .firstOrNull { it.interfaceClass == 14 && it.interfaceSubclass == 2 }

    fun connect(ask: Boolean) {
        if (handle != 0L) return
        val device = card() ?: return close(State())
        if (app.checkSelfPermission(Manifest.permission.CAMERA) != PackageManager.PERMISSION_GRANTED) return close(State(Phase.NEED_CAMERA))
        if (!usb.hasPermission(device)) {
            close(State(Phase.NEED_USB))
            if (ask) usb.requestPermission(device, PendingIntent.getBroadcast(app, 0, Intent(PERMISSION).setPackage(app.packageName), PendingIntent.FLAG_MUTABLE))
            return
        }
        try {
            retry?.cancel()
            val c = usb.openDevice(device) ?: throw java.io.IOException(app.getString(R.string.card_open_failed))
            connection = c
            // The HID interface switches the card to exact-pixel mode
            val hid = (0 until device.interfaceCount).map(device::getInterface).firstOrNull { it.interfaceClass == UsbConstants.USB_CLASS_HID }
                ?: throw java.io.IOException(app.getString(R.string.card_unsupported))
            if (!c.claimInterface(videoInterface(device), true) || !c.claimInterface(hid, true)) throw java.io.IOException(app.getString(R.string.card_in_use))
            handle = Native.start(c.fileDescriptor, c.rawDescriptors, 2, app.filesDir.path)
            Native.claudeNetwork(handle, network)
            _state.value = State(Phase.READY)
            watcher = scope.launch { watch() }
        } catch (e: Exception) {
            fail(e.message?.let { coreMessage(app, it) } ?: app.getString(R.string.card_open_failed))
        }
    }

    /** Reports an error, then retries, so the app always gets back to ready. */
    private fun fail(message: String) {
        close(State(Phase.ERROR, message = message))
        retry = scope.launch {
            delay(3000)
            connect(ask = false)
        }
    }

    private suspend fun watch() {
        var lastValid = 0L
        var quiet = 0
        var last: State? = null // the file just finished, still shown while ready for the next one
        while (scope.isActive && handle != 0L) {
            val s = Native.status(handle).lines().associate { it.substringBefore('=') to it.substringAfter('=') }
            fun n(k: String) = s[k]?.toLongOrNull() ?: 0L
            s["usb"]!!.takeIf { it.isNotEmpty() }?.let { m -> scope.launch { fail(coreMessage(app, m)) }; return }
            quiet = if (n("valid") == lastValid) quiet + 1 else 0
            lastValid = n("valid")

            _claude.value = ClaudeState(
                link = when (s["c_link"]) { "on" -> ClaudeLink.ON; "pairing" -> ClaudeLink.PAIRING; else -> ClaudeLink.OFF },
                paired = s["c_paired"] == "true", code = s["c_code"].orEmpty(), confirmed = s["c_confirmed"] == "true", network = network,
                active = n("c_active").toInt(), total = n("c_total"), bytes = n("c_sent") + n("c_received"), error = coreMessage(app, s["c_error"].orEmpty()),
            )
            val seconds = n("ms") / 1000.0
            val base = State(
                name = s["name"]!!.substringAfterLast('/').substringAfterLast('\\'), size = n("size"), seconds = seconds,
                badPercent = 100.0 * n("bad") / (n("good") + n("bad")).coerceAtLeast(1),
            )
            when {
                n("altered") >= 5 -> _state.value = State(Phase.READY, message = app.getString(R.string.colors_altered))
                s["error"]!!.isNotEmpty() -> _state.value = base.copy(phase = Phase.ERROR, message = coreMessage(app, s["error"]!!))
                s["sha"]!!.isEmpty() -> _state.value = last ?: State(Phase.READY)
                s["done"] == "true" -> {
                    if (s["ready"] == "true") {
                        val done = base.copy(phase = Phase.SAVING, progress = 1f, bytesPerSec = base.size / seconds.coerceAtLeast(0.001))
                        _state.value = done
                        val r = withContext(Dispatchers.IO) { runCatching { save(base.name) } }
                        r.onSuccess { last = done.copy(phase = Phase.DONE, saved = it) }
                        r.onFailure { e -> scope.launch { fail(app.getString(R.string.save_failed, base.name, e.message)) }; return }
                    }
                    last?.let { _state.value = it }
                    // The PC stopped sending: forget this file so the same one can be sent again
                    if (quiet >= 10 && handle != 0L) Native.reset(handle)
                }
                quiet >= 50 && handle != 0L -> { // 10 seconds of silence: the PC stopped midway
                    Native.reset(handle)
                    last = State(Phase.READY, message = app.getString(R.string.interrupted, base.name))
                }
                else -> {
                    val p = (n("received").toFloat() / n("needed").coerceAtLeast(1)).coerceAtMost(1f)
                    _state.value = base.copy(phase = Phase.RECEIVING, progress = p, bytesPerSec = base.size * p / seconds.coerceAtLeast(0.1),
                        message = if (quiet > 10) app.getString(R.string.signal_lost) else "")
                }
            }
            delay(200)
        }
    }

    private fun save(name: String) = Storage.save(app, name, settings.options.value.folder) { fd ->
        // Lock so unplugging the card during a write does not free the Rust core in use
        synchronized(nativeLock) {
            if (handle == 0L) { ParcelFileDescriptor.adoptFd(fd).close(); false } else Native.save(handle, fd)
        }
    }

    fun confirmPairing(same: Boolean) {
        if (handle == 0L) return
        Native.claudeConfirm(handle, same)
        if (same) settings.update { it.copy(claude = true) }
    }

    fun forgetPairing() {
        if (handle != 0L) Native.claudeForget(handle) else java.io.File(app.filesDir, "claude.key").delete()
        settings.update { it.copy(claude = false) }
        _claude.value = _claude.value.copy(paired = false, link = ClaudeLink.OFF)
    }

    /** Releases the card at the user's request. */
    fun turnOff() = close(State(Phase.OFF))

    private fun close(next: State) {
        retry?.cancel()
        watcher?.cancel()
        synchronized(nativeLock) {
            val h = handle
            handle = 0
            if (h != 0L) Native.stop(h)
        }
        connection?.close()
        connection = null
        _claude.value = ClaudeState(paired = _claude.value.paired, network = network)
        _state.value = next
    }

    private companion object {
        const val PERMISSION = "com.hdmitodata.receiver.USB_PERMISSION"
    }
}
