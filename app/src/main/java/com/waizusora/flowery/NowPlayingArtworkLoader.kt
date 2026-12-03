package com.waizusora.flowery

import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.util.LruCache
import java.io.ByteArrayInputStream
import java.security.MessageDigest

/**
 * Screen-sized artwork decoder for Now Playing.
 *
 * This cache is deliberately separate from AlbumArtworkDecoder, which produces
 * small artwork bitmaps for MediaSession metadata.
 */
internal object NowPlayingArtworkLoader {
    private const val MAX_ENCODED_BYTES = 16 * 1024 * 1024
    private const val MAX_SOURCE_DIMENSION = 12_000
    private const val MAX_SOURCE_PIXELS = 100_000_000L
    private const val MIN_TARGET_SIZE_PX = 256
    private const val MAX_TARGET_SIZE_PX = 2_048
    private const val CACHE_BUDGET_KIB = 32 * 1024

    private val cache = object : LruCache<String, Bitmap>(CACHE_BUDGET_KIB) {
        override fun sizeOf(key: String, value: Bitmap): Int =
            (value.byteCount / 1024).coerceAtLeast(1)
    }

    fun decode(encoded: ByteArray, requestedSizePx: Int): Bitmap? {
        if (encoded.isEmpty() || encoded.size > MAX_ENCODED_BYTES) return null
        val targetSizePx = requestedSizePx.coerceIn(MIN_TARGET_SIZE_PX, MAX_TARGET_SIZE_PX)
        val digest = MessageDigest.getInstance("SHA-256").digest(encoded)
            .joinToString("") { byte -> "%02x".format(byte) }
        val key = "$digest:$targetSizePx"

        synchronized(cache) {
            cache.get(key)?.let { return it }
        }

        val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
        ByteArrayInputStream(encoded).use { BitmapFactory.decodeStream(it, null, bounds) }
        val width = bounds.outWidth
        val height = bounds.outHeight
        if (width <= 0 || height <= 0 ||
            width > MAX_SOURCE_DIMENSION || height > MAX_SOURCE_DIMENSION ||
            width.toLong() * height.toLong() > MAX_SOURCE_PIXELS
        ) return null

        val options = BitmapFactory.Options().apply {
            inSampleSize = sampleSize(width, height, targetSizePx)
            inPreferredConfig = Bitmap.Config.ARGB_8888
            inDither = false
            inScaled = false
        }
        val decoded = ByteArrayInputStream(encoded).use {
            BitmapFactory.decodeStream(it, null, options)
        } ?: return null

        val largestDimension = maxOf(decoded.width, decoded.height)
        val output = if (largestDimension > targetSizePx) {
            val scale = targetSizePx.toFloat() / largestDimension.toFloat()
            val targetWidth = (decoded.width * scale).toInt().coerceAtLeast(1)
            val targetHeight = (decoded.height * scale).toInt().coerceAtLeast(1)
            Bitmap.createScaledBitmap(decoded, targetWidth, targetHeight, true).also {
                if (it !== decoded) decoded.recycle()
            }
        } else {
            decoded
        }

        synchronized(cache) {
            cache.put(key, output)
        }
        return output
    }

    private fun sampleSize(width: Int, height: Int, targetSizePx: Int): Int {
        var sample = 1
        while (maxOf(width / (sample * 2), height / (sample * 2)) >= targetSizePx) {
            sample *= 2
        }
        return sample
    }
}
