package com.waizusora.flowery

import org.junit.Assert.assertEquals
import org.junit.Test

class ArtworkCacheKeyTest {
    @Test
    fun sha256UsesStableLowercaseHexEncoding() {
        assertEquals(
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
            ArtworkCacheKey.sha256("abc".toByteArray()),
        )
    }

    @Test
    fun sha256DistinguishesDifferentPayloads() {
        assertNotEquals(
            ArtworkCacheKey.sha256(byteArrayOf(1, 2, 3)),
            ArtworkCacheKey.sha256(byteArrayOf(1, 2, 4)),
        )
    }

    private fun assertNotEquals(expected: String, actual: String) {
        org.junit.Assert.assertNotEquals(expected, actual)
    }
}
