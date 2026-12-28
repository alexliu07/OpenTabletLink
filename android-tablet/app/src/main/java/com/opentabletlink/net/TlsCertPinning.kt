package com.opentabletlink.net

import android.annotation.SuppressLint
import android.util.Base64
import io.grpc.CallCredentials
import io.grpc.Metadata
import io.grpc.Status
import java.security.MessageDigest
import java.security.SecureRandom
import java.security.cert.CertificateException
import java.security.cert.X509Certificate
import java.util.UUID
import java.util.concurrent.Executor
import javax.crypto.Mac
import javax.crypto.spec.SecretKeySpec
import javax.net.ssl.HostnameVerifier
import javax.net.ssl.SSLContext
import javax.net.ssl.SSLSocketFactory
import javax.net.ssl.X509TrustManager

object TlsCertPinning {
    private val B64_FLAGS = Base64.URL_SAFE or Base64.NO_WRAP or Base64.NO_PADDING

    fun createPinnedSslSocketFactory(expectedFingerprintB64Url: String): SSLSocketFactory {
        val trustManager = @SuppressLint("CustomX509TrustManager") object : X509TrustManager {
            override fun checkClientTrusted(chain: Array<X509Certificate>, authType: String) {}

            override fun checkServerTrusted(chain: Array<X509Certificate>, authType: String) {
                if (chain.isEmpty()) {
                    throw CertificateException("Server presented empty TLS certificate chain")
                }
                val leafDer = chain[0].encoded
                val digest = MessageDigest.getInstance("SHA-256").digest(leafDer)
                val actual = Base64.encodeToString(digest, B64_FLAGS)
                if (actual != expectedFingerprintB64Url) {
                    throw CertificateException(
                        "TLS certificate pin MISMATCH! expected=$expectedFingerprintB64Url actual=$actual"
                    )
                }
            }

            override fun getAcceptedIssuers(): Array<X509Certificate> = emptyArray()
        }

        val ctx = SSLContext.getInstance("TLS")
        ctx.init(null, arrayOf(trustManager), SecureRandom())
        return ctx.socketFactory
    }

    /** Hostname check is intentionally bypassed because certificate identity is pinned by SHA-256. */
    val pinnedHostnameVerifier: HostnameVerifier = HostnameVerifier { _, _ -> true }

    fun computeHmacProof(
        sharedSecretB64Url: String,
        authVersion: String,
        clientId: String,
        serverId: String,
        connectionId: String
    ): String {
        val keyBytes = Base64.decode(sharedSecretB64Url, B64_FLAGS)
        val mac = Mac.getInstance("HmacSHA256")
        mac.init(SecretKeySpec(keyBytes, "HmacSHA256"))
        val payload = "$authVersion|$clientId|$serverId|$connectionId"
        val digest = mac.doFinal(payload.toByteArray(Charsets.UTF_8))
        return Base64.encodeToString(digest, B64_FLAGS)
    }
}

class HmacCallCredentials(
    private val clientId: String,
    private val serverId: String,
    private val sharedSecret: String,
    private val connectionId: String = UUID.randomUUID().toString()
) : CallCredentials() {

    override fun applyRequestMetadata(
        requestInfo: RequestInfo,
        appExecutor: Executor,
        applier: MetadataApplier
    ) {
        appExecutor.execute {
            try {
                val headers = Metadata()
                val authVer = "1"
                val proof = TlsCertPinning.computeHmacProof(
                    sharedSecret,
                    authVer,
                    clientId,
                    serverId,
                    connectionId
                )
                headers.put(KEY_AUTH_VER, authVer)
                headers.put(KEY_CLIENT_ID, clientId)
                headers.put(KEY_SERVER_ID, serverId)
                headers.put(KEY_CONN_ID, connectionId)
                headers.put(KEY_PROOF, proof)
                applier.apply(headers)
            } catch (e: Exception) {
                applier.fail(Status.UNAUTHENTICATED.withDescription(e.message).withCause(e))
            }
        }
    }

    companion object {
        private val KEY_AUTH_VER = Metadata.Key.of("x-vt-auth-version", Metadata.ASCII_STRING_MARSHALLER)
        private val KEY_CLIENT_ID = Metadata.Key.of("x-vt-client-id", Metadata.ASCII_STRING_MARSHALLER)
        private val KEY_SERVER_ID = Metadata.Key.of("x-vt-server-id", Metadata.ASCII_STRING_MARSHALLER)
        private val KEY_CONN_ID = Metadata.Key.of("x-vt-connection-id", Metadata.ASCII_STRING_MARSHALLER)
        private val KEY_PROOF = Metadata.Key.of("x-vt-proof", Metadata.ASCII_STRING_MARSHALLER)
    }
}
