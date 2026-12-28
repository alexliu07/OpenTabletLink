package com.opentabletlink.data

import android.net.Uri
import com.opentabletlink.i18n.AppLanguage
import org.json.JSONArray
import org.json.JSONObject

enum class InputMode(val label: String, val subtitle: String) {
    ACTIVE_STYLUS("Active Stylus", "Pressure, tilt & hover (S Pen / USI / M-Pencil)"),
    PASSIVE_STYLUS("Passive / Finger", "Capacitive stylus or finger with Draw/Hover Clutch"),
    OSU_GAMING_RAW("osu! Gaming (Raw)", "1:1 absolute mouse via SendInput — no smoothing"),
    TRACKPAD_MOUSE("Trackpad Mouse", "Relative cursor movement + multi-touch gestures")
}

enum class ReportRateHz(val hz: Int, val label: String) {
    HZ_30(30, "30 Hz (Battery)"),
    HZ_45(45, "45 Hz (Balanced)"),
    HZ_60(60, "60 Hz (Normal)"),
    HZ_90(90, "90 Hz (Smooth)"),
    HZ_120(120, "120 Hz (Ultra)"),
    HZ_240(240, "240 Hz (Max)")
}

enum class BarrelButtonMode(val label: String) {
    DEFAULT("Default (Right Click / Barrel)"),
    ERASER_WHILE_HELD("Hold for Eraser"),
    UNDO_SHORTCUT("Ctrl+Z (Undo)")
}

enum class PassiveClutchMode(val label: String) {
    HOLD_TO_HOVER("Hold to Hover, Release to Draw"),
    HOLD_TO_DRAW("Hold to Draw, Release to Hover")
}

enum class OrientationLockMode(val label: String) {
    LANDSCAPE("Landscape"),
    REVERSE_LANDSCAPE("Landscape Reverse"),
    PORTRAIT("Portrait"),
    AUTO("Auto Rotate")
}

enum class ConnectionTransport(val wireName: String) {
    WIFI("wifi"),
    USB("usb")
}

data class PairedServer(
    val serverId: String,
    val serverName: String,
    val hosts: List<String>,
    val port: Int,
    val certFingerprint: String,
    val sharedSecret: String,
    val lastConnectedMs: Long = System.currentTimeMillis()
) {
    fun toJson(): JSONObject = JSONObject().apply {
        put("serverId", serverId)
        put("serverName", serverName)
        put("hosts", JSONArray(hosts))
        put("port", port)
        put("certFingerprint", certFingerprint)
        put("sharedSecret", sharedSecret)
        put("lastConnectedMs", lastConnectedMs)
    }

    companion object {
        fun fromJson(obj: JSONObject): PairedServer {
            val hostsArr = obj.optJSONArray("hosts") ?: JSONArray()
            val hosts = (0 until hostsArr.length()).mapNotNull { hostsArr.optString(it).takeIf(String::isNotBlank) }
            return PairedServer(
                serverId = obj.getString("serverId"),
                serverName = obj.optString("serverName", "OpenTabletLink PC"),
                hosts = hosts,
                port = obj.optInt("port", 57111),
                certFingerprint = obj.getString("certFingerprint"),
                sharedSecret = obj.getString("sharedSecret"),
                lastConnectedMs = obj.optLong("lastConnectedMs", 0L)
            )
        }
    }
}

data class DiscoveredServer(
    val serverId: String,
    val serviceName: String,
    val host: String,
    val port: Int,
    val certFingerprint: String?
)

data class UsbAdbStatus(
    val usbCableConnected: Boolean = false,
    val developerOptionsEnabled: Boolean = false,
    val adbEnabled: Boolean = false
)

data class PairQrPayload(
    val version: String,
    val serverId: String,
    val serverName: String,
    val hosts: List<String>,
    val port: Int,
    val certFingerprint: String,
    val token: String
) {
    companion object {
        fun parse(raw: String): PairQrPayload? {
            return try {
                val uri = Uri.parse(raw.trim())
                if (uri.scheme != "opentabletlink" || uri.host != "pair") return null
                val sid = uri.getQueryParameter("sid")?.takeIf { it.isNotBlank() } ?: return null
                val fp = uri.getQueryParameter("fp")?.takeIf { it.isNotBlank() } ?: return null
                val tok = uri.getQueryParameter("tok")?.takeIf { it.isNotBlank() } ?: return null
                val hosts = uri.getQueryParameter("hosts")
                    ?.split(",")
                    ?.map { it.trim() }
                    ?.filter { it.isNotEmpty() }
                    .orEmpty()
                PairQrPayload(
                    version = uri.getQueryParameter("v") ?: "OTL-PAIR-v1",
                    serverId = sid,
                    serverName = uri.getQueryParameter("name") ?: "OpenTabletLink PC",
                    hosts = hosts,
                    port = uri.getQueryParameter("port")?.toIntOrNull() ?: 57111,
                    certFingerprint = fp,
                    token = tok
                )
            } catch (_: Exception) {
                null
            }
        }
    }
}

/**
 * USB HID Keyboard Usage IDs (Page 0x07) & modifier bitmask for 6KRO shortcuts.
 */
data class ShortcutButton(
    val id: String,
    val label: String,
    val modifiers: Int = 0, // bit0=LCtrl, bit1=LShift, bit2=LAlt, bit3=LWin
    val hidKeyCodes: List<Int> = emptyList(),
    val holdMode: Boolean = false
)

object HidModifiers {
    const val CTRL = 1 shl 0
    const val SHIFT = 1 shl 1
    const val ALT = 1 shl 2
    const val GUI = 1 shl 3
}

object HidKeys {
    const val A = 0x04
    const val B = 0x05
    const val C = 0x06
    const val E = 0x08
    const val P = 0x13
    const val R = 0x15
    const val S = 0x16
    const val V = 0x19
    const val X = 0x1B
    const val Y = 0x1C
    const val Z = 0x1D
    const val SPACE = 0x2C
    const val BRACKET_LEFT = 0x2F
    const val BRACKET_RIGHT = 0x30
    const val ESC = 0x29
    const val TAB = 0x2B
    const val BACKSPACE = 0x2A
    const val DEL = 0x4C
}

val DefaultArtShortcuts: List<ShortcutButton> = listOf(
    ShortcutButton("undo", "Undo", HidModifiers.CTRL, listOf(HidKeys.Z)),
    ShortcutButton("redo", "Redo", HidModifiers.CTRL or HidModifiers.SHIFT, listOf(HidKeys.Z)),
    ShortcutButton("pen", "Pen", 0, listOf(HidKeys.P)),
    ShortcutButton("eraser", "Eraser", 0, listOf(HidKeys.E)),
    ShortcutButton("brush", "Brush", 0, listOf(HidKeys.B)),
    ShortcutButton("alt", "Eyedrop", HidModifiers.ALT, emptyList(), holdMode = true),
    ShortcutButton("size_up", "Size +", 0, listOf(HidKeys.BRACKET_RIGHT)),
    ShortcutButton("size_down", "Size -", 0, listOf(HidKeys.BRACKET_LEFT)),
    ShortcutButton("esc", "Esc", 0, listOf(HidKeys.ESC)),
    ShortcutButton("shift", "Shift", HidModifiers.SHIFT, emptyList(), holdMode = true),
    ShortcutButton("copy", "Copy", HidModifiers.CTRL, listOf(HidKeys.C)),
    ShortcutButton("paste", "Paste", HidModifiers.CTRL, listOf(HidKeys.V)),
    ShortcutButton("save", "Save", HidModifiers.CTRL, listOf(HidKeys.S)),
    ShortcutButton("retry", "Retry", 0, listOf(HidKeys.R)),
    ShortcutButton("osu_z", "osu! Z", 0, listOf(HidKeys.Z), holdMode = true),
    ShortcutButton("osu_x", "osu! X", 0, listOf(HidKeys.X), holdMode = true)
)

data class TabletSettings(
    val language: AppLanguage = AppLanguage.SYSTEM,
    val inputMode: InputMode = InputMode.ACTIVE_STYLUS,
    val reportRate: ReportRateHz = ReportRateHz.HZ_120,
    val pressureEnabled: Boolean = true,
    val pressureSensitivity: Float = 1.0f, // 0.5..3.0
    val simulatedHoverEnabled: Boolean = false,
    val simulatedHoverThreshold: Float = 0.18f, // 0.05..0.5
    val barrelButtonMode: BarrelButtonMode = BarrelButtonMode.ERASER_WHILE_HELD,
    val passiveClutchMode: PassiveClutchMode = PassiveClutchMode.HOLD_TO_HOVER,
    val passiveClutchVisible: Boolean = true,
    // osu! Expert Mode physical millimeter area mapping
    val fixedAreaEnabled: Boolean = false,
    val fixedAreaWidthMm: Float = 80f,
    val fixedAreaHeightMm: Float = 45f,
    val lockMonitorAspectRatio: Boolean = true,
    val tabletAreaScale: Float = 1.0f, // 0.3..1.0 when fixedAreaEnabled == false
    val tabletAreaOffsetX: Float = 0.5f, // 0.0..1.0 center alignment
    val tabletAreaOffsetY: Float = 0.5f,
    // Visual & ergonomics
    val canvasOverlayEnabled: Boolean = true,
    val canvasOverlayFadeoutMs: Long = 1200L,
    val leftHandMode: Boolean = false,
    val orientationLock: OrientationLockMode = OrientationLockMode.LANDSCAPE,
    val keepScreenOn: Boolean = true,
    val showStatsOverlay: Boolean = true,
    val showShortcutDeck: Boolean = true,
    // Trackpad gesture direction
    val trackpadInvertHorizontalScroll: Boolean = false,
    val trackpadInvertVerticalScroll: Boolean = false
)
