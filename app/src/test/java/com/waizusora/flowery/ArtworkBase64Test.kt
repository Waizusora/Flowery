package com.waizusora.flowery

import java.util.Base64
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertThrows
import org.junit.Test

class ArtworkBase64Test {
    @Test
    fun emptyArtworkDecodesToEmptyBytes() {
        assertArrayEquals(byteArrayOf(), decodeArtworkBase64(""))
    }

    @Test
    fun validNoWrapBase64DecodesExactly() {
        val expected = byteArrayOf(0, 1, 2, 3, -1)
        val encoded = Base64.getEncoder().withoutPadding().encodeToString(expected)
        assertArrayEquals(expected, decodeArtworkBase64(encoded))
    }

    @Test
    fun exactDecodedByteLimitIsAccepted() {
        val expected = byteArrayOf(1, 2, 3, 4)
        val encoded = Base64.getEncoder().encodeToString(expected)
        assertArrayEquals(expected, decodeArtworkBase64(encoded, maxBytes = 4))
    }

    @Test
    fun encodedLengthBeyondMaximumIsRejectedBeforeDecode() {
        val encoded = Base64.getEncoder().encodeToString(byteArrayOf(1, 2, 3, 4, 5, 6, 7))
        assertThrows(IllegalArgumentException::class.java) {
            decodeArtworkBase64(encoded, maxBytes = 4)
        }
    }

    @Test
    fun decodedPayloadAboveMaximumIsRejected() {
        val encoded = Base64.getEncoder().encodeToString(byteArrayOf(1, 2, 3, 4, 5))
        assertThrows(IllegalArgumentException::class.java) {
            decodeArtworkBase64(encoded, maxBytes = 4)
        }
    }

    @Test
    fun malformedBase64IsRejected() {
        assertThrows(IllegalArgumentException::class.java) {
            decodeArtworkBase64("not base64")
        }
    }

    @Test
    fun negativeLimitIsRejected() {
        assertThrows(IllegalArgumentException::class.java) {
            decodeArtworkBase64("", maxBytes = -1)
        }
    }
}
