package com.waizusora.flowery

/**
 * The metadata fields that the native writer promises to preserve on a read-back.
 * Kept separate from AudioTag so this comparison can be tested on the JVM without
 * Android Uri or framework dependencies.
 */
internal data class TagReadbackFields(
    val title: String,
    val artist: String,
    val album: String,
    val albumArtist: String,
    val genre: String,
    val year: String,
    val track: String,
    val disc: String,
    val comment: String,
    val composer: String,
    val lyrics: String,
    val pictureBase64: String,
)

internal fun AudioTag.toTagReadbackFields() = TagReadbackFields(
    title = title,
    artist = artist,
    album = album,
    albumArtist = albumArtist,
    genre = genre,
    year = year,
    track = track,
    disc = disc,
    comment = comment,
    composer = composer,
    lyrics = lyrics,
    pictureBase64 = pictureBase64,
)

internal fun tagReadbackMismatches(
    expected: TagReadbackFields,
    actual: TagReadbackFields,
): List<String> {
    fun normalize(value: String): String =
        value.trim().replace("\\r\\n", "\\n").replace('\\r', '\\n')

    return buildList {
        if (normalize(actual.title) != normalize(expected.title)) add("Title")
        if (normalize(actual.artist) != normalize(expected.artist)) add("Artist")
        if (normalize(actual.album) != normalize(expected.album)) add("Album")
        if (normalize(actual.albumArtist) != normalize(expected.albumArtist)) add("Album artist")
        if (normalize(actual.genre) != normalize(expected.genre)) add("Genre")
        if (normalize(actual.year) != normalize(expected.year)) add("Year")
        if (normalize(actual.track) != normalize(expected.track)) add("Track")
        if (normalize(actual.disc) != normalize(expected.disc)) add("Disc")
        if (normalize(actual.comment) != normalize(expected.comment)) add("Comment")
        if (normalize(actual.composer) != normalize(expected.composer)) add("Composer")
        if (normalize(actual.lyrics) != normalize(expected.lyrics)) add("Lyrics")
        // Empty input means "remove the front cover"; other typed pictures may
        // intentionally remain, so only verify exact bytes when a new cover was sent.
        if (expected.pictureBase64.isNotBlank() &&
            actual.pictureBase64.trim() != expected.pictureBase64.trim()
        ) {
            add("Album artwork")
        }
    }
}
