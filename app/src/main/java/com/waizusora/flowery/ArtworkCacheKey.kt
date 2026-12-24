package com.waizusora.flowery

import java.security.MessageDigest

/** Builds compact, allocation-light cache keys for encoded artwork. */
internal object ArtworkCacheKey {
    private val HEX = "0123456789abcdef".toCharArray()

    fun sha256(encoded: ByteArray): String {
        val digest = MessageDigest.getInstance("SHA-256").digest(encoded)
        return CharArray(digest.size * 2).also { output ->
            digest.forEachIndexed { index, value ->
                val unsigned = value.toInt() and 0xff
                output[index * 2] = HEX[unsigned ushr 4]
                output[index * 2 + 1] = HEX[unsigned and 0x0f]
            }
        }.concatToString()
    }
}
