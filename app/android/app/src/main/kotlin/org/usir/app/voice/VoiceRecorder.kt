// SPDX-License-Identifier: AGPL-3.0-only

package org.usir.app.voice

import android.annotation.SuppressLint
import android.content.Context
import android.media.MediaMetadataRetriever
import android.media.MediaRecorder
import android.os.Build
import android.os.SystemClock
import java.io.File
import java.io.IOException
import kotlin.math.log10
import kotlin.math.roundToInt

/**
 * Records what the microphone hears to [file]: AAC in an MP4 file, one channel, about 240 KB a
 * minute. It goes on until [stop], or until something else needs the microphone or the phone is
 * full; what is there by then stays. The user has let the app use the microphone.
 */
internal class VoiceRecorder(
    context: Context,
    private val quiet: Quiet,
    private val file: File,
    private val tell: (Map<String, Any?>) -> Unit,
) : Voice {
    @Suppress("DEPRECATION")
    private val recorder =
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) MediaRecorder(context) else MediaRecorder()

    /** When the next [tick] is due. */
    private var next = 0L
    private var hasEnded = false

    /** In milliseconds, once it has ended; null when there is nothing in the file. */
    private var length: Int? = null

    init {
        try {
            if (isFull()) throw VoiceFailure(FULL)
            if (!quiet.take(this)) throw VoiceFailure(BUSY)
            start()
            if (isSilenced()) throw VoiceFailure(BUSY)
        } catch (e: VoiceFailure) {
            recorder.release()
            quiet.giveBack(this)
            file.delete()
            throw e
        }
        next = SystemClock.uptimeMillis() + EVERY_MS
        voiceThread.postAtTime(::tick, next)
    }

    private fun start() {
        try {
            recorder.setAudioSource(MediaRecorder.AudioSource.MIC)
            recorder.setOutputFormat(MediaRecorder.OutputFormat.MPEG_4)
            recorder.setAudioEncoder(MediaRecorder.AudioEncoder.AAC)
            recorder.setAudioChannels(1)
            // There is little in a voice above half of this.
            recorder.setAudioSamplingRate(24_000)
            recorder.setAudioEncodingBitRate(32_000)
            recorder.setOutputFile(file.path)
            recorder.setOnErrorListener { _, _, _ -> stop() }
            recorder.prepare()
            recorder.start()
            // It gives the largest one since it was asked last.
            recorder.maxAmplitude
        } catch (e: IOException) {
            throw VoiceFailure("USIR_APP_FILE_NOT_WRITTEN", e)
        } catch (e: RuntimeException) {
            // The system does not say more.
            throw VoiceFailure(BUSY, e)
        }
    }

    private fun tick() {
        if (hasEnded) return
        // It throws when the phone's sound system has just crashed.
        val loudest = runCatching { recorder.maxAmplitude }.getOrNull()
        if (loudest == null || isSilenced() || isFull()) {
            stop()
            return
        }
        tell(mapOf("loudness" to loudness(loudest)))
        // As many of them as there are tenths of a second, also when one was late.
        next += EVERY_MS
        voiceThread.postAtTime(::tick, next)
    }

    /** Ends it, if nothing else has. Answers how long it is, if it is of any use. */
    fun stop(): Int? {
        if (hasEnded) return length
        hasEnded = true
        // It fails when the microphone has given nothing yet.
        val isWhole = runCatching { recorder.stop() }.isSuccess
        recorder.release()
        quiet.giveBack(this)
        if (isWhole) length = lengthOf(file)
        tell(mapOf("ended" to true))
        return length
    }

    override fun interrupt() {
        stop()
    }

    override fun close() {
        stop()
    }

    /** Without the room that the system could make first. */
    @SuppressLint("UsableSpace")
    private fun isFull(): Boolean = (file.parentFile?.usableSpace ?: 0) < LEAST_ROOM

    /**
     * Whether another app gets what the microphone hears, and this one gets silence. Before
     * Android 10 the microphone does not start then.
     */
    private fun isSilenced(): Boolean =
        Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q && recorder.activeRecordingConfiguration?.isClientSilenced == true

    private companion object {
        const val BUSY = "USIR_APP_MICROPHONE_BUSY"
        const val FULL = "USIR_ARCHIVE_STORAGE_FULL"

        /** Four minutes. With no room at all, the file could not be ended properly. */
        const val LEAST_ROOM = 1L shl 20

        /** From 0 to 100, even in decibels: 0 for 50 below the loudest there is, and less. */
        fun loudness(amplitude: Int): Int {
            if (amplitude <= 0) return 0
            val decibels = 20 * log10(amplitude / 32_767.0)
            return (2 * (decibels + 50)).roundToInt().coerceIn(0, 100)
        }

        fun lengthOf(file: File): Int? {
            val about = MediaMetadataRetriever()
            return try {
                about.setDataSource(file.path)
                about.extractMetadata(MediaMetadataRetriever.METADATA_KEY_DURATION)?.toInt()
            } catch (_: RuntimeException) {
                null
            } finally {
                about.release()
            }
        }
    }
}
