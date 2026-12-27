package com.waizusora.flowery

import java.util.Base64

internal const val MAX_ARTWORK_BYTES = 25 * 1024 * 1024

/**
 * Decodes the unwrapped standard Base64 representation used by native tag JSON
 * and the tag editor. Reject oversized input before allocating the decoded array.
 */
internal fun decodeArtworkBase64(encoded: String, maxBytes: Int = MAX_ARTWORK_BYTES): ByteArray {
    require(maxBytes >= 0) { "Artwork byte limit must not be negative" }
    if (encoded.isBlank()) return byteArrayOf()

    val maxEncodedChars = ((maxBytes.toLong() + 2L) / 3L) * 4L
    require(encoded.length.toLong() <= maxEncodedChars) {
        "Album artwork exceeds the ${maxBytes / (1024 * 1024)} MiB limit"
    }

    val decoded = Base64.getDecoder().decode(encoded)
    require(decoded.size <= maxBytes) {
        "Album artwork exceeds the ${maxBytes / (1024 * 1024)} MiB limit"
    }
    return decoded
}
