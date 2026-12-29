package com.opentabletlink.input

import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.content.ServiceConnection
import android.os.Binder
import android.os.Build
import android.os.IBinder
import android.os.Parcel
import android.provider.Settings
import android.util.Log

/**
 * Pure-Kotlin Binder bridge to Xiaomi HyperOS / MIUI's built-in `PencilEngineManagerService`.
 *
 * Enables two Xiaomi Focus Pen Pro hardware features without any closed-source vendor SDK:
 * 1. TouchFilm barrel gestures (featureId = 2): causes HyperOS to dispatch `KeyEvent` codes
 *    194 (Pinch/Squeeze), 195 (Double-Tap), 196 (Slide Up), and 197 (Slide Down) to our Activity.
 * 2. Stylus Posture / Barrel Roll (featureId = 1): causes HyperOS to emit pen barrel rotation
 *    degrees via `MotionEvent.getAxisValue(17)` on source `0x01000010` (`16777232`).
 *
 * Completely no-op and safe on non-Xiaomi devices.
 */
class XiaomiPencilBridge(private val context: Context) {

    companion object {
        private const val TAG = "XiaomiPencilBridge"
        private const val SERVICE_PKG = "com.xiaomi.touchservice"
        private const val SERVICE_CLS = "com.xiaomi.touchservice.pencilengine.PencilEngineManagerService"
        private const val IFACE_ENGINE = "com.xiaomi.touchservice.pencilengine.IPencilEngine"
        private const val IFACE_CALLBACK = "com.xiaomi.touchservice.pencilengine.IPencilEngineCallback"

        private const val TX_REGISTER = IBinder.FIRST_CALL_TRANSACTION + 0       // 1
        private const val TX_UNREGISTER = IBinder.FIRST_CALL_TRANSACTION + 1     // 2
        private const val TX_SET_FEATURE = IBinder.FIRST_CALL_TRANSACTION + 2    // 3
        private const val TX_REGISTER_PKG = IBinder.FIRST_CALL_TRANSACTION + 3   // 4

        private const val FEATURE_STYLUS_POSTURE = 1
        private const val FEATURE_TOUCH_FILM = 2

        /** Xiaomi Focus Pen Pro TouchFilm KeyEvent keycodes. */
        const val KEYCODE_XIAOMI_PINCH = 194
        const val KEYCODE_XIAOMI_DOUBLE_TAP = 195
        const val KEYCODE_XIAOMI_SLIDE_UP = 196
        const val KEYCODE_XIAOMI_SLIDE_DOWN = 197

        /** Xiaomi Stylus Posture MotionEvent source & axis. */
        const val XIAOMI_POSTURE_SOURCE = 0x01000010 // 16777232
        const val XIAOMI_POSTURE_AXIS = 17

        fun isXiaomiDevice(): Boolean {
            val brand = "${Build.MANUFACTURER} ${Build.BRAND}".lowercase()
            return brand.contains("xiaomi") || brand.contains("redmi") || brand.contains("poco")
        }
    }

    @Volatile
    var isConnected: Boolean = false
        private set

    private var bound = false
    private var remote: IBinder? = null

    private val callbackBinder = object : Binder() {
        override fun onTransact(code: Int, data: Parcel, reply: Parcel?, flags: Int): Boolean {
            if (code == INTERFACE_TRANSACTION) {
                reply?.writeString(IFACE_CALLBACK)
                return true
            }
            if (code == IBinder.FIRST_CALL_TRANSACTION) {
                runCatching {
                    data.enforceInterface(IFACE_CALLBACK)
                    // Consume (int, int, int) callback args cleanly
                    data.readInt()
                    data.readInt()
                    data.readInt()
                    reply?.writeNoException()
                }
                return true
            }
            return super.onTransact(code, data, reply, flags)
        }
    }

    private val connection = object : ServiceConnection {
        override fun onServiceConnected(name: ComponentName?, service: IBinder?) {
            if (service == null) return
            remote = service
            isConnected = true
            registerAndEnableFeatures(service)
        }

        override fun onServiceDisconnected(name: ComponentName?) {
            remote = null
            isConnected = false
        }
    }

    fun start() {
        if (bound) return
        if (!isXiaomiDevice()) return
        runCatching {
            val intent = Intent().setComponent(ComponentName(SERVICE_PKG, SERVICE_CLS))
            bound = context.bindService(intent, connection, Context.BIND_AUTO_CREATE)
            Log.i(TAG, "bindService(PencilEngineManagerService) = $bound")
        }.onFailure { err ->
            Log.w(TAG, "Failed to bind Xiaomi PencilEngineManagerService: ${err.message}")
        }
    }

    fun stop() {
        val svc = remote
        if (svc != null) {
            setFeature(svc, FEATURE_STYLUS_POSTURE, false)
            setFeature(svc, FEATURE_TOUCH_FILM, false)
            unregister(svc)
        }
        remote = null
        isConnected = false
        if (bound) {
            bound = false
            runCatching { context.unbindService(connection) }
        }
    }

    private fun registerAndEnableFeatures(svc: IBinder) {
        val engineVer = runCatching {
            Settings.System.getString(context.contentResolver, "stylus_pencil_engine_version")
        }.getOrNull()

        val registered = if (!engineVer.isNullOrBlank()) {
            registerWithPackage(svc, context.packageName) || registerLegacy(svc)
        } else {
            registerWithPackage(svc, context.packageName) || registerLegacy(svc)
        }

        val postureOk = setFeature(svc, FEATURE_STYLUS_POSTURE, true)
        val filmOk = setFeature(svc, FEATURE_TOUCH_FILM, true)
        Log.i(
            TAG,
            "Xiaomi PencilEngine ready (ver=$engineVer, reg=$registered, posture=$postureOk, touchFilm=$filmOk)"
        )
    }

    private fun registerWithPackage(svc: IBinder, pkg: String): Boolean {
        val data = Parcel.obtain()
        val reply = Parcel.obtain()
        return try {
            data.writeInterfaceToken(IFACE_ENGINE)
            data.writeStrongBinder(callbackBinder)
            data.writeString(pkg)
            val ok = svc.transact(TX_REGISTER_PKG, data, reply, 0)
            if (ok) reply.readException()
            ok
        } catch (_: Throwable) {
            false
        } finally {
            data.recycle()
            reply.recycle()
        }
    }

    private fun registerLegacy(svc: IBinder): Boolean {
        val data = Parcel.obtain()
        val reply = Parcel.obtain()
        return try {
            data.writeInterfaceToken(IFACE_ENGINE)
            data.writeStrongBinder(callbackBinder)
            val ok = svc.transact(TX_REGISTER, data, reply, 0)
            if (ok) reply.readException()
            ok
        } catch (_: Throwable) {
            false
        } finally {
            data.recycle()
            reply.recycle()
        }
    }

    private fun unregister(svc: IBinder) {
        val data = Parcel.obtain()
        val reply = Parcel.obtain()
        try {
            data.writeInterfaceToken(IFACE_ENGINE)
            svc.transact(TX_UNREGISTER, data, reply, 0)
            reply.readException()
        } catch (_: Throwable) {
            // ignore on teardown
        } finally {
            data.recycle()
            reply.recycle()
        }
    }

    private fun setFeature(svc: IBinder, featureId: Int, enable: Boolean): Boolean {
        val data = Parcel.obtain()
        val reply = Parcel.obtain()
        return try {
            data.writeInterfaceToken(IFACE_ENGINE)
            data.writeInt(featureId)
            data.writeInt(if (enable) 1 else 0)
            val ok = svc.transact(TX_SET_FEATURE, data, reply, 0)
            if (ok) {
                reply.readException()
                reply.readInt()
            }
            ok
        } catch (_: Throwable) {
            false
        } finally {
            data.recycle()
            reply.recycle()
        }
    }
}
