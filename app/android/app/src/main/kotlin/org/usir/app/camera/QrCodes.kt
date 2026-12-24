// SPDX-License-Identifier: AGPL-3.0-only

package org.usir.app.camera

import com.google.zxing.BinaryBitmap
import com.google.zxing.DecodeHintType
import com.google.zxing.NotFoundException
import com.google.zxing.PlanarYUVLuminanceSource
import com.google.zxing.ReaderException
import com.google.zxing.Result
import com.google.zxing.common.HybridBinarizer
import com.google.zxing.multi.qrcode.QRCodeMultiReader

/** A code in a picture: its text, and where its middle is, from 0 to 1 from the top left. */
internal class QrCode(
    val text: String,
    val x: Double,
    val y: Double,
)

/** How bright each point of a picture is; each line starts [stride] bytes after the one before. */
internal class Brightness(
    val bytes: ByteArray,
    val stride: Int,
    val width: Int,
    val height: Int,
) {
    /** The same at half the width and height, which takes out noise. */
    fun half(): Brightness {
        val small = Brightness(ByteArray((width / 2) * (height / 2)), width / 2, width / 2, height / 2)
        for (y in 0 until small.height) {
            for (x in 0 until small.width) {
                val at = 2 * (y * stride + x)
                small.bytes[y * small.stride + x] =
                    ((point(at) + point(at + 1) + point(at + stride) + point(at + stride + 1)) / 4).toByte()
            }
        }
        return small
    }

    private fun point(at: Int): Int = bytes[at].toInt() and 0xff
}

/** Reads the QR codes in the pictures of the camera, one picture after the other. */
internal class QrCodes {
    private val reader = QRCodeMultiReader()
    private val hints = mapOf(DecodeHintType.CHARACTER_SET to "UTF-8", DecodeHintType.TRY_HARDER to true)
    private var useHalf = true

    fun read(picture: Brightness): List<QrCode> {
        // Small codes need all of its points; one that is out of focus or in poor light is easier
        // to read at half the size. So the pictures take turns.
        useHalf = !useHalf
        val seen = if (useHalf) picture.half() else picture
        val source =
            PlanarYUVLuminanceSource(seen.bytes, seen.stride, seen.height, 0, 0, seen.width, seen.height, false)
        return find(BinaryBitmap(HybridBinarizer(source)))
            // The reader puts this for bytes that are no text.
            .filter { it.text.isNotEmpty() && '\uFFFD' !in it.text }
            .map { code ->
                // The corners at the bottom left and at the top right.
                val (one, _, other) = code.resultPoints
                QrCode(code.text, (one.x + other.x) / 2.0 / seen.width, (one.y + other.y) / 2.0 / seen.height)
            }
    }

    private fun find(picture: BinaryBitmap): List<Result> =
        try {
            reader.decodeMultiple(picture, hints).asList()
        } catch (_: NotFoundException) {
            // It is strict about which three corners belong together. For one code this is not.
            try {
                listOf(reader.decode(picture, hints))
            } catch (_: ReaderException) {
                emptyList()
            }
        } catch (_: RuntimeException) {
            // Whoever draws a code decides what the reader has to work through.
            emptyList()
        }
}
