package com.opentabletlink.ui

import android.app.Application
import androidx.lifecycle.AndroidViewModel
import androidx.lifecycle.viewModelScope
import com.opentabletlink.data.InputMode
import com.opentabletlink.data.PairQrPayload
import com.opentabletlink.data.PairedServer
import com.opentabletlink.data.SecretStore
import com.opentabletlink.data.TabletSettings
import com.opentabletlink.input.TabletInputEngine
import com.opentabletlink.net.ConnectionState
import com.opentabletlink.net.MdnsDiscoveryManager
import com.opentabletlink.net.TabletGrpcClient
import com.opentabletlink.usb.UsbAdbMonitor
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch

enum class AppScreen {
    CONNECT,
    TABLET,
    SETTINGS
}

private sealed class LastConnectionTarget {
    data class Wifi(val server: PairedServer, val lastHost: String?) : LastConnectionTarget()
    data class Usb(val port: Int = 57112) : LastConnectionTarget()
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

    @Volatile private var lastTarget: LastConnectionTarget? = null
    @Volatile private var appInForeground: Boolean = true
    private var reconnectJob: Job? = null
    private var lastOsuRunning: Boolean = false
    private var modeBeforeAutoOsu: InputMode? = null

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
                if (info != null) {
                    val fgProc = if (info.hasForegroundApp()) info.foregroundApp.processName else ""
                    val osuNow = info.osuRunning || isOsuProcessName(fgProc)
                    if (osuNow != lastOsuRunning) {
                        lastOsuRunning = osuNow
                        handleOsuRunningChanged(osuNow)
                    }
                }
            }
        }

        // Automatically reconnect whenever an active session drops while the app is in foreground
        viewModelScope.launch {
            grpcClient.connectionState.collect { state ->
                if (state is ConnectionState.Error && lastTarget != null && appInForeground) {
                    startAutoReconnect(immediate = false)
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
        val target = if (screenBeforeSettings == AppScreen.TABLET && (isConnected() || lastTarget != null)) {
            AppScreen.TABLET
        } else {
            AppScreen.CONNECT
        }
        navigateTo(target)
    }

    fun onAppPaused() {
        appInForeground = false
        reconnectJob?.cancel()
        reconnectJob = null
    }

    fun onAppResumed() {
        appInForeground = true
        val target = lastTarget ?: return
        viewModelScope.launch {
            val state = grpcClient.connectionState.value
            if (state is ConnectionState.Connected) {
                // Probe existing socket immediately; Android often kills background TCP sockets silently
                val alive = grpcClient.verifyAlive()
                if (!alive && appInForeground && lastTarget == target) {
                    startAutoReconnect(immediate = true)
                }
            } else if (state !is ConnectionState.Connecting) {
                startAutoReconnect(immediate = true)
            }
        }
    }

    fun retryReconnectNow() {
        if (lastTarget != null) {
            startAutoReconnect(immediate = true)
        }
    }

    private fun startAutoReconnect(immediate: Boolean) {
        if (reconnectJob?.isActive == true && !immediate) return
        reconnectJob?.cancel()
        val target = lastTarget ?: return

        reconnectJob = viewModelScope.launch {
            val delaysMs = longArrayOf(1000L, 2000L, 3000L, 5000L)
            var attempt = 0
            if (!immediate) {
                delay(800L)
            }
            while (isActive && appInForeground && lastTarget != null) {
                attempt++
                val res = when (val cur = lastTarget) {
                    is LastConnectionTarget.Wifi -> {
                        val freshHost = mdns.servers.value
                            .firstOrNull { it.serverId == cur.server.serverId }
                            ?.host ?: cur.lastHost
                        grpcClient.connectWifi(
                            server = cur.server,
                            overrideHost = freshHost,
                            isReconnect = true,
                            attempt = attempt
                        )
                    }
                    is LastConnectionTarget.Usb -> {
                        grpcClient.connectUsb(
                            usbPort = cur.port,
                            isReconnect = true,
                            attempt = attempt
                        )
                    }
                    null -> break
                }

                if (res.isSuccess) {
                    _statusMessage.value = null
                    break
                }

                val waitMs = delaysMs[(attempt - 1).coerceAtMost(delaysMs.lastIndex)]
                delay(waitMs)
            }
        }
    }

    fun setFocusMode(enabled: Boolean) {
        _focusMode.value = enabled
    }

    private fun isOsuProcessName(name: String): Boolean {
        val clean = name.trim()
        return clean.equals("osu!.exe", ignoreCase = true) || clean.equals("osu.exe", ignoreCase = true)
    }

    private fun applyAutoInputMode(mode: InputMode) {
        val cur = _settings.value
        if (cur.inputMode == mode) return
        val updated = cur.copy(inputMode = mode)
        _settings.value = updated
        inputEngine.settings = updated
        inputEngine.releaseAllInputs()
    }

    private fun handleOsuRunningChanged(osuRunning: Boolean) {
        if (!_settings.value.autoSwitchOsuMode) return
        if (osuRunning) {
            val curMode = _settings.value.inputMode
            if (curMode != InputMode.OSU_GAMING_RAW) {
                modeBeforeAutoOsu = curMode
                applyAutoInputMode(InputMode.OSU_GAMING_RAW)
            }
        } else {
            val restore = modeBeforeAutoOsu
            modeBeforeAutoOsu = null
            if (restore != null && _settings.value.inputMode == InputMode.OSU_GAMING_RAW) {
                applyAutoInputMode(restore)
            }
        }
    }

    fun updateSettings(transform: (TabletSettings) -> TabletSettings) {
        val prev = _settings.value
        var updated = transform(prev)
        if (updated.inputMode != prev.inputMode) {
            // Explicit user mode switch cancels any pending auto-restore
            modeBeforeAutoOsu = null
        } else if (updated.autoSwitchOsuMode != prev.autoSwitchOsuMode) {
            if (updated.autoSwitchOsuMode && lastOsuRunning && updated.inputMode != InputMode.OSU_GAMING_RAW) {
                modeBeforeAutoOsu = updated.inputMode
                updated = updated.copy(inputMode = InputMode.OSU_GAMING_RAW)
            } else if (!updated.autoSwitchOsuMode && modeBeforeAutoOsu != null) {
                val restore = modeBeforeAutoOsu
                modeBeforeAutoOsu = null
                if (restore != null && updated.inputMode == InputMode.OSU_GAMING_RAW) {
                    updated = updated.copy(inputMode = restore)
                }
            }
        }
        _settings.value = updated
        inputEngine.settings = updated
        if (updated.inputMode != prev.inputMode) {
            inputEngine.releaseAllInputs()
        }
        // Keep the user's normal preferred inputMode persisted on disk while auto-switched to osu!
        val toPersist = modeBeforeAutoOsu?.let { updated.copy(inputMode = it) } ?: updated
        store.saveSettings(toPersist)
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
        reconnectJob?.cancel()
        reconnectJob = null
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
                lastTarget = LastConnectionTarget.Wifi(updated, discoveredHost)
                _pairedServers.value = store.upsertPairedServer(updated)
                _statusMessage.value = null
                navigateTo(AppScreen.TABLET)
            }.onFailure { err ->
                _statusMessage.value = err.message ?: "Wi-Fi connection failed"
            }
        }
    }

    fun connectUsb() {
        reconnectJob?.cancel()
        reconnectJob = null
        viewModelScope.launch {
            val res = grpcClient.connectUsb(57112)
            res.onSuccess {
                lastTarget = LastConnectionTarget.Usb(57112)
                _statusMessage.value = null
                navigateTo(AppScreen.TABLET)
            }.onFailure { err ->
                _statusMessage.value = err.message ?: "USB ADB connection failed"
            }
        }
    }

    fun disconnect() {
        lastTarget = null
        reconnectJob?.cancel()
        reconnectJob = null
        lastOsuRunning = false
        val restore = modeBeforeAutoOsu
        modeBeforeAutoOsu = null
        if (restore != null && _settings.value.inputMode == InputMode.OSU_GAMING_RAW) {
            applyAutoInputMode(restore)
        }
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
