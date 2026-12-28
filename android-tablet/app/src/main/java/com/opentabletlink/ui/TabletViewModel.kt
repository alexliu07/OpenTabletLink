package com.opentabletlink.ui

import android.app.Application
import androidx.lifecycle.AndroidViewModel
import androidx.lifecycle.viewModelScope
import com.opentabletlink.data.PairQrPayload
import com.opentabletlink.data.PairedServer
import com.opentabletlink.data.SecretStore
import com.opentabletlink.data.TabletSettings
import com.opentabletlink.input.TabletInputEngine
import com.opentabletlink.net.ConnectionState
import com.opentabletlink.net.MdnsDiscoveryManager
import com.opentabletlink.net.TabletGrpcClient
import com.opentabletlink.usb.UsbAdbMonitor
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.launch

enum class AppScreen {
    CONNECT,
    TABLET,
    SETTINGS
}

class TabletViewModel(application: Application) : AndroidViewModel(application) {
    private val store = SecretStore(application)
    private val clientId = store.getOrCreateClientId()

    val grpcClient = TabletGrpcClient(clientId)
    val mdns = MdnsDiscoveryManager(application)
    val usbMonitor = UsbAdbMonitor(application)
    val inputEngine = TabletInputEngine(grpcClient, application.resources.displayMetrics)

    private val _screen = MutableStateFlow(AppScreen.CONNECT)
    val screen: StateFlow<AppScreen> = _screen.asStateFlow()

    private var screenBeforeSettings: AppScreen = AppScreen.CONNECT

    private val _settings = MutableStateFlow(store.loadSettings())
    val settings: StateFlow<TabletSettings> = _settings.asStateFlow()

    private val _pairedServers = MutableStateFlow(store.loadPairedServers())
    val pairedServers: StateFlow<List<PairedServer>> = _pairedServers.asStateFlow()

    private val _focusMode = MutableStateFlow(false)
    val focusMode: StateFlow<Boolean> = _focusMode.asStateFlow()

    private val _statusMessage = MutableStateFlow<String?>(null)
    val statusMessage: StateFlow<String?> = _statusMessage.asStateFlow()

    init {
        inputEngine.settings = _settings.value
        mdns.start()
        usbMonitor.start()

        viewModelScope.launch {
            grpcClient.serverInfo.collect { info ->
                if (info != null && info.monitorsCount > 0) {
                    val idx = info.selectedMonitorIndex
                    val target = if (idx in 0 until info.monitorsCount) {
                        info.getMonitors(idx)
                    } else {
                        info.monitorsList.firstOrNull { it.isPrimary } ?: info.getMonitors(0)
                    }
                    if (target.width > 0 && target.height > 0) {
                        inputEngine.targetMonitorAspect = target.width.toFloat() / target.height.toFloat()
                    }
                }
            }
        }
    }

    fun navigateTo(dest: AppScreen) {
        if (dest == AppScreen.SETTINGS && _screen.value != AppScreen.SETTINGS) {
            screenBeforeSettings = _screen.value
        }
        _screen.value = dest
        inputEngine.activeSurfaceActive = (dest == AppScreen.TABLET)
        if (dest != AppScreen.TABLET) {
            _focusMode.value = false
        }
    }

    fun navigateBackFromSettings() {
        val target = if (screenBeforeSettings == AppScreen.TABLET && isConnected()) {
            AppScreen.TABLET
        } else {
            AppScreen.CONNECT
        }
        navigateTo(target)
    }

    fun setFocusMode(enabled: Boolean) {
        _focusMode.value = enabled
    }

    fun updateSettings(transform: (TabletSettings) -> TabletSettings) {
        val prevMode = _settings.value.inputMode
        val updated = transform(_settings.value)
        _settings.value = updated
        inputEngine.settings = updated
        if (updated.inputMode != prevMode) {
            inputEngine.releaseAllInputs()
        }
        store.saveSettings(updated)
    }

    fun clearStatusMessage() {
        _statusMessage.value = null
    }

    fun pairAndConnect(qr: PairQrPayload) {
        viewModelScope.launch {
            _statusMessage.value = "Pairing with ${qr.serverName}..."
            val result = grpcClient.pairWithQr(qr)
            result.onSuccess { paired ->
                _pairedServers.value = store.upsertPairedServer(paired)
                _statusMessage.value = "Paired! Connecting..."
                connectWifi(paired)
            }.onFailure { err ->
                _statusMessage.value = "Pairing failed: ${err.message}"
            }
        }
    }

    fun connectWifi(server: PairedServer, discoveredHost: String? = null) {
        viewModelScope.launch {
            val res = grpcClient.connectWifi(server, discoveredHost)
            res.onSuccess {
                val updated = server.copy(
                    hosts = buildList {
                        if (!discoveredHost.isNullOrBlank()) add(discoveredHost)
                        addAll(server.hosts)
                    }.distinct(),
                    lastConnectedMs = System.currentTimeMillis()
                )
                _pairedServers.value = store.upsertPairedServer(updated)
                _statusMessage.value = null
                navigateTo(AppScreen.TABLET)
            }.onFailure { err ->
                _statusMessage.value = err.message ?: "Wi-Fi connection failed"
            }
        }
    }

    fun connectUsb() {
        viewModelScope.launch {
            val res = grpcClient.connectUsb(57112)
            res.onSuccess {
                _statusMessage.value = null
                navigateTo(AppScreen.TABLET)
            }.onFailure { err ->
                _statusMessage.value = err.message ?: "USB ADB connection failed"
            }
        }
    }

    fun disconnect() {
        grpcClient.disconnect()
        navigateTo(AppScreen.CONNECT)
    }

    fun removePairedServer(serverId: String) {
        _pairedServers.value = store.removePairedServer(serverId)
    }

    fun isConnected(): Boolean = grpcClient.connectionState.value is ConnectionState.Connected

    override fun onCleared() {
        super.onCleared()
        mdns.stop()
        usbMonitor.stop()
        grpcClient.disconnect()
    }
}
