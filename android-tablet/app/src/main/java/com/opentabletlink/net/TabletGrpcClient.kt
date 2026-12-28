package com.opentabletlink.net

import android.os.Build
import com.opentabletlink.data.ConnectionTransport
import com.opentabletlink.data.PairQrPayload
import com.opentabletlink.data.PairedServer
import com.opentabletlink.proto.AbsoluteMouseEvent
import com.opentabletlink.proto.HandshakeRequest
import com.opentabletlink.proto.HandshakeResponse
import com.opentabletlink.proto.KeyboardEvent
import com.opentabletlink.proto.LinkQuality
import com.opentabletlink.proto.MouseEvent
import com.opentabletlink.proto.ObserveLinkQualityRequest
import com.opentabletlink.proto.ObserveServerInfoRequest
import com.opentabletlink.proto.PairRequest
import com.opentabletlink.proto.PenEvent
import com.opentabletlink.proto.ServerInfo
import com.opentabletlink.proto.StreamAck
import com.opentabletlink.proto.TabletLinkServiceGrpc
import com.opentabletlink.proto.TouchEvent
import io.grpc.ManagedChannel
import io.grpc.okhttp.OkHttpChannelBuilder
import io.grpc.stub.StreamObserver
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.withContext
import java.util.concurrent.TimeUnit

sealed class ConnectionState {
    data object Disconnected : ConnectionState()
    data class Connecting(val label: String) : ConnectionState()
    data class Reconnecting(val label: String, val attempt: Int) : ConnectionState()
    data class Connected(
        val serverName: String,
        val host: String,
        val transport: ConnectionTransport,
        val gamingModeSupported: Boolean,
        val subpixelPenSupported: Boolean
    ) : ConnectionState()
    data class Error(val message: String) : ConnectionState()
}

class TabletGrpcClient(
    private val clientId: String
) {
    private val clientName: String = "${Build.MANUFACTURER} ${Build.MODEL}".trim()

    private val _connectionState = MutableStateFlow<ConnectionState>(ConnectionState.Disconnected)
    val connectionState: StateFlow<ConnectionState> = _connectionState.asStateFlow()

    private val _serverInfo = MutableStateFlow<ServerInfo?>(null)
    val serverInfo: StateFlow<ServerInfo?> = _serverInfo.asStateFlow()

    private val _linkQuality = MutableStateFlow<LinkQuality?>(null)
    val linkQuality: StateFlow<LinkQuality?> = _linkQuality.asStateFlow()

    @Volatile private var channel: ManagedChannel? = null
    @Volatile private var activeCreds: HmacCallCredentials? = null
    @Volatile private var activeTransport: ConnectionTransport = ConnectionTransport.WIFI
    @Volatile private var penStream: StreamObserver<PenEvent>? = null
    @Volatile private var absMouseStream: StreamObserver<AbsoluteMouseEvent>? = null
    @Volatile private var mouseStream: StreamObserver<MouseEvent>? = null
    @Volatile private var touchStream: StreamObserver<TouchEvent>? = null
    @Volatile private var keyboardStream: StreamObserver<KeyboardEvent>? = null

    suspend fun pairWithQr(qr: PairQrPayload): Result<PairedServer> = withContext(Dispatchers.IO) {
        val candidates = qr.hosts.ifEmpty { listOf("127.0.0.1") }
        var lastError: Exception? = null

        for (host in candidates) {
            var ch: ManagedChannel? = null
            try {
                ch = buildPinnedTlsChannel(host, qr.port, qr.certFingerprint)
                val stub = TabletLinkServiceGrpc.newBlockingStub(ch)
                    .withDeadlineAfter(5, TimeUnit.SECONDS)
                val resp = stub.pair(
                    PairRequest.newBuilder()
                        .setClientId(clientId)
                        .setClientName(clientName)
                        .setPairingToken(qr.token)
                        .setProtocolVersion(1)
                        .build()
                )
                if (!resp.accepted) {
                    return@withContext Result.failure(
                        IllegalStateException("${resp.errorCode}: ${resp.errorMessage}")
                    )
                }
                return@withContext Result.success(
                    PairedServer(
                        serverId = resp.serverId,
                        serverName = resp.serverName.ifBlank { qr.serverName },
                        hosts = listOf(host) + candidates.filterNot { it == host },
                        port = qr.port,
                        certFingerprint = qr.certFingerprint,
                        sharedSecret = resp.sharedSecret
                    )
                )
            } catch (e: Exception) {
                lastError = e
            } finally {
                ch?.shutdownNow()
            }
        }
        Result.failure(lastError ?: IllegalStateException("Could not reach PC on port ${qr.port}"))
    }

    suspend fun connectWifi(
        server: PairedServer,
        overrideHost: String? = null,
        isReconnect: Boolean = false,
        attempt: Int = 1
    ): Result<HandshakeResponse> =
        withContext(Dispatchers.IO) {
            closeTransportOnly()
            val candidates = buildList {
                if (!overrideHost.isNullOrBlank()) add(overrideHost)
                addAll(server.hosts)
            }.distinct()

            _connectionState.value = if (isReconnect) {
                ConnectionState.Reconnecting(server.serverName, attempt)
            } else {
                ConnectionState.Connecting("Connecting to ${server.serverName}...")
            }
            var lastError: Exception? = null

            for (host in candidates) {
                try {
                    val ch = buildPinnedTlsChannel(host, server.port, server.certFingerprint)
                    val creds = HmacCallCredentials(clientId, server.serverId, server.sharedSecret)
                    val resp = finishHandshakeAndOpenStreams(
                        ch = ch,
                        creds = creds,
                        host = host,
                        transport = ConnectionTransport.WIFI
                    )
                    return@withContext Result.success(resp)
                } catch (e: Exception) {
                    lastError = e
                }
            }
            val msg = lastError?.message ?: "Unreachable. Check Wi-Fi and port ${server.port} firewall."
            _connectionState.value = if (isReconnect) {
                ConnectionState.Reconnecting(server.serverName, attempt)
            } else {
                ConnectionState.Error(msg)
            }
            Result.failure(lastError ?: IllegalStateException(msg))
        }

    /**
     * Connect over USB via `adb reverse tcp:57112 tcp:57112` on loopback 127.0.0.1:57112.
     */
    suspend fun connectUsb(
        usbPort: Int = 57112,
        isReconnect: Boolean = false,
        attempt: Int = 1
    ): Result<HandshakeResponse> =
        withContext(Dispatchers.IO) {
            closeTransportOnly()
            _connectionState.value = if (isReconnect) {
                ConnectionState.Reconnecting("USB", attempt)
            } else {
                ConnectionState.Connecting("Connecting over USB...")
            }
            try {
                val ch = OkHttpChannelBuilder.forAddress("127.0.0.1", usbPort)
                    .usePlaintext()
                    .keepAliveTime(15, TimeUnit.SECONDS)
                    .build()
                val resp = finishHandshakeAndOpenStreams(
                    ch = ch,
                    creds = null,
                    host = "127.0.0.1",
                    transport = ConnectionTransport.USB
                )
                Result.success(resp)
            } catch (e: Exception) {
                val msg = "USB tunnel unavailable on 127.0.0.1:$usbPort. Click 'Connect USB' in PC Server."
                _connectionState.value = if (isReconnect) {
                    ConnectionState.Reconnecting("USB", attempt)
                } else {
                    ConnectionState.Error(msg)
                }
                Result.failure(IllegalStateException(msg, e))
            }
        }

    /**
     * Fast 1.5s liveness probe used on `Activity.onResume()` to catch half-open TCP sockets
     * silently dropped by Android while the app was in the background.
     */
    suspend fun verifyAlive(): Boolean = withContext(Dispatchers.IO) {
        val ch = channel ?: return@withContext false
        if (ch.isShutdown || ch.isTerminated) return@withContext false
        try {
            val stub = TabletLinkServiceGrpc.newBlockingStub(ch)
                .let { s -> activeCreds?.let { s.withCallCredentials(it) } ?: s }
                .withDeadlineAfter(1500, TimeUnit.MILLISECONDS)
            val resp = stub.handshake(
                HandshakeRequest.newBuilder()
                    .setClientId(clientId)
                    .setClientName(clientName)
                    .setClientVersion("1.0.0")
                    .setProtocolVersion(1)
                    .setTransportMode(activeTransport.wireName)
                    .build()
            )
            resp.ok
        } catch (_: Exception) {
            false
        }
    }

    private fun finishHandshakeAndOpenStreams(
        ch: ManagedChannel,
        creds: HmacCallCredentials?,
        host: String,
        transport: ConnectionTransport
    ): HandshakeResponse {
        val blocking = TabletLinkServiceGrpc.newBlockingStub(ch)
            .let { if (creds != null) it.withCallCredentials(creds) else it }
            .withDeadlineAfter(4, TimeUnit.SECONDS)

        val resp = blocking.handshake(
            HandshakeRequest.newBuilder()
                .setClientId(clientId)
                .setClientName(clientName)
                .setClientVersion("1.0.0")
                .setProtocolVersion(1)
                .setTransportMode(transport.wireName)
                .build()
        )
        if (!resp.ok) {
            ch.shutdownNow()
            throw IllegalStateException("Handshake rejected: ${resp.errorMessage}")
        }

        val asyncStub = TabletLinkServiceGrpc.newStub(ch)
            .let { if (creds != null) it.withCallCredentials(creds) else it }

        channel = ch
        activeCreds = creds
        activeTransport = transport
        penStream = asyncStub.streamPenEvents(ackObserver("pen", ch))
        absMouseStream = asyncStub.streamAbsoluteMouseEvents(ackObserver("osu_abs", ch))
        mouseStream = asyncStub.streamMouseEvents(ackObserver("mouse", ch))
        touchStream = asyncStub.streamTouchEvents(ackObserver("touch", ch))
        keyboardStream = asyncStub.streamKeyboardEvents(ackObserver("keyboard", ch))

        asyncStub.observeServerInfo(
            ObserveServerInfoRequest.newBuilder().setClientId(clientId).build(),
            object : StreamObserver<ServerInfo> {
                override fun onNext(value: ServerInfo) {
                    _serverInfo.value = value
                }
                override fun onError(t: Throwable) {}
                override fun onCompleted() {}
            }
        )

        asyncStub.observeLinkQuality(
            ObserveLinkQualityRequest.newBuilder().setClientId(clientId).build(),
            object : StreamObserver<LinkQuality> {
                override fun onNext(value: LinkQuality) {
                    _linkQuality.value = value
                }
                override fun onError(t: Throwable) {
                    if (channel === ch && _connectionState.value is ConnectionState.Connected) {
                        _connectionState.value = ConnectionState.Error("Link lost: ${t.message}")
                    }
                }
                override fun onCompleted() {
                    if (channel === ch && _connectionState.value is ConnectionState.Connected) {
                        _connectionState.value = ConnectionState.Error("Server closed connection")
                    }
                }
            }
        )

        _connectionState.value = ConnectionState.Connected(
            serverName = resp.serverName,
            host = host,
            transport = transport,
            gamingModeSupported = resp.gamingModeSupported,
            subpixelPenSupported = resp.subpixelPenSupported
        )
        return resp
    }

    fun sendPen(event: PenEvent) {
        try {
            penStream?.onNext(event)
        } catch (_: Exception) {
        }
    }

    fun sendAbsoluteMouse(event: AbsoluteMouseEvent) {
        try {
            absMouseStream?.onNext(event)
        } catch (_: Exception) {
        }
    }

    fun sendMouse(event: MouseEvent) {
        try {
            mouseStream?.onNext(event)
        } catch (_: Exception) {
        }
    }

    fun sendTouch(event: TouchEvent) {
        try {
            touchStream?.onNext(event)
        } catch (_: Exception) {
        }
    }

    fun sendKeyboard(event: KeyboardEvent) {
        try {
            keyboardStream?.onNext(event)
        } catch (_: Exception) {
        }
    }

    private fun closeTransportOnly() {
        runCatching { penStream?.onCompleted() }
        runCatching { absMouseStream?.onCompleted() }
        runCatching { mouseStream?.onCompleted() }
        runCatching { touchStream?.onCompleted() }
        runCatching { keyboardStream?.onCompleted() }
        penStream = null
        absMouseStream = null
        mouseStream = null
        touchStream = null
        keyboardStream = null
        activeCreds = null
        runCatching { channel?.shutdownNow() }
        channel = null
    }

    fun disconnect() {
        closeTransportOnly()
        _serverInfo.value = null
        _linkQuality.value = null
        _connectionState.value = ConnectionState.Disconnected
    }

    private fun buildPinnedTlsChannel(host: String, port: Int, fingerprint: String): ManagedChannel {
        val sslFactory = TlsCertPinning.createPinnedSslSocketFactory(fingerprint)
        return OkHttpChannelBuilder.forAddress(host, port)
            .sslSocketFactory(sslFactory)
            .hostnameVerifier(TlsCertPinning.pinnedHostnameVerifier)
            .keepAliveTime(15, TimeUnit.SECONDS)
            .build()
    }

    private fun ackObserver(name: String, ownerChannel: ManagedChannel) = object : StreamObserver<StreamAck> {
        override fun onNext(value: StreamAck) {}
        override fun onError(t: Throwable) {
            if (channel === ownerChannel && _connectionState.value is ConnectionState.Connected) {
                _connectionState.value = ConnectionState.Error("Stream '$name' closed: ${t.message}")
            }
        }
        override fun onCompleted() {}
    }
}
