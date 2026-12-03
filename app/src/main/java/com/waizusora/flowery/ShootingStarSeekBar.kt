package com.waizusora.flowery

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.gestures.detectDragGestures
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.semantics.ProgressBarRangeInfo
import androidx.compose.ui.semantics.progressBarRangeInfo
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp

/**
 * Theme-aware duration seek bar for Now Playing.
 *
 * Draws a thin track with a circular thumb so light and dark schemes stay
 * readable without allocating animated composables. Time labels and the rest
 * of the Now Playing chrome remain the responsibility of the parent layout.
 */
@Composable
internal fun ShootingStarSeekBar(
    positionMs: Long,
    durationMs: Long,
    onSeek: (Long) -> Unit,
    modifier: Modifier = Modifier,
) {
    val trackColor = MaterialTheme.colorScheme.outlineVariant
    val progressColor = MaterialTheme.colorScheme.onSurface
    val thumbColor = MaterialTheme.colorScheme.onSurface
    val thumbBorderColor = MaterialTheme.colorScheme.surface
    val safeDuration = durationMs.coerceAtLeast(0L)
    val fraction = if (safeDuration > 0L) {
        positionMs.coerceIn(0L, safeDuration).toFloat() / safeDuration.toFloat()
    } else {
        0f
    }

    Canvas(
        modifier = modifier
            .fillMaxWidth()
            .height(36.dp)
            .pointerInput(safeDuration, onSeek) {
                detectTapGestures { offset ->
                    if (safeDuration > 0L && size.width > 0) {
                        val target = (offset.x / size.width).coerceIn(0f, 1f)
                        onSeek((target * safeDuration).toLong())
                    }
                }
            }
            .pointerInput(safeDuration, onSeek) {
                detectDragGestures(
                    onDragStart = { offset ->
                        if (safeDuration > 0L && size.width > 0) {
                            val target = (offset.x / size.width).coerceIn(0f, 1f)
                            onSeek((target * safeDuration).toLong())
                        }
                    },
                    onDrag = { change, _ ->
                        if (safeDuration > 0L && size.width > 0) {
                            val target = (change.position.x / size.width).coerceIn(0f, 1f)
                            onSeek((target * safeDuration).toLong())
                            change.consume()
                        }
                    },
                )
            }
            .semantics {
                progressBarRangeInfo = ProgressBarRangeInfo(fraction, 0f..1f)
            },
    ) {
        val centerY = size.height / 2f
        val thumbRadius = 6.dp.toPx()
        val trackStroke = 3.dp.toPx()
        // Inset so the thumb stays fully visible at 0% and 100%.
        val startX = thumbRadius
        val endX = (size.width - thumbRadius).coerceAtLeast(startX)
        val progressX = startX + (endX - startX) * fraction

        drawLine(
            color = trackColor,
            start = Offset(startX, centerY),
            end = Offset(endX, centerY),
            strokeWidth = trackStroke,
            cap = StrokeCap.Round,
        )
        if (progressX > startX) {
            drawLine(
                color = progressColor,
                start = Offset(startX, centerY),
                end = Offset(progressX, centerY),
                strokeWidth = trackStroke,
                cap = StrokeCap.Round,
            )
        }
        // Soft border keeps the thumb visible on both light and dark tracks.
        drawCircle(color = thumbBorderColor, radius = thumbRadius + 1.5.dp.toPx(), center = Offset(progressX, centerY))
        drawCircle(color = thumbColor, radius = thumbRadius, center = Offset(progressX, centerY))
    }
}
