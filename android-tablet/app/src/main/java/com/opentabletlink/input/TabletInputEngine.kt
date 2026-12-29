package com.opentabletlink.input

import android.graphics.RectF
import android.os.SystemClock
import android.util.DisplayMetrics
import android.view.MotionEvent
import com.opentabletlink.data.HidKeys
import com.opentabletlink.data.HidModifiers
import com.opentabletlink.data.InputMode
import com.opentabletlink.data.PassiveClutchMode
import com.opentabletlink.data.TabletSettings
import com.opentabletlink.net.TabletGrpcClient
import com.opentabletlink.proto.AbsoluteMouseEvent
import com.opentabletlink.proto.KeyboardEvent
import com.opentabletlink.proto.MouseEvent
import com.opentabletlink.proto.PenEvent
import com.opentabletlink.proto.TouchEvent
import com.opentabletlink.proto.TouchGestureKind
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import java.util.concurrent.ConcurrentHashMap
import kotlin.math.abs
import kotlin.math.cos
import kotlin.math.hypot
import kotlin.math.pow
import kotlin.math.roundToInt
import kotlin.math.sin

data class RawPointerSample(
    val screenX: Float,
    val screenY: Float,
    val pressure: Float,
    val tiltRad: Float,
    val orientationRad: Float,
    val actionMasked: Int,
    val toolType: Int,
    val buttonState: Int,
    val eventTimeMs: Long,
    val pointerCount: Int = 1,
    val secondScreenX: Float = Float.NaN,
    val secondScreenY: Float = Float.NaN
)

data class TrailPoint(
    val x: Float,
    val y: Float,
    val pressure: Float,
    val timestampMs: Long,
    val strokeStart: Boolean
)

data class LocalInputStats(
    val measuredHz: Float = 0f,
    val p50IntervalMs: Float = 0f,
    val activePressure: Float = 0f,
    val isHovering: Boolean = false,
    val lastStylusEvent: String? = null
)

/**
 * High-rate stylus & osu! input processing engine.
 *
 * Receives unbatched samples from `MainActivity.dispatchTouchEvent` (supporting up to 240 Hz),
 * maps physical millimeter areas via hardware `xdpi/ydpi`, applies pressure curve / Simulated Hover
 * / Passive Clutch, and routes events to the active gRPC stream.
 */
class TabletInputEngine(
    private val grpcClient: TabletGrpcClient,
    private val displayMetrics: DisplayMetrics
) {
    @Volatile var settings: TabletSettings = TabletSettings()
    @Volatile var surfaceBoundsInWindow: RectF = RectF()
    @Volatile var activeSurfaceActive: Boolean = false
    @Volatile var clutchHeld: Boolean = false
    @Volatile var targetMonitorAspect: Float = 16f / 9f

    /** Window-coordinate rects of floating UI controls (bottom toolbar, clutch, exit button, pills)
     *  so tapping them never leaks spurious clicks to the Windows taskbar or desktop. */
    private val excludedUiRects = ConcurrentHashMap<String, RectF>()
    private var gestureBlockedByUi = false

    fun setExcludedUiRect(key: String, rect: RectF) {
        excludedUiRects[key] = rect
    }

    fun removeExcludedUiRect(key: String) {
        excludedUiRects.remove(key)
    }

    fun clearExcludedUiRects() {
        excludedUiRects.clear()
        gestureBlockedByUi = false
    }

    /** Release any active pen contact or held mouse button cleanly (e.g. when switching InputMode). */
    fun releaseAllInputs() {
        val nowUs = SystemClock.elapsedRealtimeNanos() / 1000L
        simHoverEngaged = false
        auxStylusKeyMask = 0
        lastPenInRange = false
        lastPenTipDown = false
        resetTrackpadState()
        grpcClient.sendPen(
            PenEvent.newBuilder()
                .setInRange(false)
                .setTipDown(false)
                .setPressure(0f)
                .setButtonMask(0)
                .setHasButtonMask(true)
                .setClientTimestampUs(nowUs)
                .build()
        )
        grpcClient.sendMouse(
            MouseEvent.newBuilder()
                .setDx(0)
                .setDy(0)
                .setButtons(0)
                .setClientTimestampUs(nowUs)
                .build()
        )
    }

    /** Update pen barrel rotation angle (e.g. Xiaomi Focus Pen Pro Axis 17 posture). */
    fun onStylusTwist(degrees: Float) {
        if (!degrees.isFinite()) return
        lastStylusTwistDeg = ((degrees % 360f) + 360f) % 360f
    }

    /** Forward hold-capable hardware stylus button key events (slots 0..6) to PC Server. */
    fun onStylusHardwareKey(slotBit: Int, pressed: Boolean, debugLabel: String? = null) {
        if (!activeSurfaceActive) return
        // If pressed again while already latched (some firmwares omit ACTION_UP), emit a clean release first
        if (pressed && (auxStylusKeyMask and slotBit) != 0) {
            val released = auxStylusKeyMask and slotBit.inv()
            auxStylusKeyMask = released
            sendAuxPenButtonPacket(released)
        }
        val next = if (pressed) (auxStylusKeyMask or slotBit) else (auxStylusKeyMask and slotBit.inv())
        if (next == auxStylusKeyMask) return
        auxStylusKeyMask = next
        if (pressed && !debugLabel.isNullOrBlank()) {
            recordStylusEventBanner(debugLabel)
        }
        sendAuxPenButtonPacket(next)
    }

    /** Forward momentary stylus gestures (Double-Tap, Slide Up, Slide Down) as a guaranteed 0->1->0 pulse. */
    fun pulseStylusHardwareKey(slotBit: Int, debugLabel: String) {
        if (!activeSurfaceActive) return
        recordStylusEventBanner(debugLabel)
        val withBit = auxStylusKeyMask or slotBit
        val withoutBit = auxStylusKeyMask and slotBit.inv()
        sendAuxPenButtonPacket(withBit)
        sendAuxPenButtonPacket(withoutBit)
    }

    private fun recordStylusEventBanner(label: String) {
        lastStylusEventLabel = label
        lastStylusEventMs = SystemClock.uptimeMillis()
        _stats.value = _stats.value.copy(lastStylusEvent = label)
    }

    private fun sendAuxPenButtonPacket(mask: Int) {
        val nowUs = SystemClock.elapsedRealtimeNanos() / 1000L
        grpcClient.sendPen(
            PenEvent.newBuilder()
                .setX(lastPenNx)
                .setY(lastPenNy)
                .setPressure(0f)
                .setTwist(lastStylusTwistDeg)
                .setInRange(lastPenInRange)
                .setTipDown(lastPenTipDown)
                .setBarrelButton((mask and (1 shl 0)) != 0)
                .setEraser((mask and (1 shl 2)) != 0)
                .setButtonMask(mask)
                .setHasButtonMask(true)
                .setClientTimestampUs(nowUs)
                .build()
        )
    }

    private enum class TwoFingerGestureMode {
        UNDECIDED,
        SCROLL_VERTICAL,
        SCROLL_HORIZONTAL,
        SCROLL_FREE,
        ZOOM
    }

    private fun resetTwoFingerState() {
        twoFingerMode = TwoFingerGestureMode.UNDECIDED
        lastTwoFingerMidX = Float.NaN
        lastTwoFingerMidY = Float.NaN
        lastTwoFingerSpan = Float.NaN
        twoFingerCumDx = 0f
        twoFingerCumDy = 0f
        twoFingerCumDSpan = 0f
        scrollAccumX = 0f
        scrollAccumY = 0f
        zoomAccum = 0f
    }

    private fun resetTrackpadState() {
        lastTrackpadX = Float.NaN
        lastTrackpadY = Float.NaN
        trackpadCursorRemX = 0f
        trackpadCursorRemY = 0f
        trackpadDownX = Float.NaN
        trackpadDownY = Float.NaN
        trackpadDownTimeMs = 0L
        trackpadMoved = false
        trackpadMaxPointers = 0
        resetTwoFingerState()
    }

    private fun isPointInsideExcludedUi(screenX: Float, screenY: Float): Boolean {
        for (r in excludedUiRects.values) {
            if (r.contains(screenX, screenY)) return true
        }
        return false
    }

    private val _stats = MutableStateFlow(LocalInputStats())
    val stats: StateFlow<LocalInputStats> = _stats.asStateFlow()

    private val _trailPoints = MutableStateFlow<List<TrailPoint>>(emptyList())
    val trailPoints: StateFlow<List<TrailPoint>> = _trailPoints.asStateFlow()

    private var lastSentUs = 0L
    private var lastTrackpadX = Float.NaN
    private var lastTrackpadY = Float.NaN
    private var trackpadCursorRemX = 0f
    private var trackpadCursorRemY = 0f
    private var trackpadDownX = Float.NaN
    private var trackpadDownY = Float.NaN
    private var trackpadDownTimeMs = 0L
    private var trackpadMoved = false
    private var trackpadMaxPointers = 0
    private var twoFingerMode = TwoFingerGestureMode.UNDECIDED
    private var lastTwoFingerMidX = Float.NaN
    private var lastTwoFingerMidY = Float.NaN
    private var lastTwoFingerSpan = Float.NaN
    private var twoFingerCumDx = 0f
    private var twoFingerCumDy = 0f
    private var twoFingerCumDSpan = 0f
    private var scrollAccumX = 0f
    private var scrollAccumY = 0f
    private var zoomAccum = 0f
    private var simHoverEngaged = false
    @Volatile private var auxStylusKeyMask = 0
    @Volatile private var lastStylusTwistDeg = 0f
    @Volatile private var lastStylusEventLabel: String? = null
    @Volatile private var lastStylusEventMs = 0L
    @Volatile private var lastPenNx = 0.5f
    @Volatile private var lastPenNy = 0.5f
    @Volatile private var lastPenInRange = false
    @Volatile private var lastPenTipDown = false

    private val intervalWindow = ArrayDeque<Float>(128)
    private var lastSampleTimeNs = 0L
    private var lastStatsPublishMs = 0L

    private val heldModifiers = mutableSetOf<Int>()
    private val heldHidKeys = linkedSetOf<Int>()

    /**
     * Compute active drawing rectangle (in surface-local pixel coordinates), honoring either:
     * - osu! Expert Mode physical millimeter dimensions (`fixedAreaWidthMm` x `fixedAreaHeightMm`)
     *   converted using hardware `DisplayMetrics.xdpi` / `ydpi`, OR
     * - Percentage scale (`tabletAreaScale`) with optional monitor aspect ratio lock.
     */
    fun computeActiveAreaRect(surfaceW: Float, surfaceH: Float): RectF {
        if (surfaceW <= 1f || surfaceH <= 1f) return RectF(0f, 0f, 1f, 1f)
        val s = settings

        var rectW: Float
        var rectH: Float
        if (s.fixedAreaEnabled) {
            val xdpi = displayMetrics.xdpi.takeIf { it > 40f } ?: displayMetrics.densityDpi.toFloat()
            val ydpi = displayMetrics.ydpi.takeIf { it > 40f } ?: displayMetrics.densityDpi.toFloat()
            rectW = (s.fixedAreaWidthMm / 25.4f) * xdpi
            rectH = if (s.lockMonitorAspectRatio) {
                rectW / targetMonitorAspect.coerceIn(0.25f, 4.0f)
            } else {
                (s.fixedAreaHeightMm / 25.4f) * ydpi
            }
            // Clamp to available surface while preserving aspect ratio
            if (rectW > surfaceW || rectH > surfaceH) {
                val fit = minOf(surfaceW / rectW, surfaceH / rectH)
                rectW *= fit
                rectH *= fit
            }
        } else {
            val scale = s.tabletAreaScale.coerceIn(0.3f, 1.0f)
            if (s.lockMonitorAspectRatio) {
                val aspect = targetMonitorAspect.coerceIn(0.25f, 4.0f)
                val maxW: Float
                val maxH: Float
                if (surfaceW / surfaceH > aspect) {
                    maxH = surfaceH
                    maxW = maxH * aspect
                } else {
                    maxW = surfaceW
                    maxH = maxW / aspect
                }
                rectW = maxW * scale
                rectH = maxH * scale
            } else {
                rectW = surfaceW * scale
                rectH = surfaceH * scale
            }
        }

        val cx = (rectW / 2f) + s.tabletAreaOffsetX.coerceIn(0f, 1f) * (surfaceW - rectW)
        val cy = (rectH / 2f) + s.tabletAreaOffsetY.coerceIn(0f, 1f) * (surfaceH - rectH)
        return RectF(cx - rectW / 2f, cy - rectH / 2f, cx + rectW / 2f, cy + rectH / 2f)
    }

    fun onRawPointerSample(sample: RawPointerSample) {
        if (!activeSurfaceActive) return
        val bounds = surfaceBoundsInWindow
        if (bounds.width() <= 1f || bounds.height() <= 1f) return

        // Block touches & hovers originating on floating UI overlays (bottom toolbar, clutch, etc.)
        when (sample.actionMasked) {
            MotionEvent.ACTION_DOWN -> {
                if (isPointInsideExcludedUi(sample.screenX, sample.screenY)) {
                    gestureBlockedByUi = true
                    return
                }
                gestureBlockedByUi = false
            }
            MotionEvent.ACTION_MOVE,
            MotionEvent.ACTION_POINTER_DOWN,
            MotionEvent.ACTION_POINTER_UP -> {
                if (gestureBlockedByUi) return
            }
            MotionEvent.ACTION_UP, MotionEvent.ACTION_CANCEL -> {
                if (gestureBlockedByUi) {
                    gestureBlockedByUi = false
                    return
                }
            }
            MotionEvent.ACTION_HOVER_ENTER, MotionEvent.ACTION_HOVER_MOVE -> {
                if (isPointInsideExcludedUi(sample.screenX, sample.screenY)) return
            }
        }

        val localX = sample.screenX - bounds.left
        val localY = sample.screenY - bounds.top
        if (localX < 0f || localY < 0f || localX > bounds.width() || localY > bounds.height()) {
            return
        }

        val isStylus = sample.toolType == MotionEvent.TOOL_TYPE_STYLUS ||
            sample.toolType == MotionEvent.TOOL_TYPE_ERASER
        val s = settings

        // Active stylus mode ignores accidental palm/finger touches
        if (s.inputMode == InputMode.ACTIVE_STYLUS && !isStylus) {
            return
        }

        // Report-rate pacing (always allow down/up/hover-exit transitions immediately!)
        val nowUs = SystemClock.elapsedRealtimeNanos() / 1000L
        val isTransition = sample.actionMasked != MotionEvent.ACTION_MOVE &&
            sample.actionMasked != MotionEvent.ACTION_HOVER_MOVE
        val minIntervalUs = (1_000_000L / s.reportRate.hz.coerceIn(30, 240))
        if (!isTransition && (nowUs - lastSentUs) < minIntervalUs) {
            return
        }
        lastSentUs = nowUs

        recordTelemetry(sample.pressure, sample.actionMasked == MotionEvent.ACTION_HOVER_MOVE)

        when (s.inputMode) {
            InputMode.TRACKPAD_MOUSE -> handleTrackpad(localX, localY, sample, nowUs)
            InputMode.OSU_GAMING_RAW -> handleOsuAbsolute(localX, localY, bounds, sample, nowUs)
            InputMode.ACTIVE_STYLUS, InputMode.PASSIVE_STYLUS ->
                handlePen(localX, localY, bounds, sample, isStylus, nowUs)
        }
    }

    private fun handleOsuAbsolute(
        localX: Float,
        localY: Float,
        bounds: RectF,
        sample: RawPointerSample,
        nowUs: Long
    ) {
        val area = computeActiveAreaRect(bounds.width(), bounds.height())
        val nx = ((localX - area.left) / area.width().coerceAtLeast(1f)).coerceIn(0f, 1f)
        val ny = ((localY - area.top) / area.height().coerceAtLeast(1f)).coerceIn(0f, 1f)

        val isDown = sample.actionMasked == MotionEvent.ACTION_DOWN ||
            sample.actionMasked == MotionEvent.ACTION_MOVE
        val barrel = (sample.buttonState and MotionEvent.BUTTON_STYLUS_PRIMARY) != 0
        val buttons = (if (isDown) 1 else 0) or (if (barrel) 2 else 0)

        grpcClient.sendAbsoluteMouse(
            AbsoluteMouseEvent.newBuilder()
                .setX(nx)
                .setY(ny)
                .setButtons(buttons)
                .setClientTimestampUs(nowUs)
                .build()
        )

        if (settings.canvasOverlayEnabled && isDown) {
            appendTrail(localX, localY, 0.7f, sample.actionMasked == MotionEvent.ACTION_DOWN)
        }
    }

    private fun handlePen(
        localX: Float,
        localY: Float,
        bounds: RectF,
        sample: RawPointerSample,
        isStylus: Boolean,
        nowUs: Long
    ) {
        val s = settings
        val area = computeActiveAreaRect(bounds.width(), bounds.height())
        val nx = ((localX - area.left) / area.width().coerceAtLeast(1f)).coerceIn(0f, 1f)
        val ny = ((localY - area.top) / area.height().coerceAtLeast(1f)).coerceIn(0f, 1f)

        val rawTouchContact = sample.actionMasked == MotionEvent.ACTION_DOWN ||
            sample.actionMasked == MotionEvent.ACTION_MOVE
        val inRange = sample.actionMasked != MotionEvent.ACTION_HOVER_EXIT &&
            sample.actionMasked != MotionEvent.ACTION_CANCEL

        var tipDown = rawTouchContact
        var pressure = if (s.pressureEnabled) {
            applyCurve(sample.pressure, s.pressureSensitivity)
        } else if (rawTouchContact) {
            1.0f
        } else {
            0.0f
        }

        // Simulated Hover for active pens without hardware hover
        if (s.inputMode == InputMode.ACTIVE_STYLUS && s.simulatedHoverEnabled && rawTouchContact) {
            if (!simHoverEngaged && sample.pressure >= s.simulatedHoverThreshold) {
                simHoverEngaged = true
            } else if (simHoverEngaged && sample.pressure < s.simulatedHoverThreshold * 0.75f) {
                simHoverEngaged = false
            }
            tipDown = simHoverEngaged
            if (!tipDown) pressure = 0f
        } else if (!rawTouchContact) {
            simHoverEngaged = false
        }

        // Passive mode Draw/Hover Clutch override
        if (s.inputMode == InputMode.PASSIVE_STYLUS && rawTouchContact) {
            tipDown = when (s.passiveClutchMode) {
                PassiveClutchMode.HOLD_TO_HOVER -> !clutchHeld
                PassiveClutchMode.HOLD_TO_DRAW -> clutchHeld
            }
            pressure = if (tipDown) 1.0f else 0.0f
        }

        // Raw hardware stylus buttons forwarded to PC Server for global / per-app remapping:
        // bit0=Primary Side, bit1=Secondary Side, bit2=Hardware Tail Eraser, bit3=Aux1, bit4=Aux2
        var buttonMask = auxStylusKeyMask
        if ((sample.buttonState and MotionEvent.BUTTON_STYLUS_PRIMARY) != 0) {
            buttonMask = buttonMask or (1 shl 0)
        }
        if ((sample.buttonState and MotionEvent.BUTTON_STYLUS_SECONDARY) != 0) {
            buttonMask = buttonMask or (1 shl 1)
        }
        if (sample.toolType == MotionEvent.TOOL_TYPE_ERASER) {
            buttonMask = buttonMask or (1 shl 2)
        }

        lastPenNx = nx
        lastPenNy = ny
        lastPenInRange = inRange
        lastPenTipDown = tipDown

        // Convert Android polar (tilt, orientation) -> Windows Cartesian (tiltX, tiltY) in degrees
        val tiltDeg = Math.toDegrees(sample.tiltRad.toDouble()).toFloat()
        val tiltX = (sin(sample.orientationRad.toDouble()) * tiltDeg).toFloat().coerceIn(-90f, 90f)
        val tiltY = (-cos(sample.orientationRad.toDouble()) * tiltDeg).toFloat().coerceIn(-90f, 90f)

        grpcClient.sendPen(
            PenEvent.newBuilder()
                .setX(nx)
                .setY(ny)
                .setPressure(if (tipDown) pressure else 0f)
                .setTiltX(if (isStylus) tiltX else 0f)
                .setTiltY(if (isStylus) tiltY else 0f)
                .setTwist(if (isStylus) lastStylusTwistDeg else 0f)
                .setInRange(inRange)
                .setTipDown(tipDown)
                .setBarrelButton((buttonMask and (1 shl 0)) != 0)
                .setEraser((buttonMask and (1 shl 2)) != 0)
                .setButtonMask(buttonMask)
                .setHasButtonMask(true)
                .setClientTimestampUs(nowUs)
                .build()
        )

        if (s.canvasOverlayEnabled && tipDown) {
            appendTrail(localX, localY, pressure.coerceAtLeast(0.2f), sample.actionMasked == MotionEvent.ACTION_DOWN)
        }
    }

    private fun handleTrackpad(localX: Float, localY: Float, sample: RawPointerSample, nowUs: Long) {
        when (sample.actionMasked) {
            MotionEvent.ACTION_DOWN -> {
                lastTrackpadX = localX
                lastTrackpadY = localY
                trackpadCursorRemX = 0f
                trackpadCursorRemY = 0f
                trackpadDownX = localX
                trackpadDownY = localY
                trackpadDownTimeMs = sample.eventTimeMs
                trackpadMoved = false
                trackpadMaxPointers = 1
                resetTwoFingerState()
            }
            MotionEvent.ACTION_POINTER_DOWN -> {
                trackpadMaxPointers = maxOf(trackpadMaxPointers, sample.pointerCount)
                resetTwoFingerState()
                if (sample.pointerCount >= 2 && !sample.secondScreenX.isNaN()) {
                    lastTwoFingerMidX = (sample.screenX + sample.secondScreenX) / 2f
                    lastTwoFingerMidY = (sample.screenY + sample.secondScreenY) / 2f
                    lastTwoFingerSpan = hypot(
                        sample.secondScreenX - sample.screenX,
                        sample.secondScreenY - sample.screenY
                    )
                }
                // Reset single-finger anchor so lifting one finger never jumps the cursor
                lastTrackpadX = Float.NaN
                lastTrackpadY = Float.NaN
                trackpadCursorRemX = 0f
                trackpadCursorRemY = 0f
            }
            MotionEvent.ACTION_MOVE -> {
                if (sample.pointerCount >= 2 && !sample.secondScreenX.isNaN()) {
                    trackpadMaxPointers = maxOf(trackpadMaxPointers, sample.pointerCount)
                    val midX = (sample.screenX + sample.secondScreenX) / 2f
                    val midY = (sample.screenY + sample.secondScreenY) / 2f
                    val span = hypot(
                        sample.secondScreenX - sample.screenX,
                        sample.secondScreenY - sample.screenY
                    )
                    if (lastTwoFingerMidX.isNaN()) {
                        lastTwoFingerMidX = midX
                        lastTwoFingerMidY = midY
                        lastTwoFingerSpan = span
                        return
                    }

                    val mdx = midX - lastTwoFingerMidX
                    val mdy = midY - lastTwoFingerMidY
                    val dSpan = span - lastTwoFingerSpan
                    lastTwoFingerMidX = midX
                    lastTwoFingerMidY = midY
                    lastTwoFingerSpan = span

                    twoFingerCumDx += mdx
                    twoFingerCumDy += mdy
                    twoFingerCumDSpan += dSpan

                    val totalMove = hypot(twoFingerCumDx, twoFingerCumDy)
                    if (totalMove > 8f || abs(twoFingerCumDSpan) > 10f) {
                        trackpadMoved = true
                    }

                    // Decide gesture mode once finger movement exceeds deadzone;
                    // lock vertical/horizontal axis to prevent diagonal drift on straight swipes.
                    if (twoFingerMode == TwoFingerGestureMode.UNDECIDED) {
                        if (abs(twoFingerCumDSpan) >= 28f && abs(twoFingerCumDSpan) > totalMove * 1.25f) {
                            twoFingerMode = TwoFingerGestureMode.ZOOM
                            zoomAccum = twoFingerCumDSpan
                        } else if (totalMove >= 18f) {
                            val ax = abs(twoFingerCumDx)
                            val ay = abs(twoFingerCumDy)
                            twoFingerMode = when {
                                ay >= ax * 1.35f -> TwoFingerGestureMode.SCROLL_VERTICAL
                                ax >= ay * 1.35f -> TwoFingerGestureMode.SCROLL_HORIZONTAL
                                else -> TwoFingerGestureMode.SCROLL_FREE
                            }
                            when (twoFingerMode) {
                                TwoFingerGestureMode.SCROLL_VERTICAL -> {
                                    scrollAccumX = 0f
                                    scrollAccumY = twoFingerCumDy
                                }
                                TwoFingerGestureMode.SCROLL_HORIZONTAL -> {
                                    scrollAccumX = twoFingerCumDx
                                    scrollAccumY = 0f
                                }
                                else -> {
                                    scrollAccumX = twoFingerCumDx
                                    scrollAccumY = twoFingerCumDy
                                }
                            }
                        }
                    } else {
                        when (twoFingerMode) {
                            TwoFingerGestureMode.ZOOM -> zoomAccum += dSpan
                            TwoFingerGestureMode.SCROLL_VERTICAL -> scrollAccumY += mdy
                            TwoFingerGestureMode.SCROLL_HORIZONTAL -> scrollAccumX += mdx
                            TwoFingerGestureMode.SCROLL_FREE -> {
                                scrollAccumX += mdx
                                scrollAccumY += mdy
                            }
                            TwoFingerGestureMode.UNDECIDED -> Unit
                        }
                    }

                    if (twoFingerMode == TwoFingerGestureMode.ZOOM) {
                        if (abs(zoomAccum) >= 12f) {
                            sendGestureZoom(zoomAccum / 60f)
                            zoomAccum = 0f
                        }
                    } else if (twoFingerMode != TwoFingerGestureMode.UNDECIDED) {
                        // Win32 sign convention:
                        //   MOUSEEVENTF_WHEEL (+): scrolls UP (content follows finger DOWN -> natural = +1)
                        //   MOUSEEVENTF_HWHEEL (+): scrolls RIGHT (content moves LEFT -> natural = -1)
                        val vSign = if (settings.trackpadInvertVerticalScroll) -1f else 1f
                        val hSign = if (settings.trackpadInvertHorizontalScroll) 1f else -1f

                        val emitX = if (abs(scrollAccumX) >= 3f) scrollAccumX else 0f
                        val emitY = if (abs(scrollAccumY) >= 3f) scrollAccumY else 0f
                        if (emitX != 0f || emitY != 0f) {
                            sendGestureScroll((emitX / 36f) * hSign, (emitY / 36f) * vSign)
                            if (emitX != 0f) scrollAccumX = 0f
                            if (emitY != 0f) scrollAccumY = 0f
                        }
                    }
                } else if (sample.pointerCount == 1 && trackpadMaxPointers <= 1) {
                    if (!lastTrackpadX.isNaN()) {
                        if (!trackpadMoved && !trackpadDownX.isNaN() &&
                            hypot(localX - trackpadDownX, localY - trackpadDownY) > 14f
                        ) {
                            trackpadMoved = true
                        }
                        trackpadCursorRemX += (localX - lastTrackpadX) * 1.4f
                        trackpadCursorRemY += (localY - lastTrackpadY) * 1.4f
                        val dx = trackpadCursorRemX.roundToInt()
                        val dy = trackpadCursorRemY.roundToInt()
                        trackpadCursorRemX -= dx
                        trackpadCursorRemY -= dy
                        if (dx != 0 || dy != 0) {
                            // Pure relative cursor move with buttons = 0 (never holds left click)
                            grpcClient.sendMouse(
                                MouseEvent.newBuilder()
                                    .setDx(dx)
                                    .setDy(dy)
                                    .setButtons(0)
                                    .setClientTimestampUs(nowUs)
                                    .build()
                            )
                        }
                    }
                    lastTrackpadX = localX
                    lastTrackpadY = localY
                }
            }
            MotionEvent.ACTION_POINTER_UP -> {
                resetTwoFingerState()
                lastTrackpadX = Float.NaN
                lastTrackpadY = Float.NaN
                trackpadCursorRemX = 0f
                trackpadCursorRemY = 0f
            }
            MotionEvent.ACTION_UP -> {
                val duration = sample.eventTimeMs - trackpadDownTimeMs
                if (!trackpadMoved && duration in 0L..260L) {
                    if (trackpadMaxPointers == 1) {
                        sendMouseClick(right = false)
                    } else if (trackpadMaxPointers == 2) {
                        sendMouseClick(right = true)
                    }
                }
                resetTrackpadState()
            }
            MotionEvent.ACTION_CANCEL -> {
                resetTrackpadState()
            }
        }
    }

    fun sendGestureScroll(deltaX: Float, deltaY: Float) {
        grpcClient.sendTouch(
            TouchEvent.newBuilder()
                .setGesture(TouchGestureKind.TOUCH_GESTURE_SCROLL)
                .setDeltaX(deltaX)
                .setDeltaY(deltaY)
                .setClientTimestampUs(SystemClock.elapsedRealtimeNanos() / 1000L)
                .build()
        )
    }

    fun sendGestureZoom(scaleDelta: Float) {
        grpcClient.sendTouch(
            TouchEvent.newBuilder()
                .setGesture(TouchGestureKind.TOUCH_GESTURE_ZOOM)
                .setScaleDelta(scaleDelta)
                .setClientTimestampUs(SystemClock.elapsedRealtimeNanos() / 1000L)
                .build()
        )
    }

    fun sendMouseClick(right: Boolean = false) {
        val mask = if (right) 2 else 1
        val ts = SystemClock.elapsedRealtimeNanos() / 1000L
        grpcClient.sendMouse(MouseEvent.newBuilder().setButtons(mask).setClientTimestampUs(ts).build())
        grpcClient.sendMouse(MouseEvent.newBuilder().setButtons(0).setClientTimestampUs(ts + 5000).build())
    }

    /** HID 6KRO hold/release shortcut support. */
    fun setShortcutPressed(modifiers: Int, hidKeys: List<Int>, pressed: Boolean) {
        if (pressed) {
            if (modifiers != 0) heldModifiers.add(modifiers)
            hidKeys.forEach { if (heldHidKeys.size < 6) heldHidKeys.add(it) }
        } else {
            if (modifiers != 0) heldModifiers.remove(modifiers)
            hidKeys.forEach { heldHidKeys.remove(it) }
        }
        val combinedMod = heldModifiers.fold(0) { acc, m -> acc or m }
        grpcClient.sendKeyboard(
            KeyboardEvent.newBuilder()
                .setModifiers(combinedMod)
                .addAllHidKeyCodes(heldHidKeys.take(6))
                .setClientTimestampUs(SystemClock.elapsedRealtimeNanos() / 1000L)
                .build()
        )
    }

    fun triggerShortcutTap(modifiers: Int, hidKeys: List<Int>) {
        val ts = SystemClock.elapsedRealtimeNanos() / 1000L
        grpcClient.sendKeyboard(
            KeyboardEvent.newBuilder()
                .setModifiers(modifiers)
                .addAllHidKeyCodes(hidKeys.take(6))
                .setClientTimestampUs(ts)
                .build()
        )
        grpcClient.sendKeyboard(
            KeyboardEvent.newBuilder()
                .setModifiers(0)
                .setClientTimestampUs(ts + 5000)
                .build()
        )
    }

    fun clearTrails() {
        _trailPoints.value = emptyList()
    }

    private fun appendTrail(x: Float, y: Float, pressure: Float, start: Boolean) {
        val now = SystemClock.uptimeMillis()
        val cutoff = now - settings.canvasOverlayFadeoutMs
        val current = _trailPoints.value.filter { it.timestampMs >= cutoff }.takeLast(320)
        _trailPoints.value = current + TrailPoint(x, y, pressure, now, start)
    }

    private fun applyCurve(raw: Float, sensitivity: Float): Float {
        val p = raw.coerceIn(0f, 1f)
        if (p <= 0f) return 0f
        return p.pow(1f / sensitivity.coerceIn(0.5f, 3.0f)).coerceIn(0f, 1f)
    }

    private fun recordTelemetry(pressure: Float, hovering: Boolean) {
        val nowNs = SystemClock.elapsedRealtimeNanos()
        if (lastSampleTimeNs > 0L) {
            val dtMs = (nowNs - lastSampleTimeNs) / 1_000_000f
            if (dtMs in 0.5f..250f) {
                if (intervalWindow.size >= 120) intervalWindow.removeFirst()
                intervalWindow.addLast(dtMs)
            }
        }
        lastSampleTimeNs = nowNs

        val nowMs = SystemClock.uptimeMillis()
        if (nowMs - lastStatsPublishMs >= 150L) {
            lastStatsPublishMs = nowMs
            val sorted = intervalWindow.sorted()
            val p50 = if (sorted.isNotEmpty()) sorted[sorted.size / 2] else 0f
            val hz = if (p50 > 0.1f) 1000f / p50 else 0f
            val activeBanner = if (lastStylusEventLabel != null && (nowMs - lastStylusEventMs) < 2000L) {
                lastStylusEventLabel
            } else {
                null
            }
            _stats.value = LocalInputStats(
                measuredHz = hz,
                p50IntervalMs = p50,
                activePressure = pressure,
                isHovering = hovering,
                lastStylusEvent = activeBanner
            )
        }
    }
}
