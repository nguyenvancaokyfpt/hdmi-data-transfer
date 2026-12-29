package com.hdmitodata.receiver

import android.content.Context
import android.net.ConnectivityManager
import android.net.Network
import android.net.NetworkCapabilities
import android.net.NetworkRequest
import android.os.Handler
import android.os.Looper

enum class NetworkChoice { AUTO, WIFI, MOBILE }

/**
 * Keeps Claude on the network the user chose. [onChange] receives the network name, empty when there is none:
 * requests are then refused rather than silently moved to another network.
 */
class ClaudeNetwork(context: Context, private val onChange: (String) -> Unit) {
    private val manager = context.getSystemService(ConnectivityManager::class.java)
    private val main = Handler(Looper.getMainLooper())
    private var callback: ConnectivityManager.NetworkCallback? = null
    private var current: NetworkChoice? = null

    /** null = no network access. */
    fun use(choice: NetworkChoice?) {
        if (choice == current) return
        current = choice
        callback?.let(manager::unregisterNetworkCallback)
        callback = null
        manager.bindProcessToNetwork(null)
        onChange("")
        if (choice == null) return
        val cb = object : ConnectivityManager.NetworkCallback() {
            private var active: Network? = null
            override fun onCapabilitiesChanged(network: Network, caps: NetworkCapabilities) {
                if (callback !== this || !caps.hasCapability(NetworkCapabilities.NET_CAPABILITY_VALIDATED)) return
                active = network
                manager.bindProcessToNetwork(network)
                onChange(when {
                    caps.hasTransport(NetworkCapabilities.TRANSPORT_WIFI) -> "Wi-Fi"
                    caps.hasTransport(NetworkCapabilities.TRANSPORT_CELLULAR) -> "mobile data"
                    else -> "another network"
                })
            }
            override fun onLost(network: Network) {
                if (callback !== this || active != network) return
                active = null
                manager.bindProcessToNetwork(null)
                onChange("")
            }
        }
        callback = cb
        if (choice == NetworkChoice.AUTO) {
            manager.registerDefaultNetworkCallback(cb, main)
        } else {
            val transport = if (choice == NetworkChoice.WIFI) NetworkCapabilities.TRANSPORT_WIFI else NetworkCapabilities.TRANSPORT_CELLULAR
            manager.requestNetwork(NetworkRequest.Builder().addCapability(NetworkCapabilities.NET_CAPABILITY_INTERNET).addTransportType(transport).build(), cb, main)
        }
    }
}
