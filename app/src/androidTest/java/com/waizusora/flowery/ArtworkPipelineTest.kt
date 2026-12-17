package com.waizusora.flowery

import android.graphics.Bitmap
import java.io.ByteArrayOutputStream
import androidx.test.ext.junit.runners.AndroidJUnit4
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith

@RunWith(AndroidJUnit4::class)
class ArtworkPipelineTest {
    @Test
    fun mediaSessionArtworkIsBoundedAndCached() {
        val encoded = encodedBitmap(width = 640, height = 320)

        val first = AlbumArtworkDecoder.decode(encoded)
        val second = AlbumArtworkDecoder.decode(encoded)

        assertNotNull(first)
        assertNotNull(second)
        assertSame(first!!.bitmap, second!!.bitmap)
        assertEquals(320, maxOf(first.bitmap.width, first.bitmap.height))
        assertTrue(first.bitmap.width > 0 && first.bitmap.height > 0)
    }

    @Test
    fun nowPlayingArtworkHonorsRequestedResolutionAndUsesDistinctCacheEntries() {
        val encoded = encodedBitmap(width = 640, height = 320)

        val fullSize = NowPlayingArtworkLoader.decode(encoded, requestedSizePx = 2_048)
        val compact = NowPlayingArtworkLoader.decode(encoded, requestedSizePx = 256)
        val fullSizeAgain = NowPlayingArtworkLoader.decode(encoded, requestedSizePx = 2_048)

        assertNotNull(fullSize)
        assertNotNull(compact)
        assertSame(fullSize, fullSizeAgain)
        assertEquals(640, maxOf(fullSize!!.width, fullSize.height))
        assertEquals(256, maxOf(compact!!.width, compact.height))
        assertFalse(fullSize === compact)
    }

    @Test
    fun malformedArtworkIsRejectedWithoutThrowing() {
        val malformed = byteArrayOf(0x46, 0x4c, 0x4f, 0x57)

        assertNull(AlbumArtworkDecoder.decode(malformed))
        assertNull(NowPlayingArtworkLoader.decode(malformed, requestedSizePx = 1_024))
    }

    private fun encodedBitmap(width: Int, height: Int): ByteArray {
        val bitmap = Bitmap.createBitmap(width, height, Bitmap.Config.ARGB_8888)
        return try {
            ByteArrayOutputStream().use { output ->
                check(bitmap.compress(Bitmap.CompressFormat.PNG, 100, output))
                output.toByteArray()
            }
        } finally {
            bitmap.recycle()
        }
    }
}
