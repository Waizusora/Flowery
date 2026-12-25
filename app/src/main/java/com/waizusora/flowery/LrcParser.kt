package com.waizusora.flowery

import org.json.JSONArray
import org.w3c.dom.Node
import org.xml.sax.InputSource
import java.io.StringReader
import javax.xml.XMLConstants
import javax.xml.parsers.DocumentBuilderFactory

data class LyricWord(val timeMs: Long, val text: String)
data class LyricLine(
    val timeMs: Long,
    val text: String,
    val words: List<LyricWord> = emptyList(),
    val synchronized: Boolean = false
)

object LrcParser {
    fun parse(content: String): List<LyricLine> =
        parseEncoded(NativeAudio.nativeParseLrc(content))

    fun parsePlain(content: String): List<LyricLine> =
        parseEncoded(NativeAudio.nativeParsePlainLyrics(content))

    fun parseLyricsFile(content: String): List<LyricLine> =
        parseEncoded(NativeAudio.nativeParseLyricsFile(content))

    /** Normalize supported downloaded subtitle formats into the renderer's lyric model. */
    fun parseDownloaded(content: String, extension: String): List<LyricLine> =
        when (extension.lowercase().removePrefix(".")) {
            "txt" -> parsePlain(content)
            "lyricsfile.yaml" -> parseLyricsFile(content)
            "lrc" -> parse(content).ifEmpty { parsePlain(content) }
            "srt", "vtt" -> parseSubtitle(content)
            "ass", "ssa" -> parseAss(content)
            "ttml", "dfxp", "xml" -> parseTtml(content)
            "sami", "smi" -> parseSami(content)
            else -> parse(content).ifEmpty { parsePlain(content) }
        }

    private val subtitleTimestamp =
        Regex("""(?:(\d{1,2}):)?(\d{2}):(\d{2})[,.](\d{1,3})""")
    private val assTimestamp =
        Regex("""(\d{1,2}):(\d{2}):(\d{2})[.](\d{1,3})""")
    private val ttmlClock =
        Regex("""^(?:(\d{2,}):)?(\d{2}):(\d{2})(?:\.(\d+))?$""")
    private val ttmlFrames =
        Regex("""^(?:(\d{2,}):)?(\d{2}):(\d{2}):(\d+)(?:\.(\d+))?$""")
    private val ttmlOffset =
        Regex("""^(\d+(?:\.\d+)?)(h|m|s|ms|f|t)$""", RegexOption.IGNORE_CASE)

    private fun timestampMs(value: String, pattern: Regex): Long? {
        val match = pattern.find(value.trim()) ?: return null
        val hours = match.groupValues[1].takeIf { it.isNotEmpty() }?.toLongOrNull() ?: 0L
        val minutes = match.groupValues[2].toLongOrNull() ?: return null
        val seconds = match.groupValues[3].toLongOrNull() ?: return null
        val fractionText = match.groupValues[4]
        val fraction = fractionText.toLongOrNull() ?: return null
        if (minutes > 59 || seconds > 59) return null
        val milliseconds = when (fractionText.length) {
            1 -> fraction * 100L
            2 -> fraction * 10L
            else -> fraction
        }
        return hours * 3_600_000L + minutes * 60_000L + seconds * 1_000L + milliseconds
    }

    private fun decodeEntities(value: String): String {
        val named = value
            .replace("&nbsp;", " ")
            .replace("&amp;", "&")
            .replace("&lt;", "<")
            .replace("&gt;", ">")
            .replace("&quot;", "\"")
            .replace("&apos;", "'")
            .replace("&#39;", "'")
        return Regex("""&#(?:x([0-9a-fA-F]+)|(\d+));""").replace(named) { match ->
            val codePoint = match.groupValues[1].takeIf { it.isNotEmpty() }?.toIntOrNull(16)
                ?: match.groupValues[2].toIntOrNull()
            codePoint?.takeIf { Character.isValidCodePoint(it) }?.let { String(Character.toChars(it)) }
                ?: match.value
        }
    }

    private fun cleanSubtitleText(value: String): String =
        decodeEntities(value.replace(Regex("""(?i)<br\s*/?>"""), "\n")
            .replace(Regex("""<[^>]*>"""), ""))
            .trim()

    private fun parseSubtitle(content: String): List<LyricLine> {
        val normalized = content.removePrefix("\uFEFF").replace("\r\n", "\n").replace('\r', '\n')
        val result = mutableListOf<LyricLine>()
        for (block in normalized.split(Regex("""\n\s*\n"""))) {
            val lines = block.lines()
            val timingIndex = lines.indexOfFirst { "-->" in it }
            if (timingIndex < 0) continue
            val startText = lines[timingIndex].substringBefore("-->").trim()
            val start = timestampMs(startText, subtitleTimestamp) ?: continue
            val lyric = lines.drop(timingIndex + 1)
                .joinToString("\n") { cleanSubtitleText(it) }
                .trim()
            if (lyric.isNotEmpty()) result += LyricLine(start, lyric, synchronized = true)
        }
        return result.sortedBy { it.timeMs }
    }

    private fun parseAss(content: String): List<LyricLine> {
        val result = mutableListOf<LyricLine>()
        var eventFields: List<String>? = null
        var inEvents = false
        val normalized = content
            .removePrefix("\uFEFF")
            .replace("\u0000", "")
            .replace("\r\n", "\n")
            .replace('\r', '\n')

        for (rawLine in normalized.lineSequence()) {
            val line = rawLine.trim().removePrefix("\uFEFF")
            if (line.isEmpty() || line.startsWith(";")) continue

            if (line.startsWith("[") && line.endsWith("]")) {
                inEvents = line.equals("[Events]", ignoreCase = true)
                continue
            }

            // Some exporters omit the [Events] header. A Dialogue record is still
            // unambiguous enough to parse using the declared or standard event layout.
            if (!inEvents && !line.startsWith("Dialogue:", ignoreCase = true)) continue

            if (line.startsWith("Format:", ignoreCase = true)) {
                eventFields = line.substringAfter(':').split(',').map { it.trim().lowercase() }
                continue
            }
            if (!line.startsWith("Dialogue:", ignoreCase = true)) continue

            val format = eventFields ?: listOf(
                "layer", "start", "end", "style", "name",
                "marginl", "marginr", "marginv", "effect", "text"
            )
            val startIndex = format.indexOf("start")
            val textIndex = format.indexOf("text")
            if (startIndex < 0 || textIndex < 0 || textIndex != format.lastIndex) continue

            val fields = line.substringAfter(':').trim().split(',', limit = format.size)
            if (fields.size != format.size) continue

            val start = timestampMs(fields[startIndex].trim(), assTimestamp) ?: continue
            val lyric = fields[textIndex]
                .replace(Regex("""\{[^{}]*\}"""), "")
                .replace(Regex("""\\[Nn]"""), "\n")
                .replace("""\\h""", " ")
                .replace("""\\[{}]""", "")
                .trim()
            if (lyric.isNotEmpty()) result += LyricLine(start, lyric, synchronized = true)
        }
        return result.sortedBy { it.timeMs }
    }

    private fun parseTtmlTime(value: String, frameRate: Double, tickRate: Double): Long? {
        val input = value.trim()
        ttmlClock.matchEntire(input)?.let { match ->
            val hours = match.groupValues[1].toLongOrNull() ?: 0L
            val minutes = match.groupValues[2].toLongOrNull() ?: return null
            val seconds = match.groupValues[3].toLongOrNull() ?: return null
            if (minutes > 59 || seconds > 59) return null
            val fraction = match.groupValues[4].takeIf { it.isNotEmpty() }?.let { "0.$it".toDoubleOrNull() } ?: 0.0
            return ((hours * 3600L + minutes * 60L + seconds) * 1000.0 + fraction * 1000.0).toLong()
        }
        ttmlFrames.matchEntire(input)?.let { match ->
            val hours = match.groupValues[1].toLongOrNull() ?: 0L
            val minutes = match.groupValues[2].toLongOrNull() ?: return null
            val seconds = match.groupValues[3].toLongOrNull() ?: return null
            val frames = match.groupValues[4].toLongOrNull() ?: return null
            val subframes = match.groupValues[5].toLongOrNull() ?: 0L
            if (minutes > 59 || seconds > 59 || frameRate <= 0.0) return null
            val base = (hours * 3600L + minutes * 60L + seconds) * 1000.0
            return (base + (frames + subframes / 100.0) * 1000.0 / frameRate).toLong()
        }
        val offset = ttmlOffset.matchEntire(input) ?: return null
        val amount = offset.groupValues[1].toDoubleOrNull() ?: return null
        val milliseconds = when (offset.groupValues[2].lowercase()) {
            "h" -> amount * 3_600_000.0
            "m" -> amount * 60_000.0
            "s" -> amount * 1_000.0
            "ms" -> amount
            "f" -> amount * 1_000.0 / frameRate
            "t" -> amount * 1_000.0 / tickRate
            else -> return null
        }
        return milliseconds.takeIf { it.isFinite() && it >= 0.0 && it <= Long.MAX_VALUE }?.toLong()
    }

    private fun ttmlText(node: Node): String = buildString {
        fun appendNode(current: Node) {
            when (current.nodeType) {
                Node.TEXT_NODE, Node.CDATA_SECTION_NODE -> append(current.nodeValue.orEmpty())
                Node.ELEMENT_NODE -> {
                    if (current.localName.equals("br", ignoreCase = true) ||
                        current.nodeName.substringAfter(':').equals("br", ignoreCase = true)
                    ) {
                        append('\n')
                    } else {
                        val child = current.firstChild
                        var cursor = child
                        while (cursor != null) {
                            appendNode(cursor)
                            cursor = cursor.nextSibling
                        }
                    }
                }
            }
        }
        var child = node.firstChild
        while (child != null) {
            appendNode(child)
            child = child.nextSibling
        }
    }.replace(Regex("""[\t ]+"""), " ").trim()

    private fun parseTtml(content: String): List<LyricLine> {
        if (content.isBlank()) return emptyList()
        return runCatching {
            val factory = DocumentBuilderFactory.newInstance().apply {
                isNamespaceAware = true
                runCatching { setFeature(XMLConstants.FEATURE_SECURE_PROCESSING, true) }.fold(onSuccess = {}, onFailure = {})
                runCatching { setFeature("http://apache.org/xml/features/disallow-doctype-decl", true) }.fold(onSuccess = {}, onFailure = {})
                runCatching { setFeature("http://xml.org/sax/features/external-general-entities", false) }.fold(onSuccess = {}, onFailure = {})
                runCatching { setFeature("http://xml.org/sax/features/external-parameter-entities", false) }.fold(onSuccess = {}, onFailure = {})
                runCatching { setAttribute("http://javax.xml.XMLConstants/property/accessExternalDTD", "") }.fold(onSuccess = {}, onFailure = {})
                runCatching { setAttribute("http://javax.xml.XMLConstants/property/accessExternalSchema", "") }.fold(onSuccess = {}, onFailure = {})
            }
            val document = factory.newDocumentBuilder().parse(InputSource(StringReader(content.removePrefix("\uFEFF"))))
            val root = document.documentElement
            val frameRate = root.getAttribute("ttp:frameRate").toDoubleOrNull()
                ?: root.getAttribute("frameRate").toDoubleOrNull() ?: 30.0
            val tickRate = root.getAttribute("ttp:tickRate").toDoubleOrNull()
                ?: root.getAttribute("tickRate").toDoubleOrNull() ?: 1.0
            val paragraphs = mutableListOf<org.w3c.dom.Element>()
            fun collect(node: Node) {
                if (node.nodeType == Node.ELEMENT_NODE &&
                    (node.localName.equals("p", true) || node.nodeName.substringAfter(':').equals("p", true))
                ) paragraphs += node as org.w3c.dom.Element
                var child = node.firstChild
                while (child != null) {
                    collect(child)
                    child = child.nextSibling
                }
            }
            collect(root)
            var implicitCursor = 0L
            paragraphs.mapNotNull { paragraph ->
                val beginText = paragraph.getAttribute("begin")
                val begin = if (beginText.isNotBlank()) parseTtmlTime(beginText, frameRate, tickRate) ?: return@mapNotNull null else implicitCursor
                val duration = paragraph.getAttribute("dur").takeIf { it.isNotBlank() }
                    ?.let { parseTtmlTime(it, frameRate, tickRate) }
                val end = paragraph.getAttribute("end").takeIf { it.isNotBlank() }
                    ?.let { parseTtmlTime(it, frameRate, tickRate) }
                val text = ttmlText(paragraph)
                if (duration != null) implicitCursor = begin + duration
                else if (end != null) implicitCursor = end
                if (text.isBlank()) null else LyricLine(begin, text, synchronized = true)
            }.sortedBy { it.timeMs }
        }.getOrDefault(emptyList())
    }

    private fun parseSami(content: String): List<LyricLine> {
        val normalized = content.removePrefix("\uFEFF").replace("\r\n", "\n").replace('\r', '\n')
        val syncTags = Regex("""(?is)<sync\b([^>]*)>""").findAll(normalized).toList()
        val result = mutableListOf<LyricLine>()
        for (index in syncTags.indices) {
            val tag = syncTags[index]
            val attributes = tag.groupValues[1]
            val startText = Regex("""(?i)\bstart\s*=\s*["']?(\d+)""")
                .find(attributes)?.groupValues?.get(1) ?: continue
            val start = startText.toLongOrNull()?.takeIf { it >= 0L } ?: continue
            val blockEnd = syncTags.getOrNull(index + 1)?.range?.first ?: normalized.length
            val block = normalized.substring(tag.range.last + 1, blockEnd)
            val paragraphs = Regex("""(?is)<p\b[^>]*>(.*?)(?=<p\b|$)""")
                .findAll(block).map { cleanSubtitleText(it.groupValues[1]) }
                .filter { it.isNotBlank() && !it.replace("\u00a0", " ").isBlank() }
                .toList()
            val lyric = paragraphs.joinToString("\n").trim()
            if (lyric.isNotEmpty()) result += LyricLine(start, lyric, synchronized = true)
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
