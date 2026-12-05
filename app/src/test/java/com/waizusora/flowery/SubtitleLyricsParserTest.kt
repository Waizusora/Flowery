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
    fun parsesAssUsingDeclaredEventFieldOrderAndCommaInText() {
        val content = """
            [Script Info]
            Title: Lyrics

            [Events]
            Format: Layer, Style, Start, End, Name, MarginL, MarginR, MarginV, Effect, Text
            Dialogue: 0,Default,0:00:01.250,0:00:03.000,Singer,0,0,0,,First, with comma
            Dialogue: 0,Default,0:00:04.50,0:00:06.00,Singer,0,0,0,,{\\i1}Second line\Ncontinued{\\i0}
        """.trimIndent()

        val lines = LrcParser.parseDownloaded(content, "ass")

        assertEquals(2, lines.size)
        assertEquals(1_250L, lines[0].timeMs)
        assertEquals("First, with comma", lines[0].text)
        assertEquals("Second line\ncontinued", lines[1].text)
    }

    @Test
    fun parsesSsaMarkedFieldAndSsaNewlineEscape() {
        val content = """
            [Events]
            Format: Marked, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text
            Dialogue: Marked=0,0:00:07.00,0:00:09.00,Default,,0,0,0,,A lyric\Nnext line
        """.trimIndent()

        val lines = LrcParser.parseDownloaded(content, "ssa")

        assertEquals(1, lines.size)
        assertEquals(7_000L, lines.single().timeMs)
        assertEquals("A lyric\nnext line", lines.single().text)
    }

    @Test
    fun parsesAssAndSsaWithoutEventsHeaderOrFormatDeclaration() {
        val ass = "\uFEFFDialogue: 0,0:00:01.25,0:00:03.00,Default,,0,0,0,,ASS lyric\\r\\n"
        val ssa = "Dialogue: Marked=0,0:00:02.50,0:00:04.00,Default,,0,0,0,,SSA lyric\\r\\n"

        val assLines = LrcParser.parseDownloaded(ass, ".ass")
        val ssaLines = LrcParser.parseDownloaded(ssa, ".ssa")

        assertEquals(1, assLines.size)
        assertEquals(1_250L, assLines.single().timeMs)
        assertEquals("ASS lyric", assLines.single().text)
        assertEquals(1, ssaLines.size)
        assertEquals(2_500L, ssaLines.single().timeMs)
        assertEquals("SSA lyric", ssaLines.single().text)
    }

    @Test
    fun parsesTtmlNamespaceAndMillisecondOffsets() {
        val content = """
            <?xml version="1.0" encoding="UTF-8"?>
            <tt xmlns="http://www.w3.org/ns/ttml" xmlns:ttp="http://www.w3.org/ns/ttml#parameter">
              <head><metadata><title>Lyrics</title></metadata></head>
              <body><div>
                <p begin="29270ms" end="32980ms">First &amp; foremost</p>
                <p begin="00:00:33.500" dur="2.5s">Second <span>lyric</span><br/>line</p>
              </div></body>
            </tt>
        """.trimIndent()

        val lines = LrcParser.parseDownloaded(content, "ttml")

        assertEquals(2, lines.size)
        assertEquals(29_270L, lines[0].timeMs)
        assertEquals("First & foremost", lines[0].text)
        assertEquals(33_500L, lines[1].timeMs)
        assertEquals("Second lyric\nline", lines[1].text)
        assertTrue(lines.all { it.synchronized })
    }

    @Test
    fun parsesTtmlFrameClockTimes() {
        val content = """
            <tt xmlns="http://www.w3.org/ns/ttml" xmlns:ttp="http://www.w3.org/ns/ttml#parameter" ttp:frameRate="25">
              <body><div><p begin="00:00:01:12" dur="25f">Frame-timed lyric</p></div></body>
            </tt>
        """.trimIndent()

        val lines = LrcParser.parseDownloaded(content, ".ttml")

        assertEquals(1, lines.size)
        assertEquals(1_480L, lines.single().timeMs)
    }

    @Test
    fun parsesSamiSyncBlocksAndSkipsClearScreenCues() {
        val content = """
            <SAMI>
            <HEAD><TITLE>Lyrics</TITLE></HEAD>
            <BODY>
              <SYNC Start=29270><P Class=ENCC>First &amp; foremost</P>
              <SYNC Start=32980><P Class=ENCC>Second l&#x79;ric</P>
              <SYNC Start=35000><P Class=ENCC>&nbsp;</P>
              <SYNC Start=40000><P Class=ENCC>Final<br>line</P>
            </BODY>
            </SAMI>
        """.trimIndent()

        val lines = LrcParser.parseDownloaded(content, "smi")

        assertEquals(3, lines.size)
        assertEquals(29_270L, lines[0].timeMs)
        assertEquals("First & foremost", lines[0].text)
        assertEquals(32_980L, lines[1].timeMs)
        assertEquals("Second lyric", lines[1].text)
        assertEquals(40_000L, lines[2].timeMs)
        assertEquals("Final\nline", lines[2].text)
    }

    @Test
    fun rejectsMalformedTtmlWithoutThrowing() {
        assertTrue(LrcParser.parseDownloaded("<tt><body>", "ttml").isEmpty())
    }
}
