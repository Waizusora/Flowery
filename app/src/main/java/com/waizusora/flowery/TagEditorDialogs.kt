package com.waizusora.flowery

import androidx.compose.ui.res.stringResource

import android.graphics.BitmapFactory
import android.net.Uri
import android.util.Base64
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.Image
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.Modifier
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import androidx.compose.ui.unit.dp

private fun decodeArtworkPreview(encoded: String): androidx.compose.ui.graphics.ImageBitmap? {
    if (encoded.isBlank()) return null
    return runCatching {
        val bytes = decodeArtworkBase64(encoded)
        val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
        BitmapFactory.decodeByteArray(bytes, 0, bytes.size, bounds)
        require(bounds.outWidth > 0 && bounds.outHeight > 0)
        var sampleSize = 1
        while (bounds.outWidth / sampleSize > 320 || bounds.outHeight / sampleSize > 320) {
            sampleSize *= 2
        }
        val options = BitmapFactory.Options().apply { inSampleSize = sampleSize }
        BitmapFactory.decodeByteArray(bytes, 0, bytes.size, options)?.asImageBitmap()
    }.getOrNull()
}

@androidx.compose.runtime.Composable
internal fun TagInfoDialog(tag: AudioTag, replayGainSettings: ReplayGainPreferenceState, onDismiss: () -> Unit) {
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(stringResource(R.string.audio_file_information), color = MaterialTheme.colorScheme.onSurface) },
        containerColor = MaterialTheme.colorScheme.surface,
        titleContentColor = MaterialTheme.colorScheme.onSurface,
        textContentColor = MaterialTheme.colorScheme.onSurface,
        text = {
            Column(Modifier.verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                listOf(
                    "File" to tag.fileName, "Title" to tag.title, "Artist" to tag.artist,
                    "Album" to tag.album, "Album artist" to tag.albumArtist, "Genre" to tag.genre,
                    "Year" to tag.year, "Track" to tag.track, "Disc" to tag.disc,
                    "Composer" to tag.composer, "Comment" to tag.comment, "Tag type" to tag.tagType,
                    "Container" to tag.fileType, "Embedded lyrics" to tag.lyrics,
                    "Artwork" to if (tag.pictureBase64.isBlank()) "Not embedded" else tag.pictureMime,
                    "Tag writing" to if (tag.writable) "Supported by Lofty" else "Read-only for this format",
                    "Sample rate" to tag.sampleRate.takeIf { it > 0 }?.let { "$it Hz" }.orEmpty(),
                    "Bit depth" to tag.bitDepth.takeIf { it > 0 }?.let { "$it bit" }.orEmpty(),
                    "Channels" to tag.channels.takeIf { it > 0 }?.toString().orEmpty(),
                    "Bitrate" to tag.bitrateKbps.takeIf { it > 0 }?.let { "$it kbps" }.orEmpty(),
                    "Duration" to tag.durationMs.takeIf { it > 0 }?.let { "%d:%02d".format(it / 60000, (it / 1000) % 60) }.orEmpty(),
                    "ReplayGain track gain" to tag.replayGainTrackGain,
                    "ReplayGain track peak" to tag.replayGainTrackPeak,
                    "ReplayGain album gain" to tag.replayGainAlbumGain,
                    "ReplayGain album peak" to tag.replayGainAlbumPeak
                ).forEach { (label, value) ->
                    Text(label, style = MaterialTheme.typography.labelSmall, color = MaterialTheme.colorScheme.primary)
                    Text(value.ifBlank { "—" }, style = MaterialTheme.typography.bodyMedium,
                        color = MaterialTheme.colorScheme.onSurface)
                }
                val replayGainPlan = calculateReplayGainDisplay(tag, replayGainSettings)
                HorizontalDivider()
                Text(stringResource(R.string.replaygain_processing), style = MaterialTheme.typography.labelLarge, color = MaterialTheme.colorScheme.primary)
                Text("Selected mode: ${replayGainPlan.modeLabel}", style = MaterialTheme.typography.bodyMedium)
                Text("Effective gain: ${"%+.2f dB".format(java.util.Locale.ROOT, replayGainPlan.effectiveGainDb)}", style = MaterialTheme.typography.bodyMedium)
                Text(
                    "Peak protection: " + when {
                        replayGainPlan.modeLabel == "Off" -> "Not active (ReplayGain is Off)"
                        !replayGainPlan.clippingPreventionEnabled -> "Off"
                        !replayGainPlan.peakMetadataAvailable -> "Enabled, but no valid peak tag is available"
                        replayGainPlan.peakLimitApplied -> "Applied"
                        else -> "Enabled; no gain reduction required"
                    },
                    style = MaterialTheme.typography.bodyMedium
                )
                Text(
                    "ReplayGain is applied to Android AAudio playback only. USB Direct bypasses this processing.",
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant
                )
            }
        },
        confirmButton = { TextButton(onClick = onDismiss) { Text(stringResource(R.string.close)) } }
    )
}

@androidx.compose.runtime.Composable
internal fun TagEditorDialog(
    tag: AudioTag,
    isSaving: Boolean = false,
    onDismiss: () -> Unit,
    onSave: (AudioTag) -> Unit,
    onAddArtwork: (Uri, (ByteArray?, String?, String?) -> Unit) -> Unit,
    onSearchArtwork: (AudioTag, (ByteArray?, String?, String?) -> Unit) -> Unit
) {
    var title by remember(tag) { mutableStateOf(tag.title) }
    var artist by remember(tag) { mutableStateOf(tag.artist) }
    var album by remember(tag) { mutableStateOf(tag.album) }
    var albumArtist by remember(tag) { mutableStateOf(tag.albumArtist) }
    var genre by remember(tag) { mutableStateOf(tag.genre) }
    var year by remember(tag) { mutableStateOf(tag.year) }
    var track by remember(tag) { mutableStateOf(tag.track) }
    var disc by remember(tag) { mutableStateOf(tag.disc) }
    var composer by remember(tag) { mutableStateOf(tag.composer) }
    var comment by remember(tag) { mutableStateOf(tag.comment) }
    var lyrics by remember(tag) { mutableStateOf(tag.lyrics) }
    var pictureBase64 by remember(tag) { mutableStateOf(tag.pictureBase64) }
    var pictureMime by remember(tag) { mutableStateOf(tag.pictureMime) }
    var artworkBusy by remember { mutableStateOf(false) }
    var artworkStatus by remember { mutableStateOf("") }
    var showReadOnlyTagDialog by remember { mutableStateOf(false) }
    val artworkPicker = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
        if (uri != null) {
            artworkBusy = true
            artworkStatus = "Loading selected image…"
            onAddArtwork(uri) { bytes, mime, error ->
                artworkBusy = false
                if (bytes != null && mime != null) {
                    pictureBase64 = Base64.encodeToString(bytes, Base64.NO_WRAP)
                    pictureMime = mime
                    artworkStatus = "Artwork selected"
                } else {
                    artworkStatus = error ?: "Unable to load selected image"
                }
            }
        }
    }
    val artworkBitmap = remember(pictureBase64) { decodeArtworkPreview(pictureBase64) }

    Dialog(
        onDismissRequest = onDismiss,
        properties = DialogProperties(usePlatformDefaultWidth = false)
    ) {
        Surface(
            modifier = Modifier.fillMaxWidth(0.92f).heightIn(min = 360.dp, max = 600.dp),
            shape = RoundedCornerShape(28.dp),
            color = MaterialTheme.colorScheme.surface
        ) {
            Column(
                modifier = Modifier.fillMaxSize().padding(horizontal = 22.dp, vertical = 18.dp)
            ) {
                Column(
                    modifier = Modifier.weight(1f).verticalScroll(rememberScrollState()),
                    verticalArrangement = Arrangement.spacedBy(10.dp)
                ) {
                    Text(stringResource(R.string.album_art), style = MaterialTheme.typography.labelLarge, color = MaterialTheme.colorScheme.primary)
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(12.dp)
                    ) {
                        if (artworkBitmap != null) {
                            Image(
                                bitmap = artworkBitmap,
                                contentDescription = "Album artwork preview",
                                modifier = Modifier.size(104.dp),
                                contentScale = ContentScale.Crop
                            )
                        } else {
                            Surface(
                                modifier = Modifier.size(104.dp),
                                shape = RoundedCornerShape(12.dp),
                                color = MaterialTheme.colorScheme.surfaceVariant
                            ) {
                                Box(contentAlignment = Alignment.Center) {
                                    Text(stringResource(R.string.no_artwork), style = MaterialTheme.typography.labelSmall)
                                }
                            }
                        }
                        Column(modifier = Modifier.weight(1f)) {
                            Row(horizontalArrangement = Arrangement.spacedBy(4.dp)) {
                                TextButton(
                                    enabled = !artworkBusy,
                                    onClick = { artworkPicker.launch(arrayOf("image/*")) }
                                ) { Text(stringResource(R.string.add)) }
                                TextButton(
                                    enabled = !artworkBusy && pictureBase64.isNotBlank(),
                                    onClick = {
                                        pictureBase64 = ""
                                        pictureMime = ""
                                        artworkStatus = "Artwork will be removed when saved"
                                    }
                                ) { Text(stringResource(R.string.remove)) }
                            }
                            TextButton(
                                enabled = !artworkBusy && album.isNotBlank() &&
                                    (albumArtist.isNotBlank() || artist.isNotBlank()),
                                onClick = {
                                    artworkBusy = true
                                    artworkStatus = "Searching MusicBrainz and Cover Art Archive…"
                                    onSearchArtwork(
                                        tag.copy(album = album, albumArtist = albumArtist, artist = artist)
                                    ) { bytes, mime, error ->
                                        artworkBusy = false
                                        if (bytes != null && mime != null) {
                                            pictureBase64 = Base64.encodeToString(bytes, Base64.NO_WRAP)
                                            pictureMime = mime
                                            artworkStatus = "Album artwork downloaded"
                                        } else {
                                            artworkStatus = error ?: "No album artwork found"
                                        }
                                    }
                                }
                            ) { Text(if (artworkBusy) "Searching…" else "Search") }
                        }
                    }
                    if (artworkStatus.isNotBlank()) {
                        Text(artworkStatus, style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant)
                    }
                    TagEditorField("Title", title) { title = it }
                    TagEditorField("Artist", artist) { artist = it }
                    TagEditorField("Album", album) { album = it }
                    TagEditorField("Album artist", albumArtist) { albumArtist = it }
                    TagEditorField("Genre", genre) { genre = it }
                    TagEditorField("Year / release date", year) { year = it }
                    TagEditorField("Track number", track) { track = it }
                    TagEditorField("Disc number", disc) { disc = it }
                    TagEditorField("Composer", composer) { composer = it }
                    TagEditorField("Comment", comment, singleLine = false) { comment = it }
                    TagEditorField("Lyrics", lyrics, singleLine = false) { lyrics = it }
                    Text(
                        "Artwork is embedded as the front cover. Unsupported image data or read-only tag formats will be rejected when saving.",
                        style = MaterialTheme.typography.labelSmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant
                    )
                }
                Row(
                    modifier = Modifier.fillMaxWidth().padding(top = 12.dp),
                    horizontalArrangement = Arrangement.End,
                    verticalAlignment = Alignment.CenterVertically
                ) {
                    TextButton(onClick = onDismiss, enabled = !isSaving) { Text(stringResource(R.string.cancel)) }
                    TextButton(
                        enabled = !isSaving,
                        onClick = {
                            if (!tag.writable) {
                                showReadOnlyTagDialog = true
                            } else onSave(tag.copy(
                                title = title, artist = artist, album = album, albumArtist = albumArtist,
                                genre = genre, year = year, track = track, disc = disc,
                                composer = composer, comment = comment, lyrics = lyrics,
                                pictureBase64 = pictureBase64, pictureMime = pictureMime
                            ))
                        }
                    ) { Text(if (isSaving) "Saving…" else "Save") }
                }
            }
        }
    }
    if (showReadOnlyTagDialog) {
        AlertDialog(
            onDismissRequest = { showReadOnlyTagDialog = false },
            title = { Text(stringResource(R.string.read_only_tag)) },
            confirmButton = {
                TextButton(onClick = { showReadOnlyTagDialog = false }) {
                    Text(stringResource(R.string.ok))
                }
            },
            containerColor = MaterialTheme.colorScheme.surface,
            titleContentColor = MaterialTheme.colorScheme.onSurface
        )
    }

}

@androidx.compose.runtime.Composable
internal fun TagEditorField(
    label: String,
    value: String,
    singleLine: Boolean = true,
    onValueChange: (String) -> Unit
) {
    OutlinedTextField(
        value = value,
        onValueChange = onValueChange,
        label = { Text(label) },
        modifier = Modifier.fillMaxWidth(),
        singleLine = singleLine
    )
}
