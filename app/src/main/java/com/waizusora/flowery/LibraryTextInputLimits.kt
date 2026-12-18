package com.waizusora.flowery

import java.io.ByteArrayOutputStream
import java.io.InputStream

/**
 * Bounds playlist text reads during library scans to prevent a malformed or
 * unexpectedly large playlist from causing an unbounded allocation.
 */
internal object LibraryTextInputLimits {
    const val MAX_PLAYLIST_BYTES = 4 * 1024 * 1024

    fun readBounded(input: InputStream): ByteArray {
        val output = ByteArrayOutputStream()
        val buffer = ByteArray(DEFAULT_BUFFER_SIZE)
        var totalBytes = 0

        while (true) {
            val count = input.read(buffer)
            if (count < 0) break
            if (count == 0) continue

            require(count <= MAX_PLAYLIST_BYTES - totalBytes) {
                "Playlist input exceeds the ${MAX_PLAYLIST_BYTES}-byte limit."
            }
            totalBytes += count
            output.write(buffer, 0, count)
        }
        return output.toByteArray()
    }
}
