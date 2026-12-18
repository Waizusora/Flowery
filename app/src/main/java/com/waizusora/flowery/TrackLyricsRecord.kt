package com.waizusora.flowery

import java.security.MessageDigest

internal data class TrackLyricsRecord(
    val source: String,
    val format: String,
    val content: String,
    val synchronized: Boolean,
    val contentHash: String,
    val sourceUri: String? = null,
    val lastModifiedMs: Long? = null,
) {
    init {
        require(source == SOURCE_EMBEDDED || source == SOURCE_SIDECAR) { "Unsupported lyrics source." }
        require(format.matches(Regex("[a-z0-9]{1,16}"))) { "Invalid lyrics format." }
        require(content.toByteArray(Charsets.UTF_8).size <= LyricsInputLimits.MAX_LYRICS_BYTES) {
            "Lyrics content exceeds the 2 MiB index limit."
        }
    }

    companion object {
        const val SOURCE_EMBEDDED = "embedded"
        const val SOURCE_SIDECAR = "sidecar"

        fun create(
            source: String,
            format: String,
            content: String,
            synchronized: Boolean,
            sourceUri: String? = null,
            lastModifiedMs: Long? = null,
        ): TrackLyricsRecord {
            val digest = MessageDigest.getInstance("SHA-256")
                .digest(content.toByteArray(Charsets.UTF_8))
                .joinToString("") { byte -> "%02x".format(byte) }
            return TrackLyricsRecord(source, format.lowercase(), content, synchronized, digest, sourceUri, lastModifiedMs)
        }
    }
}
