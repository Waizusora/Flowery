package com.waizusora.flowery

/**
 * Stable identity for one playable queue entry.
 *
 * URI alone is insufficient because a single audio document can expose
 * multiple CUE segments or playlist virtual entries.
 */
internal data class PlaybackMetadataIdentity(
    val uri: String,
    val cueStartMs: Long,
    val cuePlaylist: String?,
    val playlistName: String?,
    val playlistOrder: Int?,
) {
    fun matches(active: PlaybackMetadataIdentity): Boolean =
        uri.isNotBlank() && this == active
}
