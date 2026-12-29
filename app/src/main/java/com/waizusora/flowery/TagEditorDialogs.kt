package com.waizusora.flowery

import androidx.compose.ui.res.stringResource
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalConfiguration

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
                    "File" to tag.fileName, stringResource(R.string.tag_title) to tag.title, stringResource(R.string.tag_artist) to tag.artist,
                    "Album" to tag.album, stringResource(R.string.album_artist) to tag.albumArtist, "Genre" to tag.genre,
                    stringResource(R.string.year) to tag.year, stringResource(R.string.track) to tag.track, stringResource(R.string.disc) to tag.disc,
                    stringResource(R.string.composer) to tag.composer, stringResource(R.string.comment) to tag.comment, stringResource(R.string.tag_type) to tag.tagType,
                    stringResource(R.string.container) to tag.fileType, stringResource(R.string.embedded_lyrics) to tag.lyrics,
                    stringResource(R.string.artwork) to if (tag.pictureBase64.isBlank()) stringResource(R.string.not_embedded) else tag.pictureMime,
                    stringResource(R.string.tag_writing) to if (tag.writable) stringResource(R.string.supported_by_lofty) else stringResource(R.string.read_only_for_format),
                    "Sample rate" to tag.sampleRate.takeIf { it > 0 }?.let { "$it Hz" }.orEmpty(),
                    "Bit depth" to tag.bitDepth.takeIf { it > 0 }?.let { "$it bit" }.orEmpty(),
                    "Channels" to tag.channels.takeIf { it > 0 }?.toString().orEmpty(),
                    "Bitrate" to tag.bitrateKbps.takeIf { it > 0 }?.let { "$it kbps" }.orEmpty(),
                    "Duration" to tag.durationMs.takeIf { it > 0 }?.let { "%d:%02d".format(it / 60000, (it / 1000) % 60) }.orEmpty(),
                    stringResource(R.string.replaygain_track_gain) to tag.replayGainTrackGain,
                    stringResource(R.string.replaygain_track_peak) to tag.replayGainTrackPeak,
                    stringResource(R.string.replaygain_album_gain) to tag.replayGainAlbumGain,
                    stringResource(R.string.replaygain_album_peak) to tag.replayGainAlbumPeak
                ).forEach { (label, value) ->
                    Text(label, style = MaterialTheme.typography.labelSmall, color = MaterialTheme.colorScheme.primary)
                    Text(value.ifBlank { "—" }, style = MaterialTheme.typography.bodyMedium,
                        color = MaterialTheme.colorScheme.onSurface)
                }
                val replayGainPlan = calculateReplayGainDisplay(tag, replayGainSettings)
                HorizontalDivider()
                Text(stringResource(R.string.replaygain_processing), style = MaterialTheme.typography.labelLarge, color = MaterialTheme.colorScheme.primary)
                Text(stringResource(R.string.selected_mode_format, replayGainPlan.modeLabel), style = MaterialTheme.typography.bodyMedium)
                Text(stringResource(R.string.effective_gain_format, "%+.2f dB".format(java.util.Locale.ROOT, replayGainPlan.effectiveGainDb)), style = MaterialTheme.typography.bodyMedium)
                Text(
                    stringResource(R.string.peak_protection_format, when {
                        replayGainPlan.modeLabel == "Off" -> stringResource(R.string.not_active_replaygain_off)
                        !replayGainPlan.clippingPreventionEnabled -> stringResource(R.string.off)
                        !replayGainPlan.peakMetadataAvailable -> stringResource(R.string.enabled_no_valid_peak)
                        replayGainPlan.peakLimitApplied -> stringResource(R.string.applied)
                        else -> stringResource(R.string.enabled_no_gain_reduction)
                    }),
                    style = MaterialTheme.typography.bodyMedium
                )
                Text(
                    stringResource(R.string.replaygain_android_aaudio_only),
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
    val context = LocalContext.current
    val configuration = LocalConfiguration.current
    val resourceContext = remember(context, configuration) { context.createConfigurationContext(configuration) }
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
            artworkStatus = resourceContext.getString(R.string.loading_selected_image)
            onAddArtwork(uri) { bytes, mime, error ->
                artworkBusy = false
                if (bytes != null && mime != null) {
                    pictureBase64 = Base64.encodeToString(bytes, Base64.NO_WRAP)
                    pictureMime = mime
                    artworkStatus = resourceContext.getString(R.string.artwork_selected)
                } else {
                    artworkStatus = error ?: resourceContext.getString(R.string.unable_to_load_selected_image)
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
                                contentDescription = stringResource(R.string.album_artwork_preview),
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
                                        artworkStatus = resourceContext.getString(R.string.artwork_removed_when_saved)
                                    }
                                ) { Text(stringResource(R.string.remove)) }
                            }
                            TextButton(
                                enabled = !artworkBusy && album.isNotBlank() &&
                                    (albumArtist.isNotBlank() || artist.isNotBlank()),
                                onClick = {
                                    artworkBusy = true
                                    artworkStatus = resourceContext.getString(R.string.searching_artwork_sources)
                                    onSearchArtwork(
                                        tag.copy(album = album, albumArtist = albumArtist, artist = artist)
                                    ) { bytes, mime, error ->
                                        artworkBusy = false
                                        if (bytes != null && mime != null) {
                                            pictureBase64 = Base64.encodeToString(bytes, Base64.NO_WRAP)
                                            pictureMime = mime
                                            artworkStatus = resourceContext.getString(R.string.album_artwork_downloaded)
                                        } else {
                                            artworkStatus = error ?: resourceContext.getString(R.string.no_album_artwork_found)
                                        }
                                    }
                                }
                            ) { Text(if (artworkBusy) stringResource(R.string.searching) else stringResource(R.string.search)) }
                        }
                    }
                    if (artworkStatus.isNotBlank()) {
                        Text(artworkStatus, style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant)
                    }
                    TagEditorField(stringResource(R.string.tag_title), title) { title = it }
                    TagEditorField(stringResource(R.string.tag_artist), artist) { artist = it }
                    TagEditorField("Album", album) { album = it }
                    TagEditorField(stringResource(R.string.album_artist), albumArtist) { albumArtist = it }
                    TagEditorField("Genre", genre) { genre = it }
                    TagEditorField(stringResource(R.string.year_release_date), year) { year = it }
                    TagEditorField(stringResource(R.string.track_number), track) { track = it }
                    TagEditorField(stringResource(R.string.disc_number), disc) { disc = it }
                    TagEditorField(stringResource(R.string.composer), composer) { composer = it }
                    TagEditorField(stringResource(R.string.comment), comment, singleLine = false) { comment = it }
                    TagEditorField(stringResource(R.string.lyrics), lyrics, singleLine = false) { lyrics = it }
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
                    ) { Text(if (isSaving) stringResource(R.string.saving) else stringResource(R.string.save)) }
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
