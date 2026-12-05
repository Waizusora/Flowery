package com.waizusora.flowery

import org.json.JSONArray

data class LyricWord(val timeMs: Long, val text: String)
data class LyricLine(
    val timeMs: Long,
    val text: String,
    val words: List<LyricWord> = emptyList(),
    val synchronized: Boolean = false
)

object LrcParser {
    /**
     * Parses timestamped LRC entries in the native Rust engine.
     * Kotlin converts the structured result into UI-facing lyric models.
     */
    fun parse(content: String): List<LyricLine> {
        return parseEncoded(NativeAudio.nativeParseLrc(content))
    }

    fun parsePlain(content: String): List<LyricLine> =
        parseEncoded(NativeAudio.nativeParsePlainLyrics(content))

    fun parseLyricsFile(content: String): List<LyricLine> =
        parseEncoded(NativeAudio.nativeParseLyricsFile(content))

    /**
     * Dispatches sidecar lyrics by their actual file extension. Subtitle formats are
     * normalized into the same time-sorted model consumed by the existing renderer.
     */
    fun parseDownloaded(content: String, extension: String): List<LyricLine> =
        when (extension.lowercase().removePrefix(".")) {
            "txt" -> parsePlain(content)
            "lyricsfile.yaml" -> parseLyricsFile(content)
            "lrc" -> parse(content).ifEmpty { parsePlain(content) }
            "srt", "vtt" -> parseSubtitle(content)
            "ass", "ssa" -> parseAss(content)
            else -> parse(content).ifEmpty { parsePlain(content) }
        }

    private val subtitleTimestamp = Regex(
        """(?:(\\d{1,2}):)?(\\d{2}):(\\d{2})[,.](\\d{1,3})"""
    )
    private val assTimestamp = Regex("""(\\d{1,2}):(\\d{2}):(\\d{2})[.](\\d{1,2})""")

    private fun timestampMs(value: String, pattern: Regex, fractionScale: Int): Long? {
        val match = pattern.find(value) ?: return null
        val hours = match.groupValues[1].takeIf { it.isNotEmpty() }?.toLongOrNull() ?: 0L
        val minutes = match.groupValues[2].toLongOrNull() ?: return null
        val seconds = match.groupValues[3].toLongOrNull() ?: return null
        val fractionText = match.groupValues[4]
        val fraction = fractionText.toLongOrNull() ?: return null
        if (minutes > 59 || seconds > 59) return null
        val milliseconds = when (fractionScale) {
            10 -> fraction * 10L
            100 -> fraction * 10L
            1000 -> fraction
            else -> fraction
        }
        return hours * 3_600_000L + minutes * 60_000L + seconds * 1_000L + milliseconds
    }

    private fun cleanSubtitleText(value: String): String =
        value.replace(Regex("""<[^>]*>"""), "")
            .replace("&nbsp;", " ")
            .replace("&amp;", "&")
            .replace("&lt;", "<")
            .replace("&gt;", ">")
            .replace("&quot;", "\"")
            .replace("&#39;", "'")
            .trim()

    private fun parseSubtitle(content: String): List<LyricLine> {
        val normalized = content.removePrefix("\uFEFF").replace("\r\n", "\n").replace('\r', '\n')
        val result = mutableListOf<LyricLine>()
        val blocks = normalized.split(Regex("""\\n\\s*\\n"""))
        for (block in blocks) {
            val lines = block.lines()
            val timingIndex = lines.indexOfFirst { "-->" in it }
            if (timingIndex < 0) continue
            val startText = lines[timingIndex].substringBefore("-->").trim()
            val start = timestampMs(startText, subtitleTimestamp, 1000) ?: continue
            val lyric = lines.drop(timingIndex + 1)
                .joinToString("\n") { cleanSubtitleText(it) }
                .trim()
            if (lyric.isNotEmpty()) {
                result += LyricLine(start, lyric, synchronized = true)
            }
        }
        return result.sortedBy { it.timeMs }
    }

    private fun parseAss(content: String): List<LyricLine> {
        val result = mutableListOf<LyricLine>()
        for (rawLine in content.removePrefix("\uFEFF").lineSequence()) {
            val line = rawLine.trim()
            if (!line.startsWith("Dialogue:", ignoreCase = true)) continue
            // ASS Dialogue has nine comma-separated metadata fields followed by free text.
            val fields = line.substringAfter(':').trim().split(',', limit = 10)
            if (fields.size != 10) continue
            val start = timestampMs(fields[1].trim(), assTimestamp, 100) ?: continue
            val lyric = fields[9]
                .replace(Regex("""\\{[^}]*}"""), "")
                .replace(Regex("""\\\\[Nn]"""), "\n")
                .replace("""\\h""", " ")
                .trim()
            if (lyric.isNotEmpty()) {
                result += LyricLine(start, lyric, synchronized = true)
            }
        }
        return result.sortedBy { it.timeMs }
    }

    fun activeLineIndex(lines: List<LyricLine>, positionMs: Long): Int {
        if (lines.isEmpty()) return -1
        return lines.indexOfLast { it.timeMs <= positionMs }
    }

    private fun parseEncoded(encoded: String): List<LyricLine> {
        val entries = JSONArray(encoded)
        return buildList(entries.length()) {
            for (index in 0 until entries.length()) {
                val entry = entries.getJSONObject(index)
                add(
                    LyricLine(
                        timeMs = entry.getLong("timeMs"),
                        text = entry.getString("text"),
                        words = entry.optJSONArray("words")?.let { wordEntries ->
                            buildList(wordEntries.length()) {
                                for (wordIndex in 0 until wordEntries.length()) {
                                    val word = wordEntries.getJSONObject(wordIndex)
                                    add(LyricWord(word.getLong("timeMs"), word.getString("text")))
                                }
                            }
                        }.orEmpty(),
                        synchronized = entry.optBoolean("synchronized", entry.getLong("timeMs") > 0L)
                    )
                )
            }
        }
    }

    fun currentWordIndex(line: LyricLine, positionMs: Long): Int {
        if (line.words.isEmpty()) return -1
        val timestamps = LongArray(line.words.size) { index -> line.words[index].timeMs }
        return NativeAudio.nativeFindCurrentLyricWordIndex(timestamps, positionMs)
    }

    fun currentLine(lines: List<LyricLine>, positionMs: Long): LyricLine? {
        if (lines.isEmpty()) return null
        val timestamps = LongArray(lines.size) { index -> lines[index].timeMs }
        val index = NativeAudio.nativeFindCurrentLyricIndex(timestamps, positionMs)
        return lines.getOrNull(index)
    }
}
