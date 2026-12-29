package com.waizusora.flowery

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class TagReadbackVerificationTest {
    private fun fields(
        title: String = "Title",
        artist: String = "Artist",
        album: String = "Album",
        albumArtist: String = "Album Artist",
        genre: String = "Genre",
        year: String = "2024",
        track: String = "3",
        disc: String = "2",
        comment: String = "Comment",
        composer: String = "Composer",
        lyrics: String = "First line\nSecond line",
        pictureBase64: String = "AQID",
    ) = TagReadbackFields(
        title, artist, album, albumArtist, genre, year, track, disc,
        comment, composer, lyrics, pictureBase64
    )

    @Test
    fun acceptsCompleteMatchingReadBack() {
        assertTrue(tagReadbackMismatches(fields(), fields()).isEmpty())
    }

    @Test
    fun reportsEveryMetadataFieldThatFailedToRoundTrip() {
        val expected = fields()
        val actual = fields(
            title = "wrong title",
            artist = "wrong artist",
            album = "wrong album",
            albumArtist = "wrong album artist",
            genre = "wrong genre",
            year = "2023",
            track = "4",
            disc = "1",
            comment = "wrong comment",
            composer = "wrong composer",
            lyrics = "wrong lyrics",
            pictureBase64 = "BAUG",
        )

        assertEquals(
            listOf(
                "Title", "Artist", "Album", "Album artist", "Genre", "Year",
                "Track", "Disc", "Comment", "Composer", "Lyrics", "Album artwork"
            ),
            tagReadbackMismatches(expected, actual)
        )
    }

    @Test
    fun normalizesWhitespaceAndPlatformLineEndingsForLyrics() {
        val expected = fields(title = "  Title  ", lyrics = "First line\nSecond line")
        val actual = fields(title = "Title", lyrics = "First line\r\nSecond line\r")

        assertTrue(tagReadbackMismatches(expected, actual).isEmpty())
    }

    @Test
    fun doesNotRequireArtworkWhenNoNewCoverWasProvided() {
        val expected = fields(pictureBase64 = "")
        val actual = fields(pictureBase64 = "existing-back-cover")

        assertTrue(tagReadbackMismatches(expected, actual).isEmpty())
    }

    @Test
    fun requiresExactArtworkBytesWhenANewCoverWasProvided() {
        val expected = fields(pictureBase64 = "AQID")
        val actual = fields(pictureBase64 = "BAUG")

        assertEquals(listOf("Album artwork"), tagReadbackMismatches(expected, actual))
    }
}
