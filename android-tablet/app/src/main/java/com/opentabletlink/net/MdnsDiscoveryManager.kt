package com.opentabletlink.net

import android.content.Context
import android.net.nsd.NsdManager
import android.net.nsd.NsdServiceInfo
import android.net.wifi.WifiManager
import com.opentabletlink.data.DiscoveredServer
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import java.net.Inet4Address

class MdnsDiscoveryManager(context: Context) {
    private val nsdManager = context.getSystemService(Context.NSD_SERVICE) as NsdManager
    private val wifiManager = context.applicationContext.getSystemService(Context.WIFI_SERVICE) as WifiManager
    private var multicastLock: WifiManager.MulticastLock? = null
    private var discoveryListener: NsdManager.DiscoveryListener? = null

    private val _servers = MutableStateFlow<List<DiscoveredServer>>(emptyList())
    val servers: StateFlow<List<DiscoveredServer>> = _servers.asStateFlow()

    fun start() {
        stop()
        runCatching {
            multicastLock = wifiManager.createMulticastLock("otl_mdns_lock").apply {
                setReferenceCounted(true)
                acquire()
            }
        }

        val listener = object : NsdManager.DiscoveryListener {
            override fun onDiscoveryStarted(regType: String) {}
            override fun onDiscoveryStopped(serviceType: String) {}
            override fun onStartDiscoveryFailed(serviceType: String, errorCode: Int) {
                stop()
            }
            override fun onStopDiscoveryFailed(serviceType: String, errorCode: Int) {}

            override fun onServiceFound(serviceInfo: NsdServiceInfo) {
                if (!serviceInfo.serviceType.contains("_virtualtablet")) return
                @Suppress("DEPRECATION")
                nsdManager.resolveService(serviceInfo, object : NsdManager.ResolveListener {
                    override fun onResolveFailed(info: NsdServiceInfo, errorCode: Int) {}
                    override fun onServiceResolved(resolved: NsdServiceInfo) {
                        @Suppress("DEPRECATION")
                        val hostAddr = resolved.host
                        if (hostAddr !is Inet4Address || hostAddr.isLinkLocalAddress) return
                        val hostIp = hostAddr.hostAddress ?: return
                        val attrs = resolved.attributes
                        val serverId = attrs["server_id"]?.decodeToString() ?: resolved.serviceName
                        val fp = attrs["fp"]?.decodeToString()

                        val entry = DiscoveredServer(
                            serverId = serverId,
                            serviceName = resolved.serviceName,
                            host = hostIp,
                            port = resolved.port,
                            certFingerprint = fp
                        )
                        _servers.value = (_servers.value.filterNot { it.serverId == serverId } + entry)
                    }
                })
            }

            override fun onServiceLost(serviceInfo: NsdServiceInfo) {
                _servers.value = _servers.value.filterNot { it.serviceName == serviceInfo.serviceName }
            }
        }

        discoveryListener = listener
        runCatching {
            nsdManager.discoverServices(SERVICE_TYPE, NsdManager.PROTOCOL_DNS_SD, listener)
        }
    }

    fun stop() {
        discoveryListener?.let {
            runCatching { nsdManager.stopServiceDiscovery(it) }
        }
        discoveryListener = null
        multicastLock?.let {
            runCatching { if (it.isHeld) it.release() }
        }
        multicastLock = null
    }

    companion object {
        const val SERVICE_TYPE = "_virtualtablet._tcp."
    }
}
