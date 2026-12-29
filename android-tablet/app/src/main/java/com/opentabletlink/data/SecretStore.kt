package com.opentabletlink.data

import android.content.Context
import android.content.SharedPreferences
import androidx.security.crypto.EncryptedSharedPreferences
import androidx.security.crypto.MasterKey
import com.opentabletlink.i18n.AppLanguage
import org.json.JSONArray
import java.util.UUID

class SecretStore(context: Context) {
    private val prefs: SharedPreferences = try {
        val masterKey = MasterKey.Builder(context)
            .setKeyScheme(MasterKey.KeyScheme.AES256_GCM)
            .build()
        EncryptedSharedPreferences.create(
            context,
            "otl_secure_store",
            masterKey,
            EncryptedSharedPreferences.PrefKeyEncryptionScheme.AES256_SIV,
            EncryptedSharedPreferences.PrefValueEncryptionScheme.AES256_GCM
        )
    } catch (_: Exception) {
        context.getSharedPreferences("otl_secure_store_fallback", Context.MODE_PRIVATE)
    }

    fun getOrCreateClientId(): String {
        val existing = prefs.getString("client_id", null)
        if (!existing.isNullOrBlank()) return existing
        val created = UUID.randomUUID().toString()
        prefs.edit().putString("client_id", created).apply()
        return created
    }

    fun loadPairedServers(): List<PairedServer> {
        val raw = prefs.getString("paired_servers", null) ?: return emptyList()
        return try {
            val arr = JSONArray(raw)
            (0 until arr.length()).mapNotNull { idx ->
                runCatching { PairedServer.fromJson(arr.getJSONObject(idx)) }.getOrNull()
            }.sortedByDescending { it.lastConnectedMs }
        } catch (_: Exception) {
            emptyList()
        }
    }

    fun upsertPairedServer(server: PairedServer): List<PairedServer> {
        val current = loadPairedServers().filterNot { it.serverId == server.serverId }
        val updated = listOf(server) + current
        savePairedServers(updated)
        return updated
    }

    fun removePairedServer(serverId: String): List<PairedServer> {
        val updated = loadPairedServers().filterNot { it.serverId == serverId }
        savePairedServers(updated)
        return updated
    }

    private fun savePairedServers(list: List<PairedServer>) {
        val arr = JSONArray()
        list.forEach { arr.put(it.toJson()) }
        prefs.edit().putString("paired_servers", arr.toString()).apply()
    }

    fun loadSettings(): TabletSettings {
        return TabletSettings(
            language = runCatching {
                AppLanguage.valueOf(prefs.getString("app_language", AppLanguage.SYSTEM.name)!!)
            }.getOrDefault(AppLanguage.SYSTEM),
            inputMode = runCatching {
                InputMode.valueOf(prefs.getString("input_mode", InputMode.ACTIVE_STYLUS.name)!!)
            }.getOrDefault(InputMode.ACTIVE_STYLUS),
            reportRate = runCatching {
                ReportRateHz.valueOf(prefs.getString("report_rate", ReportRateHz.HZ_120.name)!!)
            }.getOrDefault(ReportRateHz.HZ_120),
            pressureEnabled = prefs.getBoolean("pressure_enabled", true),
            pressureSensitivity = prefs.getFloat("pressure_sensitivity", 1.0f),
            simulatedHoverEnabled = prefs.getBoolean("sim_hover_enabled", false),
            simulatedHoverThreshold = prefs.getFloat("sim_hover_threshold", 0.18f),
            barrelButtonMode = runCatching {
                BarrelButtonMode.valueOf(
                    prefs.getString("barrel_mode", BarrelButtonMode.ERASER_WHILE_HELD.name)!!
                )
            }.getOrDefault(BarrelButtonMode.ERASER_WHILE_HELD),
            passiveClutchMode = runCatching {
                PassiveClutchMode.valueOf(
                    prefs.getString("clutch_mode", PassiveClutchMode.HOLD_TO_HOVER.name)!!
                )
            }.getOrDefault(PassiveClutchMode.HOLD_TO_HOVER),
            passiveClutchVisible = prefs.getBoolean("clutch_visible", true),
            autoSwitchOsuMode = prefs.getBoolean("auto_switch_osu_mode", true),
            fixedAreaEnabled = prefs.getBoolean("fixed_area_enabled", false),
            fixedAreaWidthMm = prefs.getFloat("fixed_area_w_mm", 80f),
            fixedAreaHeightMm = prefs.getFloat("fixed_area_h_mm", 45f),
            lockMonitorAspectRatio = prefs.getBoolean("lock_aspect", true),
            tabletAreaScale = prefs.getFloat("area_scale", 1.0f),
            tabletAreaOffsetX = prefs.getFloat("area_off_x", 0.5f),
            tabletAreaOffsetY = prefs.getFloat("area_off_y", 0.5f),
            canvasOverlayEnabled = prefs.getBoolean("overlay_enabled", true),
            canvasOverlayFadeoutMs = prefs.getLong("overlay_fade_ms", 1200L),
            leftHandMode = prefs.getBoolean("left_hand", false),
            orientationLock = runCatching {
                OrientationLockMode.valueOf(
                    prefs.getString("orientation_lock", OrientationLockMode.LANDSCAPE.name)!!
                )
            }.getOrDefault(OrientationLockMode.LANDSCAPE),
            keepScreenOn = prefs.getBoolean("keep_screen_on", true),
            showStatsOverlay = prefs.getBoolean("show_stats", true),
            showShortcutDeck = prefs.getBoolean("show_shortcuts", true),
            trackpadInvertHorizontalScroll = prefs.getBoolean("trackpad_invert_h_scroll", false),
            trackpadInvertVerticalScroll = prefs.getBoolean("trackpad_invert_v_scroll", false)
        )
    }

    fun saveSettings(s: TabletSettings) {
        prefs.edit()
            .putString("app_language", s.language.name)
            .putString("input_mode", s.inputMode.name)
            .putString("report_rate", s.reportRate.name)
            .putBoolean("pressure_enabled", s.pressureEnabled)
            .putFloat("pressure_sensitivity", s.pressureSensitivity)
            .putBoolean("sim_hover_enabled", s.simulatedHoverEnabled)
            .putFloat("sim_hover_threshold", s.simulatedHoverThreshold)
            .putString("barrel_mode", s.barrelButtonMode.name)
            .putString("clutch_mode", s.passiveClutchMode.name)
            .putBoolean("clutch_visible", s.passiveClutchVisible)
            .putBoolean("auto_switch_osu_mode", s.autoSwitchOsuMode)
            .putBoolean("fixed_area_enabled", s.fixedAreaEnabled)
            .putFloat("fixed_area_w_mm", s.fixedAreaWidthMm)
            .putFloat("fixed_area_h_mm", s.fixedAreaHeightMm)
            .putBoolean("lock_aspect", s.lockMonitorAspectRatio)
            .putFloat("area_scale", s.tabletAreaScale)
            .putFloat("area_off_x", s.tabletAreaOffsetX)
            .putFloat("area_off_y", s.tabletAreaOffsetY)
            .putBoolean("overlay_enabled", s.canvasOverlayEnabled)
            .putLong("overlay_fade_ms", s.canvasOverlayFadeoutMs)
            .putBoolean("left_hand", s.leftHandMode)
            .putString("orientation_lock", s.orientationLock.name)
            .putBoolean("keep_screen_on", s.keepScreenOn)
            .putBoolean("show_stats", s.showStatsOverlay)
            .putBoolean("show_shortcuts", s.showShortcutDeck)
            .putBoolean("trackpad_invert_h_scroll", s.trackpadInvertHorizontalScroll)
            .putBoolean("trackpad_invert_v_scroll", s.trackpadInvertVerticalScroll)
            .apply()
    }
}
