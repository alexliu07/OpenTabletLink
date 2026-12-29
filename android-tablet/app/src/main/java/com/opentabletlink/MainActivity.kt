package com.opentabletlink

import android.content.pm.ActivityInfo
import android.os.Bundle
import android.view.InputDevice
import android.view.KeyEvent
import android.view.MotionEvent
import android.view.WindowManager
import androidx.activity.ComponentActivity
import androidx.activity.compose.BackHandler
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.viewModels
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.ui.platform.LocalConfiguration
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
import com.opentabletlink.data.OrientationLockMode
import com.opentabletlink.i18n.LocalStrings
import com.opentabletlink.i18n.stringsFor
import com.opentabletlink.input.RawPointerSample
import com.opentabletlink.input.XiaomiPencilBridge
import com.opentabletlink.ui.AppScreen
import com.opentabletlink.ui.TabletViewModel
import com.opentabletlink.ui.connect.ConnectScreen
import com.opentabletlink.ui.settings.SettingsScreen
import com.opentabletlink.ui.tablet.TabletCanvasScreen
import com.opentabletlink.ui.theme.OpenTabletLinkTheme

class MainActivity : ComponentActivity() {

    private val viewModel: TabletViewModel by viewModels()
    private val reusableCoords = MotionEvent.PointerCoords()
    private lateinit var xiaomiPencilBridge: XiaomiPencilBridge

    override fun onResume() {
        super.onResume()
        if (::xiaomiPencilBridge.isInitialized) {
            xiaomiPencilBridge.start()
        }
        viewModel.onAppResumed()
    }

    override fun onPause() {
        super.onPause()
        if (::xiaomiPencilBridge.isInitialized) {
            xiaomiPencilBridge.stop()
        }
        viewModel.onAppPaused()
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        xiaomiPencilBridge = XiaomiPencilBridge(applicationContext)

        setContent {
            OpenTabletLinkTheme {
                val screen by viewModel.screen.collectAsState()
                val settings by viewModel.settings.collectAsState()
                val focusMode by viewModel.focusMode.collectAsState()

                LaunchedEffect(settings.keepScreenOn, screen) {
                    if (settings.keepScreenOn && screen == AppScreen.TABLET) {
                        window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
                    } else {
                        window.clearFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
                    }
                }

                LaunchedEffect(settings.orientationLock) {
                    requestedOrientation = when (settings.orientationLock) {
                        OrientationLockMode.LANDSCAPE -> ActivityInfo.SCREEN_ORIENTATION_LANDSCAPE
                        OrientationLockMode.REVERSE_LANDSCAPE -> ActivityInfo.SCREEN_ORIENTATION_REVERSE_LANDSCAPE
                        OrientationLockMode.PORTRAIT -> ActivityInfo.SCREEN_ORIENTATION_PORTRAIT
                        OrientationLockMode.AUTO -> ActivityInfo.SCREEN_ORIENTATION_UNSPECIFIED
                    }
                }

                LaunchedEffect(focusMode) {
                    val controller = WindowCompat.getInsetsController(window, window.decorView)
                    if (focusMode) {
                        controller.systemBarsBehavior =
                            WindowInsetsControllerCompat.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
                        controller.hide(WindowInsetsCompat.Type.systemBars())
                    } else {
                        controller.show(WindowInsetsCompat.Type.systemBars())
                    }
                }

                BackHandler(enabled = screen != AppScreen.CONNECT) {
                    when (screen) {
                        AppScreen.SETTINGS -> viewModel.navigateBackFromSettings()
                        AppScreen.TABLET -> {
                            if (focusMode) {
                                viewModel.setFocusMode(false)
                            } else {
                                viewModel.navigateTo(AppScreen.CONNECT)
                            }
                        }
                        AppScreen.CONNECT -> Unit
                    }
                }

                val strings = stringsFor(settings.language, LocalConfiguration.current)
                CompositionLocalProvider(LocalStrings provides strings) {
                    when (screen) {
                        AppScreen.CONNECT -> ConnectScreen(viewModel)
                        AppScreen.TABLET -> TabletCanvasScreen(viewModel)
                        AppScreen.SETTINGS -> SettingsScreen(viewModel)
                    }
                }
            }
        }
    }

    /**
     * Intercepts hardware / Bluetooth stylus key events (Xiaomi Focus Pen Pro TouchFilm 194..197,
     * Android 14+ KEYCODE_STYLUS_BUTTON_*, and stylus-sourced function keys) and forwards them
     * as raw button slots to PC Server.
     */
    override fun dispatchKeyEvent(event: KeyEvent): Boolean {
        if (viewModel.inputEngine.activeSurfaceActive &&
            (event.action == KeyEvent.ACTION_DOWN || event.action == KeyEvent.ACTION_UP)
        ) {
            val isDown = event.action == KeyEvent.ACTION_DOWN
            val isStylusSource = (event.source and InputDevice.SOURCE_STYLUS) == InputDevice.SOURCE_STYLUS ||
                (event.source and InputDevice.SOURCE_BLUETOOTH_STYLUS) == InputDevice.SOURCE_BLUETOOTH_STYLUS

            // Momentary pulse gestures (Double-Tap, Slide Up, Slide Down) fire cleanly on ACTION_DOWN
            when (event.keyCode) {
                XiaomiPencilBridge.KEYCODE_XIAOMI_DOUBLE_TAP -> {
                    if (isDown && event.repeatCount == 0) {
                        viewModel.inputEngine.pulseStylusHardwareKey(1 shl 3, "Double-Tap")
                    }
                    return true
                }
                XiaomiPencilBridge.KEYCODE_XIAOMI_SLIDE_UP -> {
                    if (isDown && event.repeatCount == 0) {
                        viewModel.inputEngine.pulseStylusHardwareKey(1 shl 5, "Slide Up")
                    }
                    return true
                }
                XiaomiPencilBridge.KEYCODE_XIAOMI_SLIDE_DOWN -> {
                    if (isDown && event.repeatCount == 0) {
                        viewModel.inputEngine.pulseStylusHardwareKey(1 shl 6, "Slide Down")
                    }
                    return true
                }
                311 -> { // KEYCODE_STYLUS_BUTTON_TAIL
                    if (isDown && event.repeatCount == 0) {
                        viewModel.inputEngine.pulseStylusHardwareKey(1 shl 3, "Tail")
                    }
                    return true
                }
                KeyEvent.KEYCODE_PAGE_UP -> if (isStylusSource) {
                    if (isDown && event.repeatCount == 0) {
                        viewModel.inputEngine.pulseStylusHardwareKey(1 shl 5, "Slide Up")
                    }
                    return true
                }
                KeyEvent.KEYCODE_PAGE_DOWN -> if (isStylusSource) {
                    if (isDown && event.repeatCount == 0) {
                        viewModel.inputEngine.pulseStylusHardwareKey(1 shl 6, "Slide Down")
                    }
                    return true
                }
            }

            // Hold-capable buttons (Side 1, Side 2, Xiaomi Focus Pen Pro Pinch 194, Tertiary 310)
            val holdSlot: Pair<Int, String>? = when (event.keyCode) {
                308 -> (1 shl 0) to "Side 1"
                309 -> (1 shl 1) to "Side 2"
                XiaomiPencilBridge.KEYCODE_XIAOMI_PINCH -> (1 shl 4) to "Pinch"
                310 -> (1 shl 4) to "Pinch"
                else -> null
            }
            if (holdSlot != null) {
                if (event.repeatCount == 0) {
                    viewModel.inputEngine.onStylusHardwareKey(
                        slotBit = holdSlot.first,
                        pressed = isDown,
                        debugLabel = holdSlot.second
                    )
                }
                return true
            }
        }
        return super.dispatchKeyEvent(event)
    }

    /**
     * Native MotionEvent interception with:
     * 1. Samsung S Pen / OEM vendor action normalization (`212/0xd4` -> ACTION_UP, `213/0xd5` -> ACTION_DOWN)
     * 2. High-rate MotionEvent history unbatching (`getHistorySize()`) so 120Hz/240Hz stylus samples
     *    are never lost to Android's VSync batching!
     */
    override fun dispatchTouchEvent(ev: MotionEvent?): Boolean {
        if (ev != null && viewModel.inputEngine.activeSurfaceActive) {
            if (ev.source == XiaomiPencilBridge.XIAOMI_POSTURE_SOURCE &&
                ev.actionMasked == MotionEvent.ACTION_MOVE
            ) {
                viewModel.inputEngine.onStylusTwist(ev.getAxisValue(XiaomiPencilBridge.XIAOMI_POSTURE_AXIS))
                return true
            }
            dispatchUnbatchedSamples(ev)
        }
        return super.dispatchTouchEvent(ev)
    }

    /** Captures stylus hover, hover side-button clicks, and Xiaomi Focus Pen Pro barrel roll. */
    override fun dispatchGenericMotionEvent(ev: MotionEvent?): Boolean {
        if (ev != null && viewModel.inputEngine.activeSurfaceActive) {
            if (ev.source == XiaomiPencilBridge.XIAOMI_POSTURE_SOURCE &&
                ev.actionMasked == MotionEvent.ACTION_MOVE
            ) {
                viewModel.inputEngine.onStylusTwist(ev.getAxisValue(XiaomiPencilBridge.XIAOMI_POSTURE_AXIS))
                return true
            }
            val action = ev.actionMasked
            if (action == MotionEvent.ACTION_HOVER_MOVE ||
                action == MotionEvent.ACTION_HOVER_ENTER ||
                action == MotionEvent.ACTION_HOVER_EXIT ||
                action == MotionEvent.ACTION_BUTTON_PRESS ||
                action == MotionEvent.ACTION_BUTTON_RELEASE
            ) {
                dispatchUnbatchedSamples(ev)
            }
        }
        return super.dispatchGenericMotionEvent(ev)
    }

    private fun dispatchUnbatchedSamples(ev: MotionEvent) {
        if (ev.pointerCount <= 0) return
        val ptrCount = ev.pointerCount

        // Normalize Samsung S Pen vendor actions: 212 (0xd4) = PEN_UP, 213 (0xd5) = PEN_DOWN
        val normalizedAction = when (val raw = ev.actionMasked) {
            212 -> MotionEvent.ACTION_UP
            213 -> MotionEvent.ACTION_DOWN
            else -> raw
        }

        // Always read pointer 0 as primary & pointer 1 as secondary for multi-touch events
        // so ACTION_POINTER_DOWN / MOVE / POINTER_UP share consistent pointer coordinates.
        val pointerIndex = if (normalizedAction == MotionEvent.ACTION_MOVE ||
            normalizedAction == MotionEvent.ACTION_POINTER_DOWN ||
            normalizedAction == MotionEvent.ACTION_POINTER_UP
        ) {
            0
        } else {
            ev.actionIndex.coerceIn(0, ptrCount - 1)
        }
        val toolType = ev.getToolType(pointerIndex)

        // Unbatch all historical coordinates on ACTION_MOVE / ACTION_HOVER_MOVE for true 240 Hz input
        if ((normalizedAction == MotionEvent.ACTION_MOVE || normalizedAction == MotionEvent.ACTION_HOVER_MOVE) &&
            ev.historySize > 0
        ) {
            val histCount = ev.historySize
            for (h in 0 until histCount) {
                ev.getHistoricalPointerCoords(pointerIndex, h, reusableCoords)
                val sx = if (ptrCount >= 2) ev.getHistoricalX(1, h) else Float.NaN
                val sy = if (ptrCount >= 2) ev.getHistoricalY(1, h) else Float.NaN
                viewModel.inputEngine.onRawPointerSample(
                    RawPointerSample(
                        screenX = reusableCoords.x,
                        screenY = reusableCoords.y,
                        pressure = reusableCoords.pressure,
                        tiltRad = reusableCoords.getAxisValue(MotionEvent.AXIS_TILT),
                        orientationRad = reusableCoords.orientation,
                        actionMasked = normalizedAction,
                        toolType = toolType,
                        buttonState = ev.buttonState,
                        eventTimeMs = ev.getHistoricalEventTime(h),
                        pointerCount = ptrCount,
                        secondScreenX = sx,
                        secondScreenY = sy
                    )
                )
            }
        }

        // Emit latest sample
        ev.getPointerCoords(pointerIndex, reusableCoords)
        val sx = if (ptrCount >= 2) ev.getX(1) else Float.NaN
        val sy = if (ptrCount >= 2) ev.getY(1) else Float.NaN
        viewModel.inputEngine.onRawPointerSample(
            RawPointerSample(
                screenX = reusableCoords.x,
                screenY = reusableCoords.y,
                pressure = reusableCoords.pressure,
                tiltRad = reusableCoords.getAxisValue(MotionEvent.AXIS_TILT),
                orientationRad = reusableCoords.orientation,
                actionMasked = normalizedAction,
                toolType = toolType,
                buttonState = ev.buttonState,
                eventTimeMs = ev.eventTime,
                pointerCount = ptrCount,
                secondScreenX = sx,
                secondScreenY = sy
            )
        )
    }
}
