package com.waizusora.flowery

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class SubtitleLyricsParserTest {
    @Test
    fun parsesSrtCuesAsTimedLyricLines() {
        val content = """
            1
            00:00:01,250 --> 00:00:03,000
            First lyric line

            2
            00:00:04,500 --> 00:00:06,000
            Second <i>lyric</i> line
            continues
        """.trimIndent()

        val lines = LrcParser.parseDownloaded(content, "srt")

        assertEquals(2, lines.size)
        assertEquals(1_250L, lines[0].timeMs)
        assertEquals("First lyric line", lines[0].text)
        assertEquals(4_500L, lines[1].timeMs)
        assertEquals("Second lyric line\ncontinues", lines[1].text)
        assertTrue(lines.all { it.synchronized })
    }

    @Test
    fun parsesWebVttWithOptionalHoursAndCueIdentifiers() {
        val content = """
            WEBVTT

            intro
            00:01.200 --> 00:03.000
            <v Singer>Hello &amp; welcome</v>

            00:00:02.500 --> 00:00:04.000
            Earlier line
        """.trimIndent()

        val lines = LrcParser.parseDownloaded(content, ".vtt")

        assertEquals(2, lines.size)
        assertEquals(1_200L, lines[0].timeMs)
        assertEquals("Hello & welcome", lines[0].text)
        assertEquals(2_500L, lines[1].timeMs)
        assertEquals("Earlier line", lines[1].text)
    }

    @Test
    fun parsesAssDialogueAndRemovesOverrideTags() {
        val content = """
            [Script Info]
            Title: Lyrics

            [Events]
            Format: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text
            Dialogue: 0,0:00:01.25,0:00:03.00,Default,Singer,0,0,0,,{\\i1}First line\\NSecond line{\\i0}
            Dialogue: 0,0:00:04.50,0:00:06.00,Default,Singer,0,0,0,,Third line
        """.trimIndent()

        val lines = LrcParser.parseDownloaded(content, "ass")

        assertEquals(2, lines.size)
        assertEquals(1_250L, lines[0].timeMs)
        assertEquals("First line\nSecond line", lines[0].text)
        assertEquals("Third line", lines[1].text)
    }

    @Test
    fun parsesSsaUsingTheSameDialogueSyntax() {
        val content = """
            [Events]
            Format: Marked, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text
            Dialogue: 0,0:00:07.00,0:00:09.00,Default,,0,0,0,,A lyric
        """.trimIndent()

        val lines = LrcParser.parseDownloaded(content, "ssa")

        assertEquals(1, lines.size)
        assertEquals(7_000L, lines.single().timeMs)
        assertEquals("A lyric", lines.single().text)
    }
}
