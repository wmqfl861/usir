// SPDX-License-Identifier: AGPL-3.0-only

package org.usir.app.voice

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.media.AudioAttributes
import android.media.AudioManager
import android.media.MediaDataSource
import android.media.MediaPlayer
import java.io.IOException

/**
 * Plays a voice message that is only in memory. It stops for a phone call, and when the user
 * pulls out the headphones: from then on others would hear it.
 */
internal class VoicePlayer(
    private val context: Context,
    private val quiet: Quiet,
    sound: ByteArray,
    /** Whether it is to play as soon as it can. */
    private var isWanted: Boolean,
    private val tell: (Map<String, Any?>) -> Unit,
) : BroadcastReceiver(),
    Voice {
    private val player = MediaPlayer()

    /** The name in Dart, app/lib/shell/voice.dart. */
    private var state = PREPARING
    private var isClosed = false
    private val ticks = Runnable { tick() }

    init {
        player.setAudioAttributes(
            AudioAttributes
                .Builder()
                .setUsage(AudioAttributes.USAGE_MEDIA)
                .setContentType(AudioAttributes.CONTENT_TYPE_SPEECH)
                .build(),
        )
        player.setOnPreparedListener { if (isWanted) start() else become(PAUSED) }
        player.setOnCompletionListener { end(ENDED) }
        player.setOnErrorListener { _, _, _ ->
            end(FAILED)
            true
        }
        try {
            player.setDataSource(InMemory(sound))
            player.prepareAsync()
        } catch (_: IOException) {
            become(FAILED)
        }
    }

    /** From the start again when it has ended. */
    fun play() {
        isWanted = true
        if (state == PAUSED || state == ENDED) start()
    }

    fun pause() {
        isWanted = false
        if (state != PLAYING) return
        player.pause()
        end(PAUSED)
    }

    private fun start() {
        if (!quiet.take(this)) return become(PAUSED)
        context.registerReceiver(this, IntentFilter(AudioManager.ACTION_AUDIO_BECOMING_NOISY), null, voiceThread)
        player.start()
        become(PLAYING)
        voiceThread.postDelayed(ticks, EVERY_MS)
    }

    private fun tick() {
        say()
        voiceThread.postDelayed(ticks, EVERY_MS)
    }

    override fun onReceive(
        context: Context,
        intent: Intent,
    ) = pause()

    override fun interrupt() = pause()

    override fun close() {
        isClosed = true
        end(ENDED)
        player.release()
    }

    private fun end(state: String) {
        if (this.state == PLAYING) {
            voiceThread.removeCallbacks(ticks)
            context.unregisterReceiver(this)
            quiet.giveBack(this)
        }
        become(state)
    }

    private fun become(state: String) {
        this.state = state
        say()
    }

    private fun say() {
        if (isClosed) return
        val isReady = state != PREPARING && state != FAILED
        tell(
            mapOf(
                "state" to state,
                "position" to if (isReady) player.currentPosition else 0,
                "length" to if (isReady) player.duration else null,
            ),
        )
    }

    private companion object {
        const val PREPARING = "preparing"
        const val PLAYING = "playing"
        const val PAUSED = "paused"
        const val ENDED = "ended"
        const val FAILED = "failed"
    }

    /** The system reads it from a thread of its own. */
    private class InMemory(
        private val sound: ByteArray,
    ) : MediaDataSource() {
        override fun getSize(): Long = sound.size.toLong()

        override fun readAt(
            position: Long,
            buffer: ByteArray,
            offset: Int,
            size: Int,
        ): Int {
            if (position >= sound.size) return -1
            val from = position.toInt()
            val to = minOf(from + size, sound.size)
            sound.copyInto(buffer, offset, from, to)
            return to - from
        }

        override fun close() = Unit
    }
}
