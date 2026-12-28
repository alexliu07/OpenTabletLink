package com.opentabletlink.ui.settings

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.ArrowBack
import androidx.compose.material3.ElevatedCard
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilterChip
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Slider
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TopAppBar
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import com.opentabletlink.data.BarrelButtonMode
import com.opentabletlink.data.InputMode
import com.opentabletlink.data.OrientationLockMode
import com.opentabletlink.data.PassiveClutchMode
import com.opentabletlink.data.ReportRateHz
import com.opentabletlink.i18n.AppLanguage
import com.opentabletlink.i18n.LocalStrings
import com.opentabletlink.ui.AppScreen
import com.opentabletlink.ui.TabletViewModel
import kotlin.math.roundToInt

@OptIn(ExperimentalMaterial3Api::class, ExperimentalLayoutApi::class)
@Composable
fun SettingsScreen(viewModel: TabletViewModel) {
    val s by viewModel.settings.collectAsState()
    val str = LocalStrings.current

    Scaffold(
        topBar = {
            TopAppBar(
                windowInsets = WindowInsets.safeDrawing.only(
                    WindowInsetsSides.Top + WindowInsetsSides.Horizontal
                ),
                title = { Text(str.settingsTitle) },
                navigationIcon = {
                    IconButton(onClick = { viewModel.navigateBackFromSettings() }) {
                        Icon(Icons.AutoMirrored.Rounded.ArrowBack, contentDescription = null)
                    }
                }
            )
        }
    ) { padding ->
        LazyColumn(
            modifier = Modifier
                .fillMaxSize()
                .padding(padding),
            contentPadding = PaddingValues(20.dp),
            verticalArrangement = Arrangement.spacedBy(16.dp)
        ) {
            // 0. Language Selector
            item {
                SettingsCard(str.language) {
                    FlowRow(
                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                        verticalArrangement = Arrangement.spacedBy(8.dp)
                    ) {
                        AppLanguage.entries.forEach { lang ->
                            FilterChip(
                                selected = s.language == lang,
                                onClick = { viewModel.updateSettings { it.copy(language = lang) } },
                                label = { Text(str.languageOptionLabel(lang)) }
                            )
                        }
                    }
                    Text(
                        str.languageSubtitle,
                        style = MaterialTheme.typography.bodyMedium,
                        color = MaterialTheme.colorScheme.onSurfaceVariant
                    )
                }
            }

            // 1. Input Mode
            item {
                SettingsCard(str.inputModeSection) {
                    FlowRow(
                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                        verticalArrangement = Arrangement.spacedBy(8.dp)
                    ) {
                        InputMode.entries.forEach { mode ->
                            FilterChip(
                                selected = s.inputMode == mode,
                                onClick = { viewModel.updateSettings { it.copy(inputMode = mode) } },
                                label = { Text(str.inputModeLabel(mode)) }
                            )
                        }
                    }
                    Text(
                        str.inputModeSubtitle(s.inputMode),
                        style = MaterialTheme.typography.bodyMedium,
                        color = MaterialTheme.colorScheme.onSurfaceVariant
                    )
                }
            }

            // 2. Report Rate (up to 240 Hz)
            item {
                SettingsCard(str.reportRateSection) {
                    FlowRow(
                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                        verticalArrangement = Arrangement.spacedBy(8.dp)
                    ) {
                        ReportRateHz.entries.forEach { rate ->
                            FilterChip(
                                selected = s.reportRate == rate,
                                onClick = { viewModel.updateSettings { it.copy(reportRate = rate) } },
                                label = { Text("${rate.hz} Hz") }
                            )
                        }
                    }
                    Text(
                        str.reportRateHint,
                        style = MaterialTheme.typography.bodyMedium,
                        color = MaterialTheme.colorScheme.onSurfaceVariant
                    )
                }
            }

            // 3. osu! Expert Mode — Physical Millimeter Drawing Area
            item {
                SettingsCard(str.osuAreaSection) {
                    SwitchRow(
                        title = str.fixedPhysicalMmTitle,
                        subtitle = str.fixedPhysicalMmSubtitle,
                        checked = s.fixedAreaEnabled,
                        onCheckedChange = { v -> viewModel.updateSettings { it.copy(fixedAreaEnabled = v) } }
                    )
                    SwitchRow(
                        title = str.lockAspectTitle,
                        subtitle = str.lockAspectSubtitle,
                        checked = s.lockMonitorAspectRatio,
                        onCheckedChange = { v -> viewModel.updateSettings { it.copy(lockMonitorAspectRatio = v) } }
                    )

                    if (s.fixedAreaEnabled) {
                        SliderRow(
                            label = "${str.areaWidthMm}: ${s.fixedAreaWidthMm.roundToInt()} mm",
                            value = s.fixedAreaWidthMm,
                            range = 25f..260f,
                            onChange = { v -> viewModel.updateSettings { it.copy(fixedAreaWidthMm = v) } }
                        )
                        if (!s.lockMonitorAspectRatio) {
                            SliderRow(
                                label = "${str.areaHeightMm}: ${s.fixedAreaHeightMm.roundToInt()} mm",
                                value = s.fixedAreaHeightMm,
                                range = 15f..180f,
                                onChange = { v -> viewModel.updateSettings { it.copy(fixedAreaHeightMm = v) } }
                            )
                        }
                    } else {
                        SliderRow(
                            label = "${str.areaScale}: ${(s.tabletAreaScale * 100).roundToInt()}%",
                            value = s.tabletAreaScale,
                            range = 0.3f..1.0f,
                            onChange = { v -> viewModel.updateSettings { it.copy(tabletAreaScale = v) } }
                        )
                    }

                    SliderRow(
                        label = "${str.horizontalPos}: ${(s.tabletAreaOffsetX * 100).roundToInt()}%",
                        value = s.tabletAreaOffsetX,
                        range = 0f..1f,
                        onChange = { v -> viewModel.updateSettings { it.copy(tabletAreaOffsetX = v) } }
                    )
                    SliderRow(
                        label = "${str.verticalPos}: ${(s.tabletAreaOffsetY * 100).roundToInt()}%",
                        value = s.tabletAreaOffsetY,
                        range = 0f..1f,
                        onChange = { v -> viewModel.updateSettings { it.copy(tabletAreaOffsetY = v) } }
                    )
                }
            }

            // 4. Stylus, Pressure Curve, Simulated Hover & Barrel Button
            item {
                SettingsCard(str.stylusPressureSection) {
                    SwitchRow(
                        title = str.pressureSensitivityTitle,
                        subtitle = str.pressureSensitivitySubtitle,
                        checked = s.pressureEnabled,
                        onCheckedChange = { v -> viewModel.updateSettings { it.copy(pressureEnabled = v) } }
                    )
                    if (s.pressureEnabled) {
                        SliderRow(
                            label = "${str.pressureLevelLabel}: ${(s.pressureSensitivity * 100).roundToInt()}%",
                            value = s.pressureSensitivity,
                            range = 0.5f..3.0f,
                            onChange = { v -> viewModel.updateSettings { it.copy(pressureSensitivity = v) } }
                        )
                    }

                    SwitchRow(
                        title = str.simulatedHoverTitle,
                        subtitle = str.simulatedHoverSubtitle,
                        checked = s.simulatedHoverEnabled,
                        onCheckedChange = { v -> viewModel.updateSettings { it.copy(simulatedHoverEnabled = v) } }
                    )
                    if (s.simulatedHoverEnabled) {
                        SliderRow(
                            label = "${str.hoverThresholdLabel}: ${(s.simulatedHoverThreshold * 100).roundToInt()}%",
                            value = s.simulatedHoverThreshold,
                            range = 0.05f..0.5f,
                            onChange = { v -> viewModel.updateSettings { it.copy(simulatedHoverThreshold = v) } }
                        )
                    }

                    Text(str.barrelButtonTitle, style = MaterialTheme.typography.labelLarge)
                    FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        BarrelButtonMode.entries.forEach { mode ->
                            FilterChip(
                                selected = s.barrelButtonMode == mode,
                                onClick = { viewModel.updateSettings { it.copy(barrelButtonMode = mode) } },
                                label = { Text(str.barrelLabel(mode)) }
                            )
                        }
                    }

                    Text(str.passiveClutchTitle, style = MaterialTheme.typography.labelLarge)
                    FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        PassiveClutchMode.entries.forEach { mode ->
                            FilterChip(
                                selected = s.passiveClutchMode == mode,
                                onClick = { viewModel.updateSettings { it.copy(passiveClutchMode = mode) } },
                                label = { Text(str.clutchLabel(mode)) }
                            )
                        }
                    }
                }
            }

            // 5. Trackpad Scroll Direction
            item {
                SettingsCard(str.trackpadSection) {
                    SwitchRow(
                        title = str.invertHorizontalScrollTitle,
                        subtitle = str.invertHorizontalScrollSubtitle,
                        checked = s.trackpadInvertHorizontalScroll,
                        onCheckedChange = { v ->
                            viewModel.updateSettings { it.copy(trackpadInvertHorizontalScroll = v) }
                        }
                    )
                    SwitchRow(
                        title = str.invertVerticalScrollTitle,
                        subtitle = str.invertVerticalScrollSubtitle,
                        checked = s.trackpadInvertVerticalScroll,
                        onCheckedChange = { v ->
                            viewModel.updateSettings { it.copy(trackpadInvertVerticalScroll = v) }
                        }
                    )
                }
            }

            // 6. Canvas Overlay & Ergonomics
            item {
                SettingsCard(str.overlayErgonomicsSection) {
                    SwitchRow(
                        title = str.penTrailsTitle,
                        subtitle = str.penTrailsSubtitle,
                        checked = s.canvasOverlayEnabled,
                        onCheckedChange = { v -> viewModel.updateSettings { it.copy(canvasOverlayEnabled = v) } }
                    )
                    if (s.canvasOverlayEnabled) {
                        SliderRow(
                            label = "${str.trailFadeoutLabel}: ${s.canvasOverlayFadeoutMs} ms",
                            value = s.canvasOverlayFadeoutMs.toFloat(),
                            range = 300f..3000f,
                            onChange = { v -> viewModel.updateSettings { it.copy(canvasOverlayFadeoutMs = v.toLong()) } }
                        )
                    }
                    SwitchRow(
                        title = str.leftHandTitle,
                        subtitle = str.leftHandSubtitle,
                        checked = s.leftHandMode,
                        onCheckedChange = { v -> viewModel.updateSettings { it.copy(leftHandMode = v) } }
                    )
                    SwitchRow(
                        title = str.keepScreenOnTitle,
                        subtitle = str.keepScreenOnSubtitle,
                        checked = s.keepScreenOn,
                        onCheckedChange = { v -> viewModel.updateSettings { it.copy(keepScreenOn = v) } }
                    )
                    SwitchRow(
                        title = str.statsOverlayTitle,
                        subtitle = str.statsOverlaySubtitle,
                        checked = s.showStatsOverlay,
                        onCheckedChange = { v -> viewModel.updateSettings { it.copy(showStatsOverlay = v) } }
                    )

                    Text(str.orientationLockTitle, style = MaterialTheme.typography.labelLarge)
                    FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        OrientationLockMode.entries.forEach { mode ->
                            FilterChip(
                                selected = s.orientationLock == mode,
                                onClick = { viewModel.updateSettings { it.copy(orientationLock = mode) } },
                                label = { Text(str.orientationLabel(mode)) }
                            )
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun SettingsCard(title: String, content: @Composable () -> Unit) {
    ElevatedCard(shape = MaterialTheme.shapes.large, modifier = Modifier.fillMaxWidth()) {
        Column(
            modifier = Modifier.padding(18.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp)
        ) {
            Text(title, style = MaterialTheme.typography.titleMedium)
            content()
        }
    }
}

@Composable
private fun SwitchRow(
    title: String,
    subtitle: String,
    checked: Boolean,
    onCheckedChange: (Boolean) -> Unit
) {
    Row(
        modifier = Modifier.fillMaxWidth(),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.SpaceBetween
    ) {
        Column(modifier = Modifier.weight(1f).padding(end = 12.dp)) {
            Text(title, style = MaterialTheme.typography.bodyMedium)
            Text(
                subtitle,
                style = MaterialTheme.typography.labelMedium,
                color = MaterialTheme.colorScheme.onSurfaceVariant
            )
        }
        Switch(checked = checked, onCheckedChange = onCheckedChange)
    }
}

@Composable
private fun SliderRow(
    label: String,
    value: Float,
    range: ClosedFloatingPointRange<Float>,
    onChange: (Float) -> Unit
) {
    Column {
        Text(label, style = MaterialTheme.typography.labelLarge)
        Slider(value = value.coerceIn(range), onValueChange = onChange, valueRange = range)
    }
}
