// SPDX-License-Identifier: AGPL-3.0-only

package org.usir.app.voice

import android.content.Context
import android.media.AudioManager
import android.os.Handler
import android.os.HandlerThread

/** What records or plays a voice message. All of it happens on [voiceThread]. */
internal interface Voice {
    /** Another one begins, or something more important than this app wants to be heard. */
    fun interrupt()

    /** Ends it for good. */
    fun close()
}

/** The system's recorder and player take up to a few tenths of a second for a call. */
internal val voiceThread by lazy { Handler(HandlerThread("usir-voice").apply { start() }.looper) }

/** How often Dart hears how loud it is, or how far. */
internal const val EVERY_MS = 100L

/** Why something does not work, with the code for Dart. */
internal class VoiceFailure(
    val code: String,
    cause: Exception? = null,
) : Exception(code, cause)

/** While a [Voice] records or plays, no other one does, and other apps are quiet. */
internal class Quiet(
    context: Context,
) : AudioManager.OnAudioFocusChangeListener {
    private val sounds = context.getSystemService(Context.AUDIO_SERVICE) as AudioManager
    private var voice: Voice? = null
    private val end = Runnable { give() }

    /** False during a phone call. */
    fun take(next: Voice): Boolean {
        if (voice !== next) voice?.interrupt()
        voiceThread.removeCallbacks(end)
        // Its successor is only there from Android 8 on.
        @Suppress("DEPRECATION")
        val answer =
            sounds.requestAudioFocus(this, AudioManager.STREAM_MUSIC, AudioManager.AUDIOFOCUS_GAIN_TRANSIENT)
        if (answer != AudioManager.AUDIOFOCUS_REQUEST_GRANTED) {
            // Nor does it wait for the end of the call.
            give()
            return false
        }
        voice = next
        return true
    }

    /** The next one may follow at once: then the music does not come back in between. */
    fun giveBack(from: Voice) {
        if (voice !== from) return
        voice = null
        voiceThread.postDelayed(end, 5 * EVERY_MS)
    }

    @Suppress("DEPRECATION")
    private fun give() {
        sounds.abandonAudioFocus(this)
    }

    override fun onAudioFocusChange(change: Int) {
        // For a short sound of another app the system lowers the volume meanwhile.
        if (change == AudioManager.AUDIOFOCUS_LOSS || change == AudioManager.AUDIOFOCUS_LOSS_TRANSIENT) {
            voiceThread.post { voice?.interrupt() }
        }
    }
}
