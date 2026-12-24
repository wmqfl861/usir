// SPDX-License-Identifier: AGPL-3.0-only

package org.usir.app.voice

import android.Manifest
import android.app.Activity
import android.content.pm.PackageManager
import android.os.Handler
import android.os.Looper
import io.flutter.plugin.common.BinaryMessenger
import io.flutter.plugin.common.EventChannel
import io.flutter.plugin.common.MethodCall
import io.flutter.plugin.common.MethodChannel
import java.io.File

/**
 * The microphone and the loudspeaker for voice messages; the Dart half is
 * app/lib/platform/phone_voice.dart. It gives a number to each voice message that it records or
 * plays, and hears about it with that number.
 */
internal class VoiceChannel(
    private val activity: Activity,
    messenger: BinaryMessenger,
) : MethodChannel.MethodCallHandler,
    EventChannel.StreamHandler {
    private val context = activity.applicationContext
    private val main = Handler(Looper.getMainLooper())
    private var events: EventChannel.EventSink? = null
    private var asking: MethodChannel.Result? = null

    /** From here on only for [voiceThread]. */
    private val quiet = Quiet(context)
    private val voices = mutableMapOf<Int, Voice>()

    init {
        MethodChannel(messenger, "org.usir.app/voice").setMethodCallHandler(this)
        EventChannel(messenger, "org.usir.app/voice/events").setStreamHandler(this)
    }

    override fun onListen(
        arguments: Any?,
        events: EventChannel.EventSink,
    ) {
        this.events = events
    }

    /** Dart is no longer there. */
    override fun onCancel(arguments: Any?) {
        events = null
        voiceThread.post {
            voices.values.forEach(Voice::close)
            voices.clear()
        }
    }

    fun onRequestPermissionsResult(requestCode: Int) {
        if (requestCode != ALLOW) return
        asking?.success(access())
        asking = null
    }

    override fun onMethodCall(
        call: MethodCall,
        result: MethodChannel.Result,
    ) {
        when (call.method) {
            "askForMicrophone" -> ask(result)
            "record" ->
                make(call, result) { VoiceRecorder(context, quiet, File(call.argument<String>("to")!!), it) }
            "stop" ->
                answer(result) {
                    val recorder = voices.remove(call.arguments) as? VoiceRecorder
                    recorder?.stop() ?: throw VoiceFailure("USIR_APP_FILE_NOT_WRITTEN")
                }
            "open" -> {
                val sound = call.argument<ByteArray>("sound")!!
                make(call, result) { VoicePlayer(context, quiet, sound, call.argument<Boolean>("plays")!!, it) }
            }
            "play" -> answer(result) { player(call)?.play() }
            "pause" -> answer(result) { player(call)?.pause() }
            "close" -> answer(result) { voices.remove(call.arguments)?.close() }
            else -> result.notImplemented()
        }
    }

    private fun player(call: MethodCall) = voices[call.arguments] as? VoicePlayer

    /** What it is given tells Dart about the new voice. */
    private fun make(
        call: MethodCall,
        result: MethodChannel.Result,
        make: (tell: (Map<String, Any?>) -> Unit) -> Voice,
    ) = answer(result) {
        val id = call.argument<Int>("id")!!
        voices[id] = make { event -> main.post { events?.success(event + ("id" to id)) } }
        null
    }

    /** Does [work] on [voiceThread]. A number that it gives is for Dart. */
    private fun answer(
        result: MethodChannel.Result,
        work: () -> Any?,
    ) {
        voiceThread.post {
            try {
                val number = work() as? Int
                main.post { result.success(number) }
            } catch (e: VoiceFailure) {
                // What the cause says can have the path of the file.
                main.post { result.error(e.code, e.cause?.javaClass?.name, null) }
            }
        }
    }

    /** The system asks the user twice at the most. */
    private fun ask(result: MethodChannel.Result) {
        when {
            !context.packageManager.hasSystemFeature(PackageManager.FEATURE_MICROPHONE) -> result.success("missing")
            isAllowed() || asking != null -> result.success(access())
            else -> {
                asking = result
                activity.requestPermissions(arrayOf(Manifest.permission.RECORD_AUDIO), ALLOW)
            }
        }
    }

    private fun access(): String = if (isAllowed()) "allowed" else "notAllowed"

    private fun isAllowed(): Boolean =
        activity.checkSelfPermission(Manifest.permission.RECORD_AUDIO) == PackageManager.PERMISSION_GRANTED

    private companion object {
        /** Any number below 65536 that no other dialog has. */
        const val ALLOW = 4500
    }
}
