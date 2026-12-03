package com.waizusora.flowery

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.gestures.detectDragGestures
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.input.pointer.consume
import androidx.compose.ui.semantics.ProgressBarRangeInfo
import androidx.compose.ui.semantics.progressBarRangeInfo
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.compose.material3.MaterialTheme

/**
 * Lightweight theme-aware seek bar. The shooting-star marker is drawn on the
 * Canvas, so playback progress does not allocate animated composables or run
 * a separate animation clock.
 */
@Composable
internal fun ShootingStarSeekBar(
    positionMs: Long,
    durationMs: Long,
    onSeek: (Long) -> Unit,
    modifier: Modifier = Modifier,
) {
    val trackColor = MaterialTheme.colorScheme.outlineVariant
    val progressColor = MaterialTheme.colorScheme.primary
    val safeDuration = durationMs.coerceAtLeast(0L)
    val fraction = if (safeDuration > 0L) {
        positionMs.coerceIn(0L, safeDuration).toFloat() / safeDuration.toFloat()
    } else 0f

    Canvas(
        modifier = modifier
            .fillMaxWidth()
            .height(40.dp)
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
                        change.consume()
                        if (safeDuration > 0L && size.width > 0) {
                            val target = (change.position.x / size.width).coerceIn(0f, 1f)
                            onSeek((target * safeDuration).toLong())
                        }
                    }
                )
            }
            .semantics {
                progressBarRangeInfo = ProgressBarRangeInfo(fraction, 0f..1f)
            }
    ) {
        val horizontalInset = 12.dp.toPx()
        val startX = horizontalInset
        val endX = (size.width - horizontalInset).coerceAtLeast(startX)
        val centerY = size.height / 2f
        val progressX = startX + (endX - startX) * fraction
        val strokeWidth = 4.dp.toPx()

        drawLine(
            color = trackColor,
            start = Offset(startX, centerY),
            end = Offset(endX, centerY),
            strokeWidth = strokeWidth,
            cap = StrokeCap.Round
        )
        if (progressX > startX) {
            drawLine(
                color = progressColor,
                start = Offset(startX, centerY),
                end = Offset(progressX, centerY),
                strokeWidth = strokeWidth,
                cap = StrokeCap.Round
            )
        }

        val starRadius = 5.dp.toPx()
        val glowRadius = 8.dp.toPx()
        val starCenter = Offset(progressX, centerY)
        drawCircle(progressColor.copy(alpha = 0.16f), glowRadius, starCenter)
        drawLine(
            color = progressColor.copy(alpha = 0.72f),
            start = Offset(progressX - 15.dp.toPx(), centerY + 2.dp.toPx()),
            end = Offset(progressX - 3.dp.toPx(), centerY),
            strokeWidth = 1.5.dp.toPx(),
            cap = StrokeCap.Round
        )
        val star = Path().apply {
            moveTo(progressX, centerY - starRadius)
            lineTo(progressX + starRadius * 0.28f, centerY - starRadius * 0.28f)
            lineTo(progressX + starRadius, centerY)
            lineTo(progressX + starRadius * 0.28f, centerY + starRadius * 0.28f)
            lineTo(progressX, centerY + starRadius)
            lineTo(progressX - starRadius * 0.28f, centerY + starRadius * 0.28f)
            lineTo(progressX - starRadius, centerY)
            lineTo(progressX - starRadius * 0.28f, centerY - starRadius * 0.28f)
            close()
        }
        drawPath(star, progressColor)
        drawCircle(
            color = MaterialTheme.colorScheme.onPrimary,
            radius = 1.25.dp.toPx(),
            center = starCenter
        )
    }
}
