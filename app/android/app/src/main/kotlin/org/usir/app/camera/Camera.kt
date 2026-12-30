// SPDX-License-Identifier: AGPL-3.0-only

package org.usir.app.camera

import android.annotation.SuppressLint
import android.content.Context
import android.graphics.ImageFormat
import android.graphics.SurfaceTexture
import android.hardware.camera2.CameraCaptureSession
import android.hardware.camera2.CameraCharacteristics
import android.hardware.camera2.CameraDevice
import android.hardware.camera2.CameraManager
import android.hardware.camera2.CameraMetadata
import android.hardware.camera2.CaptureRequest
import android.hardware.camera2.TotalCaptureResult
import android.hardware.display.DisplayManager
import android.media.ImageReader
import android.os.Handler
import android.os.HandlerThread
import android.os.Looper
import android.util.Log
import android.util.Size
import android.view.Display
import android.view.Surface
import io.flutter.view.TextureRegistry
import java.util.concurrent.Executors
import java.util.concurrent.atomic.AtomicBoolean

/**
 * The camera on the back of the phone, on from when this is made until [close]: the page shows
 * what it sees, and [tell] gets the codes in there, on the main thread like everything that Dart
 * gets (app/lib/platform/phone_camera.dart).
 */
internal class Camera(
    private val context: Context,
    textures: TextureRegistry,
    private val tell: (Map<String, Any>) -> Unit,
) : CameraDevice.StateCallback(),
    DisplayManager.DisplayListener {
    private val displays = context.getSystemService(Context.DISPLAY_SERVICE) as DisplayManager

    /** What the page shows. */
    private val picture = textures.createSurfaceProducer()

    /** Whether somebody wants the codes. */
    @Volatile var isLooking = true

    @Volatile private var isClosed = false

    /** From here on only for [cameraThread]. */
    private lateinit var size: Size
    private var sensorTurns = 0
    private var isOpening = false
    private var isReleased = false
    private var device: CameraDevice? = null
    private var frames: ImageReader? = null

    /** What Dart knows about [picture]. */
    private var shownTurns: Int? = null

    private val codes = QrCodes()
    private val isReading = AtomicBoolean()

    /** The picture that [codes] reads. While [isReading] it stays as it is. */
    private var bytes = ByteArray(0)

    init {
        displays.registerDisplayListener(this, cameraThread)
        cameraThread.post { open(FIRST_PAUSE) }
    }

    /** Turns it off. Nothing is told after this. On the main thread. */
    fun close() {
        isClosed = true
        displays.unregisterDisplayListener(this)
        cameraThread.post {
            // Otherwise onOpened() is still to come.
            if (!isOpening) release()
        }
    }

    /**
     * The user has let the app use it. Without a camera this looks again after [pause]
     * milliseconds, and then after twice as long.
     */
    @SuppressLint("MissingPermission")
    private fun open(pause: Long) {
        if (isClosed) return
        val cameras = context.getSystemService(Context.CAMERA_SERVICE) as CameraManager
        attempt {
            val id = onTheBack(cameras)
            if (id == null) {
                // The phone says that it has one (CameraChannel). There is none for a second or two
                // after the part of the system that runs it has crashed.
                if (pause > LAST_PAUSE) return fail("missing")
                cameraThread.postDelayed({ open(2 * pause) }, pause)
                return
            }
            val about = ask { cameras.getCameraCharacteristics(id) }
            size = sizeFor(about)
            sensorTurns = (about[CameraCharacteristics.SENSOR_ORIENTATION] ?: 0) / 90
            isOpening = true
            ask { cameras.openCamera(id, this, cameraThread) }
        }
    }

    /**
     * Does [work] with the camera, which can go at any moment: another app gets it, the owner of
     * the phone does not let anybody use it, or the page that shows it is closed. The system has a
     * different exception for each, and some phones have their own: with an old camera Android 9
     * throws a bare RuntimeException while "Do Not Disturb" is on.
     */
    private inline fun attempt(work: () -> Unit) {
        try {
            work()
        } catch (e: SecurityException) {
            fail("notAllowed")
        } catch (e: Exception) {
            Log.w(TAG, "the camera cannot be used", e)
            fail("busy")
        }
    }

    override fun onOpened(camera: CameraDevice) {
        isOpening = false
        device = camera
        if (isClosed) release() else start(camera)
    }

    /** An app that is more important wants it. */
    override fun onDisconnected(camera: CameraDevice) = lost(camera)

    override fun onError(
        camera: CameraDevice,
        error: Int,
    ) = lost(camera)

    private fun lost(camera: CameraDevice) {
        device = camera
        fail("busy")
    }

    private fun start(camera: CameraDevice) {
        val frames = ImageReader.newInstance(size.width, size.height, ImageFormat.YUV_420_888, 2)
        this.frames = frames
        frames.setOnImageAvailableListener(::look, cameraThread)
        picture.setSize(size.width, size.height)
        val targets = listOf(picture.surface, frames.surface)
        val session =
            object : CameraCaptureSession.StateCallback() {
                override fun onConfigured(session: CameraCaptureSession) = run(session, targets)

                override fun onConfigureFailed(session: CameraCaptureSession) = fail("busy")
            }
        attempt {
            // Its successor is only there from Android 9 on.
            @Suppress("DEPRECATION")
            camera.createCaptureSession(targets, session, cameraThread)
        }
    }

    private fun run(
        session: CameraCaptureSession,
        targets: List<Surface>,
    ) {
        if (isClosed) return
        val seen =
            object : CameraCaptureSession.CaptureCallback() {
                override fun onCaptureCompleted(
                    session: CameraCaptureSession,
                    request: CaptureRequest,
                    result: TotalCaptureResult,
                ) {
                    if (shownTurns == null) show()
                }
            }
        attempt {
            // Such a request keeps the picture in focus by itself.
            val request = session.device.createCaptureRequest(CameraDevice.TEMPLATE_PREVIEW)
            targets.forEach(request::addTarget)
            session.setRepeatingRequest(request.build(), seen, cameraThread)
        }
    }

    /** Tells Dart how to show the picture: once it is there, and again when the phone is turned. */
    private fun show() {
        val screenTurns = displays.getDisplay(Display.DEFAULT_DISPLAY).rotation
        val turns = (sensorTurns - screenTurns + 4) % 4
        if (turns == shownTurns) return
        shownTurns = turns
        say(
            mapOf(
                "what" to "picture",
                "texture" to picture.id(),
                "width" to size.width,
                "height" to size.height,
                "turns" to turns,
                // Some of what Flutter draws on turns the picture as the camera wants it, for a
                // phone that is held upright.
                "drawnTurns" to if (picture.handlesCropAndRotation()) (4 - screenTurns) % 4 else turns,
            ),
        )
    }

    override fun onDisplayChanged(displayId: Int) {
        if (shownTurns != null && !isClosed) show()
    }

    override fun onDisplayAdded(displayId: Int) = Unit

    override fun onDisplayRemoved(displayId: Int) = Unit

    /** Reads the newest picture, unless the one before still takes: the camera does not wait. */
    private fun look(frames: ImageReader) {
        val frame = frames.acquireLatestImage() ?: return
        val brightness =
            frame.use {
                if (!isLooking || isClosed || !isReading.compareAndSet(false, true)) return
                val plane = it.planes[0]
                val length = plane.rowStride * it.height
                if (bytes.size != length) bytes = ByteArray(length)
                // The last line can be shorter than the others.
                plane.buffer.get(bytes, 0, minOf(plane.buffer.remaining(), length))
                Brightness(bytes, plane.rowStride, it.width, it.height)
            }
        readerThread.execute {
            try {
                for (code in codes.read(brightness)) {
                    say(mapOf("what" to "code", "text" to code.text, "x" to code.x, "y" to code.y))
                }
            } finally {
                isReading.set(false)
            }
        }
    }

    private fun fail(state: String) {
        isOpening = false
        if (isReleased) return
        say(mapOf("what" to state))
        release()
    }

    private fun release() {
        if (isReleased) return
        isReleased = true
        // This ends the session, too.
        device?.close()
        frames?.close()
        main.post {
            // Flutter wants to have been asked for it.
            picture.surface
            picture.release()
        }
    }

    private fun say(event: Map<String, Any>) {
        main.post { if (!isClosed) tell(event) }
    }

    private companion object {
        const val TAG = "usir-camera"

        /** What opening it and its pictures take is not for the main thread. */
        val cameraThread = Handler(HandlerThread("usir-camera").apply { start() }.looper)
        val readerThread = Executors.newSingleThreadExecutor()
        val main = Handler(Looper.getMainLooper())

        const val MOST_POINTS = 1920 * 1080

        /** It looks six times for a camera, within about three seconds. */
        const val FIRST_PAUSE = 100L
        const val LAST_PAUSE = 1600L

        fun onTheBack(cameras: CameraManager): String? =
            cameras.cameraIdList.firstOrNull {
                ask { cameras.getCameraCharacteristics(it) }[CameraCharacteristics.LENS_FACING] ==
                    CameraMetadata.LENS_FACING_BACK
            }

        /**
         * What the [CameraManager] says to [question]. For each one Android 16 goes through the
         * tasks of the app, and gives up when one of them has just ended: that of the link which
         * brought the user back to the page (LinkActivity). When it is asked again, that task is
         * not in the list any more.
         */
        inline fun <T> ask(question: () -> T): T {
            repeat(4) {
                try {
                    return question()
                } catch (e: IllegalArgumentException) {
                    Log.i(TAG, "the camera is asked again", e)
                }
            }
            return question()
        }

        /** The largest that every camera can show and hand over at once. */
        fun sizeFor(about: CameraCharacteristics): Size {
            val sizes = about[CameraCharacteristics.SCALER_STREAM_CONFIGURATION_MAP]!!
            val shown = sizes.getOutputSizes(SurfaceTexture::class.java).toSet()
            return sizes
                .getOutputSizes(ImageFormat.YUV_420_888)
                .filter { it in shown && it.width * it.height <= MOST_POINTS }
                .maxBy { it.width * it.height }
        }
    }
}
