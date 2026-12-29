package com.opentabletlink.ui.tablet

import android.graphics.RectF
import android.os.SystemClock
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.gestures.detectDragGestures
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.GridItemSpan
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.foundation.lazy.grid.itemsIndexed
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.Backspace
import androidx.compose.material.icons.rounded.Close
import androidx.compose.material.icons.rounded.Fullscreen
import androidx.compose.material.icons.rounded.FullscreenExit
import androidx.compose.material.icons.rounded.Gamepad
import androidx.compose.material.icons.rounded.Keyboard
import androidx.compose.material.icons.rounded.Mouse
import androidx.compose.material.icons.rounded.Draw
import androidx.compose.material.icons.rounded.Settings
import androidx.compose.material.icons.rounded.TouchApp
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.FilledTonalIconButton
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.PathEffect
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.boundsInWindow
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.opentabletlink.data.DefaultArtShortcuts
import com.opentabletlink.data.InputMode
import com.opentabletlink.data.ShortcutButton
import com.opentabletlink.i18n.LocalStrings
import com.opentabletlink.net.ConnectionState
import com.opentabletlink.ui.AppScreen
import com.opentabletlink.ui.TabletViewModel
import kotlin.math.roundToInt

@Composable
fun TabletCanvasScreen(viewModel: TabletViewModel) {
    val str = LocalStrings.current
    val settings by viewModel.settings.collectAsState()
    val focusMode by viewModel.focusMode.collectAsState()
    val trails by viewModel.inputEngine.trailPoints.collectAsState()
    val localStats by viewModel.inputEngine.stats.collectAsState()
    val linkQuality by viewModel.grpcClient.linkQuality.collectAsState()
    val connState by viewModel.grpcClient.connectionState.collectAsState()

    DisposableEffect(Unit) {
        viewModel.inputEngine.activeSurfaceActive = true
        onDispose {
            viewModel.inputEngine.activeSurfaceActive = false
            viewModel.inputEngine.clutchHeld = false
            viewModel.inputEngine.clearExcludedUiRects()
        }
    }

    DisposableEffect(focusMode) {
        if (focusMode) {
            viewModel.inputEngine.removeExcludedUiRect("toolbar")
            viewModel.inputEngine.removeExcludedUiRect("area_badge")
            viewModel.inputEngine.removeExcludedUiRect("stats_pill")
        } else {
            viewModel.inputEngine.removeExcludedUiRect("focus_exit")
        }
        onDispose {}
    }

    DisposableEffect(settings.inputMode, settings.passiveClutchVisible) {
        if (settings.inputMode != InputMode.PASSIVE_STYLUS || !settings.passiveClutchVisible) {
            viewModel.inputEngine.removeExcludedUiRect("clutch")
        }
        onDispose {}
    }

    DisposableEffect(connState) {
        if (connState is ConnectionState.Connected) {
            viewModel.inputEngine.removeExcludedUiRect("reconnect_pill")
        }
        onDispose {}
    }

    Row(
        modifier = Modifier
            .fillMaxSize()
            .background(MaterialTheme.colorScheme.background)
            .safeDrawingPadding()
    ) {
        // Shortcut Deck on left for right-handed users, or on right for left-handed users
        if (!focusMode && settings.showShortcutDeck && !settings.leftHandMode) {
            ShortcutDeckPanel(viewModel = viewModel)
        }

        // Main Active Tablet / osu! Surface
        Box(
            modifier = Modifier
                .weight(1f)
                .fillMaxHeight()
                .onGloballyPositioned { coords ->
                    val b = coords.boundsInWindow()
                    viewModel.inputEngine.surfaceBoundsInWindow =
                        RectF(b.left, b.top, b.right, b.bottom)
                }
        ) {
            // Active area border + fading Canvas Overlay trails
            val accentColor = when (settings.inputMode) {
                InputMode.OSU_GAMING_RAW -> MaterialTheme.colorScheme.secondary
                else -> MaterialTheme.colorScheme.primary
            }
            val gridColor = MaterialTheme.colorScheme.outline.copy(alpha = 0.25f)

            Canvas(modifier = Modifier.fillMaxSize()) {
                val area = viewModel.inputEngine.computeActiveAreaRect(size.width, size.height)

                // Draw subtle active drawing / osu! physical area guide
                drawRect(
                    color = accentColor.copy(alpha = 0.06f),
                    topLeft = Offset(area.left, area.top),
                    size = Size(area.width(), area.height())
                )
                drawRect(
                    color = accentColor.copy(alpha = 0.75f),
                    topLeft = Offset(area.left, area.top),
                    size = Size(area.width(), area.height()),
                    style = Stroke(
                        width = 2.dp.toPx(),
                        pathEffect = PathEffect.dashPathEffect(floatArrayOf(16f, 10f))
                    )
                )

                // Center crosshairs inside active area
                val midX = area.centerX()
                val midY = area.centerY()
                drawLine(gridColor, Offset(midX, area.top), Offset(midX, area.bottom), 1f)
                drawLine(gridColor, Offset(area.left, midY), Offset(area.right, midY), 1f)

                // Canvas Overlay fadeout strokes
                if (settings.canvasOverlayEnabled && trails.size >= 2) {
                    val now = SystemClock.uptimeMillis()
                    val fadeMs = settings.canvasOverlayFadeoutMs.coerceAtLeast(200L).toFloat()
                    for (i in 1 until trails.size) {
                        val a = trails[i - 1]
                        val b = trails[i]
                        if (b.strokeStart) continue
                        val age = (now - b.timestampMs).coerceAtLeast(0L)
                        val alpha = (1f - age / fadeMs).coerceIn(0f, 1f)
                        if (alpha > 0.02f) {
                            drawLine(
                                color = accentColor.copy(alpha = alpha * 0.85f),
                                start = Offset(a.x, a.y),
                                end = Offset(b.x, b.y),
                                strokeWidth = (2f + b.pressure * 10f),
                                cap = StrokeCap.Round
                            )
                        }
                    }
                }
            }

            // Area badge (shows physical mm dimensions in osu! Expert Mode)
            if (!focusMode) {
                Surface(
                    shape = RoundedCornerShape(16.dp),
                    color = MaterialTheme.colorScheme.surfaceVariant.copy(alpha = 0.85f),
                    contentColor = MaterialTheme.colorScheme.onSurfaceVariant,
                    modifier = Modifier
                        .align(Alignment.TopStart)
                        .padding(14.dp)
                        .onGloballyPositioned { c ->
                            val b = c.boundsInWindow()
                            viewModel.inputEngine.setExcludedUiRect(
                                "area_badge",
                                RectF(b.left, b.top, b.right, b.bottom)
                            )
                        }
                ) {
                    val modeText = str.inputModeLabel(settings.inputMode)
                    val areaLabel = if (settings.fixedAreaEnabled) {
                        "$modeText · ${settings.fixedAreaWidthMm.toInt()}×${settings.fixedAreaHeightMm.toInt()} mm"
                    } else {
                        "$modeText · ${(settings.tabletAreaScale * 100).toInt()}%"
                    }
                    Text(
                        text = areaLabel,
                        style = MaterialTheme.typography.labelMedium,
                        modifier = Modifier.padding(horizontal = 12.dp, vertical = 6.dp)
                    )
                }
            }

            // Live Latency / Report Rate Telemetry Pill
            if (settings.showStatsOverlay && !focusMode) {
                Surface(
                    shape = RoundedCornerShape(16.dp),
                    color = MaterialTheme.colorScheme.surfaceVariant.copy(alpha = 0.88f),
                    contentColor = MaterialTheme.colorScheme.secondary,
                    modifier = Modifier
                        .align(Alignment.TopEnd)
                        .padding(14.dp)
                        .onGloballyPositioned { c ->
                            val b = c.boundsInWindow()
                            viewModel.inputEngine.setExcludedUiRect(
                                "stats_pill",
                                RectF(b.left, b.top, b.right, b.bottom)
                            )
                        }
                ) {
                    val hz = localStats.measuredHz.roundToInt()
                    val p50 = linkQuality?.ageP50Ms ?: localStats.p50IntervalMs.toDouble()
                    val stalls = linkQuality?.stallsInWindow ?: 0
                    val eventSuffix = localStats.lastStylusEvent?.let { " · $it" } ?: ""
                    Text(
                        text = "$hz / ${settings.reportRate.hz} Hz · p50 ${"%.1f".format(p50)} ms · ${str.stallsLabel} $stalls$eventSuffix",
                        style = MaterialTheme.typography.labelMedium,
                        color = MaterialTheme.colorScheme.secondary,
                        modifier = Modifier.padding(horizontal = 12.dp, vertical = 6.dp)
                    )
                }
            }

            // Non-intrusive Auto-Reconnect Status Pill (tap to retry immediately)
            if (connState is ConnectionState.Reconnecting || connState is ConnectionState.Error) {
                val attempt = (connState as? ConnectionState.Reconnecting)?.attempt
                Surface(
                    onClick = { viewModel.retryReconnectNow() },
                    shape = RoundedCornerShape(20.dp),
                    color = MaterialTheme.colorScheme.errorContainer.copy(alpha = 0.94f),
                    contentColor = MaterialTheme.colorScheme.onErrorContainer,
                    tonalElevation = 6.dp,
                    modifier = Modifier
                        .align(Alignment.TopCenter)
                        .padding(top = 14.dp)
                        .onGloballyPositioned { c ->
                            val b = c.boundsInWindow()
                            viewModel.inputEngine.setExcludedUiRect(
                                "reconnect_pill",
                                RectF(b.left - 8f, b.top - 8f, b.right + 8f, b.bottom + 8f)
                            )
                        }
                ) {
                    Row(
                        modifier = Modifier.padding(horizontal = 14.dp, vertical = 8.dp),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(8.dp)
                    ) {
                        CircularProgressIndicator(
                            modifier = Modifier.size(14.dp),
                            strokeWidth = 2.dp,
                            color = MaterialTheme.colorScheme.onErrorContainer
                        )
                        Text(
                            text = if (attempt != null) "${str.reconnectingLabel} (#$attempt)" else str.reconnectingLabel,
                            style = MaterialTheme.typography.labelMedium
                        )
                    }
                }
            }

            // Passive Stylus Floating Draggable Draw/Hover Clutch
            if (settings.inputMode == InputMode.PASSIVE_STYLUS && settings.passiveClutchVisible) {
                var clutchX by remember { mutableFloatStateOf(40f) }
                var clutchY by remember { mutableFloatStateOf(260f) }
                val clutchSource = remember { MutableInteractionSource() }
                val isClutchPressed by clutchSource.collectIsPressedAsState()

                LaunchedEffect(isClutchPressed) {
                    viewModel.inputEngine.clutchHeld = isClutchPressed
                }

                Surface(
                    onClick = {},
                    interactionSource = clutchSource,
                    shape = CircleShape,
                    color = if (isClutchPressed) MaterialTheme.colorScheme.secondary else MaterialTheme.colorScheme.primaryContainer,
                    tonalElevation = 6.dp,
                    modifier = Modifier
                        .offset { IntOffset(clutchX.roundToInt(), clutchY.roundToInt()) }
                        .size(74.dp)
                        .onGloballyPositioned { c ->
                            val b = c.boundsInWindow()
                            viewModel.inputEngine.setExcludedUiRect(
                                "clutch",
                                RectF(b.left - 8f, b.top - 8f, b.right + 8f, b.bottom + 8f)
                            )
                        }
                        .pointerInput(Unit) {
                            detectDragGestures { change, dragAmount ->
                                change.consume()
                                clutchX += dragAmount.x
                                clutchY += dragAmount.y
                            }
                        }
                ) {
                    Box(contentAlignment = Alignment.Center) {
                        Text(
                            text = if (isClutchPressed) str.hoverBadge else str.clutchBadge,
                            style = MaterialTheme.typography.labelMedium,
                            fontWeight = FontWeight.Bold
                        )
                    }
                }
            }

            // Expressive Floating Bottom Toolbar (or minimal Focus Mode Exit button)
            if (focusMode) {
                FilledTonalIconButton(
                    onClick = { viewModel.setFocusMode(false) },
                    modifier = Modifier
                        .align(Alignment.TopEnd)
                        .padding(12.dp)
                        .onGloballyPositioned { c ->
                            val b = c.boundsInWindow()
                            viewModel.inputEngine.setExcludedUiRect(
                                "focus_exit",
                                RectF(b.left - 12f, b.top - 12f, b.right + 12f, b.bottom + 12f)
                            )
                        }
                ) {
                    Icon(Icons.Rounded.FullscreenExit, contentDescription = "Exit Focus Mode")
                }
            } else {
                Surface(
                    shape = RoundedCornerShape(32.dp),
                    tonalElevation = 8.dp,
                    shadowElevation = 6.dp,
                    color = MaterialTheme.colorScheme.surface.copy(alpha = 0.94f),
                    contentColor = MaterialTheme.colorScheme.onSurface,
                    modifier = Modifier
                        .align(Alignment.BottomCenter)
                        .padding(bottom = 16.dp)
                        .onGloballyPositioned { c ->
                            val b = c.boundsInWindow()
                            viewModel.inputEngine.setExcludedUiRect(
                                "toolbar",
                                RectF(b.left - 12f, b.top - 12f, b.right + 12f, b.bottom + 12f)
                            )
                        }
                        .border(
                            1.dp,
                            MaterialTheme.colorScheme.outline.copy(alpha = 0.25f),
                            RoundedCornerShape(32.dp)
                        )
                ) {
                    Row(
                        modifier = Modifier.padding(horizontal = 10.dp, vertical = 6.dp),
                        horizontalArrangement = Arrangement.spacedBy(4.dp),
                        verticalAlignment = Alignment.CenterVertically
                    ) {
                        ModeChip(
                            selected = settings.inputMode == InputMode.ACTIVE_STYLUS,
                            icon = Icons.Rounded.Draw,
                            desc = "Active Stylus",
                            onClick = { viewModel.updateSettings { it.copy(inputMode = InputMode.ACTIVE_STYLUS) } }
                        )
                        ModeChip(
                            selected = settings.inputMode == InputMode.PASSIVE_STYLUS,
                            icon = Icons.Rounded.TouchApp,
                            desc = "Passive Stylus",
                            onClick = { viewModel.updateSettings { it.copy(inputMode = InputMode.PASSIVE_STYLUS) } }
                        )
                        ModeChip(
                            selected = settings.inputMode == InputMode.OSU_GAMING_RAW,
                            icon = Icons.Rounded.Gamepad,
                            desc = "osu! Raw Input",
                            onClick = { viewModel.updateSettings { it.copy(inputMode = InputMode.OSU_GAMING_RAW) } }
                        )
                        ModeChip(
                            selected = settings.inputMode == InputMode.TRACKPAD_MOUSE,
                            icon = Icons.Rounded.Mouse,
                            desc = "Trackpad",
                            onClick = { viewModel.updateSettings { it.copy(inputMode = InputMode.TRACKPAD_MOUSE) } }
                        )

                        Spacer(Modifier.width(6.dp))

                        IconButton(onClick = { viewModel.inputEngine.clearTrails() }) {
                            Icon(
                                Icons.AutoMirrored.Rounded.Backspace,
                                contentDescription = "Clear Trails",
                                tint = MaterialTheme.colorScheme.onSurfaceVariant
                            )
                        }
                        IconButton(onClick = {
                            viewModel.updateSettings { it.copy(showShortcutDeck = !it.showShortcutDeck) }
                        }) {
                            Icon(
                                Icons.Rounded.Keyboard,
                                contentDescription = "Toggle Shortcuts",
                                tint = if (settings.showShortcutDeck) {
                                    MaterialTheme.colorScheme.primary
                                } else {
                                    MaterialTheme.colorScheme.onSurfaceVariant
                                }
                            )
                        }
                        IconButton(onClick = { viewModel.setFocusMode(true) }) {
                            Icon(
                                Icons.Rounded.Fullscreen,
                                contentDescription = "Focus Mode",
                                tint = MaterialTheme.colorScheme.onSurfaceVariant
                            )
                        }
                        IconButton(onClick = { viewModel.navigateTo(AppScreen.SETTINGS) }) {
                            Icon(
                                Icons.Rounded.Settings,
                                contentDescription = "Settings",
                                tint = MaterialTheme.colorScheme.onSurfaceVariant
                            )
                        }
                        IconButton(onClick = { viewModel.disconnect() }) {
                            Icon(
                                Icons.Rounded.Close,
                                contentDescription = "Disconnect",
                                tint = MaterialTheme.colorScheme.error
                            )
                        }
                    }
                }
            }
        }

        if (!focusMode && settings.showShortcutDeck && settings.leftHandMode) {
            ShortcutDeckPanel(viewModel = viewModel)
        }
    }
}

@Composable
private fun ModeChip(
    selected: Boolean,
    icon: androidx.compose.ui.graphics.vector.ImageVector,
    desc: String,
    onClick: () -> Unit
) {
    Surface(
        onClick = onClick,
        shape = CircleShape,
        color = if (selected) MaterialTheme.colorScheme.primaryContainer else Color.Transparent,
        contentColor = if (selected) MaterialTheme.colorScheme.onPrimaryContainer else MaterialTheme.colorScheme.onSurfaceVariant
    ) {
        Box(modifier = Modifier.padding(10.dp)) {
            Icon(icon, contentDescription = desc, modifier = Modifier.size(20.dp))
        }
    }
}

@Composable
private fun ShortcutDeckPanel(viewModel: TabletViewModel) {
    val str = LocalStrings.current
    val serverInfo by viewModel.grpcClient.serverInfo.collectAsState()

    val fgApp = serverInfo?.takeIf { it.hasForegroundApp() }?.foregroundApp
    val activeProfileName = fgApp?.profileName?.takeIf { it.isNotBlank() }
    val activeProcessName = fgApp?.processName?.takeIf { it.isNotBlank() }
    val appShortcuts = remember(serverInfo) {
        serverInfo?.activeShortcutsList.orEmpty().map { spec ->
            ShortcutButton(
                id = spec.id,
                label = spec.label,
                modifiers = spec.modifiers,
                hidKeyCodes = spec.hidKeyCodesList,
                holdMode = spec.holdMode
            )
        }
    }

    Surface(
        tonalElevation = 3.dp,
        color = MaterialTheme.colorScheme.surface,
        modifier = Modifier
            .width(152.dp)
            .fillMaxHeight()
    ) {
        LazyVerticalGrid(
            columns = GridCells.Fixed(2),
            verticalArrangement = Arrangement.spacedBy(8.dp),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
            modifier = Modifier
                .fillMaxSize()
                .padding(10.dp)
        ) {
            // Section 1: Universal Shortcuts
            item(span = { GridItemSpan(2) }, key = "hdr_shortcuts") {
                Text(
                    str.shortcutsHeader,
                    style = MaterialTheme.typography.labelMedium,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    modifier = Modifier.padding(start = 4.dp, bottom = 2.dp)
                )
            }

            items(DefaultArtShortcuts, key = { "gen_${it.id}" }) { btn ->
                ShortcutKeyTile(
                    btn = btn,
                    displayLabel = str.shortcutLabel(btn.id, btn.label),
                    viewModel = viewModel,
                    isAppFeature = false
                )
            }

            // Section 2: App-Specific Features (synced dynamically from PC foreground monitor)
            item(span = { GridItemSpan(2) }, key = "hdr_app_features") {
                Column(modifier = Modifier.padding(top = 6.dp, bottom = 2.dp)) {
                    HorizontalDivider(
                        color = MaterialTheme.colorScheme.outlineVariant.copy(alpha = 0.6f),
                        modifier = Modifier.padding(bottom = 8.dp)
                    )
                    Text(
                        str.appFeaturesHeader,
                        style = MaterialTheme.typography.labelMedium,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        modifier = Modifier.padding(start = 4.dp)
                    )
                    val subtitle = activeProfileName ?: activeProcessName
                    if (subtitle != null) {
                        Text(
                            text = subtitle,
                            style = MaterialTheme.typography.labelSmall,
                            color = if (activeProfileName != null) {
                                MaterialTheme.colorScheme.primary
                            } else {
                                MaterialTheme.colorScheme.onSurfaceVariant.copy(alpha = 0.7f)
                            },
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                            modifier = Modifier.padding(start = 4.dp, top = 2.dp)
                        )
                    }
                }
            }

            if (appShortcuts.isEmpty()) {
                item(span = { GridItemSpan(2) }, key = "empty_app_features") {
                    Text(
                        text = str.noAppFeatures,
                        style = MaterialTheme.typography.labelSmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant.copy(alpha = 0.6f),
                        modifier = Modifier.padding(horizontal = 4.dp, vertical = 6.dp)
                    )
                }
            } else {
                itemsIndexed(
                    items = appShortcuts,
                    key = { idx, btn -> "app_${activeProfileName.orEmpty()}_${idx}_${btn.id}" }
                ) { _, btn ->
                    ShortcutKeyTile(
                        btn = btn,
                        displayLabel = btn.label,
                        viewModel = viewModel,
                        isAppFeature = true
                    )
                }
            }
        }
    }
}

@Composable
private fun ShortcutKeyTile(
    btn: ShortcutButton,
    displayLabel: String,
    viewModel: TabletViewModel,
    isAppFeature: Boolean
) {
    val interactionSource = remember { MutableInteractionSource() }
    val pressed by interactionSource.collectIsPressedAsState()

    if (btn.holdMode) {
        LaunchedEffect(pressed) {
            viewModel.inputEngine.setShortcutPressed(btn.modifiers, btn.hidKeyCodes, pressed)
        }
        DisposableEffect(btn.id, btn.modifiers, btn.hidKeyCodes) {
            onDispose {
                viewModel.inputEngine.setShortcutPressed(btn.modifiers, btn.hidKeyCodes, false)
            }
        }
    }

    val containerColor = when {
        pressed -> MaterialTheme.colorScheme.primaryContainer
        isAppFeature -> MaterialTheme.colorScheme.secondaryContainer.copy(alpha = 0.72f)
        else -> MaterialTheme.colorScheme.surfaceVariant
    }
    val contentColor = when {
        pressed -> MaterialTheme.colorScheme.onPrimaryContainer
        isAppFeature -> MaterialTheme.colorScheme.onSecondaryContainer
        else -> MaterialTheme.colorScheme.onSurfaceVariant
    }

    Surface(
        onClick = {
            if (!btn.holdMode) {
                viewModel.inputEngine.triggerShortcutTap(btn.modifiers, btn.hidKeyCodes)
            }
        },
        interactionSource = interactionSource,
        shape = RoundedCornerShape(16.dp),
        color = containerColor,
        contentColor = contentColor,
        modifier = Modifier.fillMaxWidth()
    ) {
        Box(
            contentAlignment = Alignment.Center,
            modifier = Modifier.padding(vertical = 12.dp, horizontal = 4.dp)
        ) {
            Text(
                text = displayLabel,
                fontSize = 11.sp,
                fontWeight = FontWeight.SemiBold,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis
            )
        }
    }
}
