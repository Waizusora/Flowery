package com.waizusora.flowery

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class LyricsFormatGoldenFixtureTest {
    private fun fixture(name: String): String =
        javaClass.getResource("/lyrics/$name")?.readText()
            ?: error("Missing golden lyric fixture: $name")

    private fun expectedLines(): List<Pair<Long, String>> =
        fixture("ヒトリゴト.expected.tsv").lineSequence()
            .filter { it.isNotEmpty() }
            .map { row ->
                val separator = row.indexOf('\t')
                require(separator > 0) { "Malformed expected lyric row: $row" }
                row.substring(0, separator).toLong() to row.substring(separator + 1)
            }.toList()

    @Test
    fun everySynchronizedSidecarFormatMatchesLrcLineTextAndTimestamps() {
        val expected = expectedLines()
        for (extension in listOf("srt", "vtt", "ass", "ssa", "ttml", "sami", "smi")) {
            val parsed = LrcParser.parseDownloaded(fixture("ヒトリゴト.$extension"), extension)
            assertEquals("$extension line count", expected.size, parsed.size)
            assertEquals("$extension timestamps and text", expected, parsed.map { it.timeMs to it.text })
            assertTrue("$extension must remain synchronized", parsed.all { it.synchronized })
        }
    }

    @Test
    fun plainTextExportPreservesEveryLyricLineWithoutInventingTiming() {
        val expectedText = expectedLines().map { it.second }
        val plainText = fixture("ヒトリゴト.txt").trimEnd('\n', '\r')
        assertEquals(expectedText, plainText.split(Regex("\\r?\\n")))
    }
}
