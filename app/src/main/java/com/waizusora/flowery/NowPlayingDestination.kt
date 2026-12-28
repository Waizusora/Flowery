package com.waizusora.flowery

import androidx.compose.ui.res.stringResource

import android.graphics.Bitmap
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.Image
import androidx.compose.foundation.basicMarquee
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.*
import androidx.compose.material3.*
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

@OptIn(ExperimentalFoundationApi::class)
@Composable
internal fun NowPlayingDestination(
    foreground: Color,
    muted: Color,
    lyricsVisible: Boolean,
    lyricListState: LazyListState,
    lyrics: List<LyricLine>,
    activeLyricIndex: Int,
    lyricsPositionMs: Long,
    currentTag: AudioTag?,
    albumArtBytes: ByteArray?,
    displayTitle: String,
    displayArtist: String,
    selectedTrack: AudioTrackItem?,
    shuffleEnabled: Boolean,
    isPlaying: Boolean,
    repeatMode: Int,
    positionMs: Long,
    durationMs: Long,
    status: String,
    outputRoute: String,
    outputRouteName: String,
    onShuffle: () -> Unit,
    onPrevious: () -> Unit,
    onTogglePlayback: () -> Unit,
    onNext: () -> Unit,
    onRepeat: () -> Unit,
    onSeek: (Long) -> Unit,
    onInspect: (AudioTrackItem) -> Unit,
    onEdit: () -> Unit,
    onSearchLyrics: () -> Unit
 ) {
            Card(Modifier.fillMaxWidth().aspectRatio(1f), shape = RoundedCornerShape(28.dp),
                colors = CardDefaults.cardColors(
                    containerColor = if (lyricsVisible) MaterialTheme.colorScheme.primaryContainer else foreground.copy(alpha = .08f)
                )) {
                Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
                    if (lyricsVisible) {
                        Column(Modifier.fillMaxSize().padding(horizontal = 12.dp, vertical = 10.dp),
                            horizontalAlignment = Alignment.CenterHorizontally) {
                            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.End) {
                                TextButton(onClick = onSearchLyrics) {
                                    Icon(Icons.Default.Search, contentDescription = null)
                                    Spacer(Modifier.width(4.dp))
                                    Text(stringResource(R.string.search_lyric))
                                }
                            }
                            if (lyrics.isEmpty()) {
                                Box(Modifier.weight(1f).fillMaxWidth(), contentAlignment = Alignment.Center) {
                                    Text(stringResource(R.string.no_lyrics_loaded), color = MaterialTheme.colorScheme.onPrimaryContainer, textAlign = TextAlign.Center)
                                }
                            } else {
                                BoxWithConstraints(
                                    modifier = Modifier.weight(1f).fillMaxWidth()
                                ) {
                                    val edgeSpace = ((maxHeight - 88.dp) / 2).coerceAtLeast(0.dp)
                                    LazyColumn(
                                        state = lyricListState,
                                        modifier = Modifier.fillMaxSize(),
                                        horizontalAlignment = Alignment.CenterHorizontally,
                                        contentPadding = PaddingValues(vertical = edgeSpace)
                                    ) {
                                    itemsIndexed(lyrics, key = { index, line -> "${line.timeMs}-$index" }) { index, line ->
                                        val active = index == activeLyricIndex
                                        val activeWordIndex = if (active) LrcParser.currentWordIndex(line, lyricsPositionMs) else -1
                                        val wordHighlightColor = MaterialTheme.colorScheme.primary
                                        val lyricText = buildAnnotatedString {
                                            if (line.words.isEmpty()) {
                                                append(line.text.ifBlank { "♪" })
                                            } else {
                                                line.words.forEachIndexed { wordIndex, word ->
                                                    if (wordIndex == activeWordIndex) {
                                                        withStyle(SpanStyle(color = wordHighlightColor, fontWeight = FontWeight.ExtraBold)) {
                                                            append(word.text)
                                                        }
                                                    } else append(word.text)
                                                }
                                            }
                                        }
                                        Box(
                                            modifier = Modifier.fillMaxWidth().heightIn(min = 88.dp),
                                            contentAlignment = Alignment.Center
                                        ) {
                                            Text(
                                                lyricText,
                                                color = MaterialTheme.colorScheme.onPrimaryContainer.copy(alpha = if (active) 1f else 0.58f),
                                                fontWeight = if (active) FontWeight.Bold else FontWeight.Normal,
                                                fontSize = if (active) 23.sp else 18.sp,
                                                lineHeight = if (active) 30.sp else 25.sp,
                                                textAlign = TextAlign.Center,
                                                modifier = Modifier.fillMaxWidth().padding(horizontal = 16.dp)
                                            )
                                        }
                                    }
                                }
                                }
                            }
                        }
                    } else {
                        NowPlayingArtwork(
                            encodedBytes = albumArtBytes,
                            embeddedArtworkBase64 = currentTag?.pictureBase64,
                            modifier = Modifier.fillMaxSize(),
                            placeholderTint = muted
                        )
                    }
                }
            }
            Column(Modifier.fillMaxWidth().padding(8.dp),
                horizontalAlignment = Alignment.CenterHorizontally) {
                Text(displayTitle.ifBlank { selectedTrack?.title ?: stringResource(R.string.nothing_playing) },
                    Modifier.fillMaxWidth().basicMarquee(iterations = Int.MAX_VALUE), color = foreground,
                    style = MaterialTheme.typography.headlineSmall, fontWeight = FontWeight.SemiBold,
                    textAlign = TextAlign.Center, maxLines = 1)
                Text(displayArtist.ifBlank { stringResource(R.string.unknown_artist) },
                    Modifier.fillMaxWidth().basicMarquee(iterations = Int.MAX_VALUE), color = muted,
                    style = MaterialTheme.typography.titleMedium, textAlign = TextAlign.Center, maxLines = 1)
            }
            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceEvenly, verticalAlignment = Alignment.CenterVertically) {
                IconButton(onClick = onShuffle) { Icon(Icons.Default.Shuffle, stringResource(R.string.shuffle), tint = if (shuffleEnabled) MaterialTheme.colorScheme.primary else foreground) }
                IconButton(onClick = onPrevious) { Icon(Icons.Default.SkipPrevious, stringResource(R.string.previous), tint = foreground, modifier = Modifier.size(30.dp)) }
                IconButton(onClick = onTogglePlayback, Modifier.size(76.dp).background(foreground.copy(alpha = .13f), RoundedCornerShape(40.dp))) {
                    Icon(if (isPlaying) Icons.Default.Pause else Icons.Default.PlayArrow, stringResource(R.string.play_or_pause), tint = foreground, modifier = Modifier.size(46.dp))
                }
                IconButton(onClick = onNext) { Icon(Icons.Default.SkipNext, stringResource(R.string.next), tint = foreground, modifier = Modifier.size(30.dp)) }
                IconButton(onClick = onRepeat) { Icon(if (repeatMode == 2) Icons.Default.RepeatOne else Icons.Default.Repeat,
                    "Repeat", tint = if (repeatMode == 0) foreground else MaterialTheme.colorScheme.primary) }
            }
            if (selectedTrack != null) {
                NowPlayingSeekBar(
                    positionMs = positionMs,
                    durationMs = durationMs,
                    onSeek = onSeek,
                    modifier = Modifier.fillMaxWidth()
                )
                Row(
                    Modifier.fillMaxWidth(),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.Center
                ) {
                    IconButton(
                        onClick = { selectedTrack.let(onInspect) },
                        modifier = Modifier.size(40.dp)
                    ) {
                        Icon(Icons.Default.Info, stringResource(R.string.file_information), tint = MaterialTheme.colorScheme.primary,
                            modifier = Modifier.size(30.dp))
                    }
                    Text(
                        "${formatPlaybackTime(positionMs)} / ${formatPlaybackTime(durationMs)}",
                        color = foreground,
                        modifier = Modifier.weight(1f),
                        textAlign = TextAlign.Center
                    )
                    IconButton(
                        onClick = onEdit,
                        modifier = Modifier.size(40.dp)
                    ) {
                        Icon(Icons.Default.Edit, stringResource(R.string.edit_audio_tags), tint = MaterialTheme.colorScheme.primary,
                            modifier = Modifier.size(30.dp))
                    }
                }
            }
}



@Composable
private fun NowPlayingArtwork(
    encodedBytes: ByteArray?,
    embeddedArtworkBase64: String?,
    modifier: Modifier = Modifier,
    placeholderTint: Color
) {
    BoxWithConstraints(modifier = modifier, contentAlignment = Alignment.Center) {
        val targetSizePx = with(LocalDensity.current) { maxWidth.roundToPx() }.coerceAtLeast(1)
        var bitmap by remember { mutableStateOf<Bitmap?>(null) }

        LaunchedEffect(encodedBytes, embeddedArtworkBase64, targetSizePx) {
            val hasArtwork = encodedBytes?.isNotEmpty() == true || !embeddedArtworkBase64.isNullOrBlank()
            if (!hasArtwork) {
                bitmap = null
            } else {
                val decoded = withContext(Dispatchers.IO) {
                    val originalArtwork = embeddedArtworkBase64?.takeIf { it.isNotBlank() }?.let {
                        runCatching { decodeArtworkBase64(it) }.getOrNull()
                    }
                    originalArtwork?.let { NowPlayingArtworkLoader.decode(it, targetSizePx) }
                        ?: encodedBytes?.let { NowPlayingArtworkLoader.decode(it, targetSizePx) }
                }
                bitmap = decoded
            }
        }

        val displayedBitmap = bitmap
        if (displayedBitmap != null) {
            Image(
                bitmap = displayedBitmap.asImageBitmap(),
                contentDescription = stringResource(R.string.album_artwork),
                modifier = Modifier.fillMaxSize(),
                contentScale = ContentScale.Fit
            )
        } else {
            Icon(Icons.Default.MusicNote, stringResource(R.string.no_artwork), tint = placeholderTint,
                modifier = Modifier.size(80.dp))
        }
    }
}
