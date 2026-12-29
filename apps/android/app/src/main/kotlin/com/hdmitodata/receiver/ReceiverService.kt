package com.hdmitodata.receiver

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Intent
import android.content.pm.ServiceInfo
import android.content.res.Configuration
import android.os.IBinder
import android.os.PowerManager
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.launch

/** Keeps the app alive and the CPU awake to receive files in the background or with the screen off. */
class ReceiverService : Service() {
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)
    private lateinit var wake: PowerManager.WakeLock
    private val manager get() = getSystemService(NotificationManager::class.java)
    private var shown = ""
    private var announced: Saved? = null

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onCreate() {
        super.onCreate()
        createChannels()
        wake = getSystemService(PowerManager::class.java).newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "hdmidata:receive")
        val receiver = (application as App).receiver
        startForeground(1, status(receiver.state.value, receiver.claude.value), ServiceInfo.FOREGROUND_SERVICE_TYPE_CONNECTED_DEVICE)
        announced = receiver.state.value.saved
        scope.launch { combine(receiver.state, receiver.claude) { s, c -> s to c }.collect { (s, c) -> show(s, c) } }
    }

    private fun createChannels() {
        manager.createNotificationChannel(NotificationChannel(STATUS, getString(R.string.channel_status), NotificationManager.IMPORTANCE_LOW))
        manager.createNotificationChannel(NotificationChannel(FILES, getString(R.string.channel_files), NotificationManager.IMPORTANCE_DEFAULT))
    }

    /** The user changed the language: rewrite the visible texts. */
    override fun onConfigurationChanged(newConfig: Configuration) {
        super.onConfigurationChanged(newConfig)
        createChannels()
        shown = ""
        val receiver = (application as App).receiver
        show(receiver.state.value, receiver.claude.value)
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        if (intent?.action == STOP) {
            (application as App).receiver.turnOff()
            stopSelf()
        }
        return START_NOT_STICKY
    }

    private fun show(s: State, c: ClaudeState) {
        // Keep the CPU awake only while a card is connected, otherwise let the phone sleep
        if (s.connected && !wake.isHeld) wake.acquire() else if (!s.connected && s.phase != Phase.ERROR && wake.isHeld) wake.release()
        val key = "${s.phase}${s.name}${(s.progress * 20).toInt()}${c.link}${c.active}${c.network}${c.code}"
        if (key != shown) {
            shown = key
            manager.notify(1, status(s, c))
        }
        val f = s.saved
        if (f != null && f != announced) {
            announced = f
            val view = Intent(Intent.ACTION_VIEW).setDataAndType(f.uri, f.mime).addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
            manager.notify(f.uri.hashCode(), Notification.Builder(this, FILES).setSmallIcon(R.drawable.ic_stat).setContentTitle(getString(R.string.received_name, s.name))
                .setContentText(getString(R.string.saved_to, f.place)).setAutoCancel(true)
                .setContentIntent(PendingIntent.getActivity(this, f.uri.hashCode(), view, PendingIntent.FLAG_IMMUTABLE)).build())
        }
    }

    private fun status(s: State, c: ClaudeState): Notification {
        val open = PendingIntent.getActivity(this, 0, Intent(this, MainActivity::class.java), PendingIntent.FLAG_IMMUTABLE)
        val stop = PendingIntent.getService(this, 1, Intent(this, ReceiverService::class.java).setAction(STOP), PendingIntent.FLAG_IMMUTABLE)
        val b = Notification.Builder(this, STATUS).setSmallIcon(R.drawable.ic_stat).setContentIntent(open).setOngoing(true).setOnlyAlertOnce(true)
            .addAction(Notification.Action.Builder(null, getString(R.string.turn_off), stop).build())
        if (s.phase == Phase.RECEIVING) {
            b.setContentTitle(getString(R.string.receiving_name, s.name)).setContentText("${(s.progress * 100).toInt()}%").setProgress(100, (s.progress * 100).toInt(), false)
        } else {
            b.setContentTitle(if (s.connected) getString(R.string.ready) else getString(R.string.card_missing))
            if (c.link != ClaudeLink.OFF) b.setContentText(getString(R.string.claude_status, claudeText(this, c)))
        }
        return b.build()
    }

    override fun onDestroy() {
        scope.cancel()
        if (wake.isHeld) wake.release()
        super.onDestroy()
    }

    companion object {
        private const val STATUS = "status"
        private const val FILES = "files"
        const val STOP = "com.hdmitodata.receiver.STOP"
    }
}
