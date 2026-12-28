package com.opentabletlink.usb

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.database.ContentObserver
import android.os.Handler
import android.os.Looper
import android.provider.Settings
import androidx.core.content.ContextCompat
import com.opentabletlink.data.UsbAdbStatus
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow

/**
 * Monitors USB cable state (`android.hardware.usb.action.USB_STATE`) and Android Developer / ADB
 * settings (`development_settings_enabled`, `adb_enabled`), mirroring VirtualTablet's native bridge.
 */
class UsbAdbMonitor(private val context: Context) {
    private val _status = MutableStateFlow(readCurrentStatus(usbConnected = false))
    val status: StateFlow<UsbAdbStatus> = _status.asStateFlow()

    private var lastUsbConnected = false
    private var receiver: BroadcastReceiver? = null
    private var observer: ContentObserver? = null

    fun start() {
        val filter = IntentFilter("android.hardware.usb.action.USB_STATE")
        val recv = object : BroadcastReceiver() {
            override fun onReceive(ctx: Context?, intent: Intent?) {
                val connected = intent?.getBooleanExtra("connected", false) ?: false
                lastUsbConnected = connected
                _status.value = readCurrentStatus(connected)
            }
        }
        receiver = recv
        val sticky = ContextCompat.registerReceiver(
            context,
            recv,
            filter,
            ContextCompat.RECEIVER_NOT_EXPORTED
        )
        if (sticky != null) {
            lastUsbConnected = sticky.getBooleanExtra("connected", false)
            _status.value = readCurrentStatus(lastUsbConnected)
        }

        val obs = object : ContentObserver(Handler(Looper.getMainLooper())) {
            override fun onChange(selfChange: Boolean) {
                _status.value = readCurrentStatus(lastUsbConnected)
            }
        }
        observer = obs
        val cr = context.contentResolver
        cr.registerContentObserver(
            Settings.Global.getUriFor(Settings.Global.DEVELOPMENT_SETTINGS_ENABLED),
            false,
            obs
        )
        cr.registerContentObserver(
            Settings.Global.getUriFor(Settings.Global.ADB_ENABLED),
            false,
            obs
        )
    }

    fun stop() {
        receiver?.let { runCatching { context.unregisterReceiver(it) } }
        receiver = null
        observer?.let { runCatching { context.contentResolver.unregisterContentObserver(it) } }
        observer = null
    }

    private fun readCurrentStatus(usbConnected: Boolean): UsbAdbStatus {
        val cr = context.contentResolver
        val devEnabled = runCatching {
            Settings.Global.getInt(cr, Settings.Global.DEVELOPMENT_SETTINGS_ENABLED, 0) != 0
        }.getOrDefault(false)
        val adbEnabled = runCatching {
            Settings.Global.getInt(cr, Settings.Global.ADB_ENABLED, 0) != 0
        }.getOrDefault(false)
        return UsbAdbStatus(
            usbCableConnected = usbConnected,
            developerOptionsEnabled = devEnabled,
            adbEnabled = adbEnabled
        )
    }

    companion object {
        fun openDeveloperSettings(context: Context) {
            val intents = listOf(
                Intent(Settings.ACTION_APPLICATION_DEVELOPMENT_SETTINGS),
                Intent(Settings.ACTION_DEVICE_INFO_SETTINGS),
                Intent(Settings.ACTION_SETTINGS)
            )
            for (intent in intents) {
                intent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
                if (intent.resolveActivity(context.packageManager) != null) {
                    context.startActivity(intent)
                    return
                }
            }
        }
    }
}
