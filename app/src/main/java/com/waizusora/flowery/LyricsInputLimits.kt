package com.waizusora.flowery

import java.io.ByteArrayOutputStream
import java.io.InputStream

/**
 * Bounds sidecar and embedded lyric input before parsing to avoid unbounded
 * allocations from malformed or unexpectedly large files.
 */
internal object LyricsInputLimits {
    const val MAX_LYRICS_BYTES = 2 * 1024 * 1024

    fun readBounded(input: InputStream): ByteArray {
        val output = ByteArrayOutputStream()
        val buffer = ByteArray(DEFAULT_BUFFER_SIZE)
        var totalBytes = 0

        while (true) {
            val count = input.read(buffer)
            if (count < 0) break
            if (count == 0) continue

            totalBytes += count
            require(totalBytes <= MAX_LYRICS_BYTES) {
                "Lyrics input exceeds the ${MAX_LYRICS_BYTES}-byte limit."
            }
            output.write(buffer, 0, count)
        }
        return output.toByteArray()
    }
}