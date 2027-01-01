package dev.kyleus.sona.ui.components

import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.RepeatMode
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.gestures.detectHorizontalDragGestures
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.unit.dp
import dev.kyleus.sona.model.HeroWaveStyle
import dev.kyleus.sona.model.SeekBarStyle
import dev.kyleus.sona.model.VisualizerStyle
import kotlin.math.PI
import kotlin.math.abs
import kotlin.math.cos
import kotlin.math.hypot
import kotlin.math.sin
import kotlin.random.Random

/**
 * Interactive 6-style Seek Bar matching Sona Desktop 1:1:
 * Classic Line / Track Waveform / Capsule / Live Wavy / Equalizer Bars / Segmented.
 */
@Composable
fun SonaSeekBar(
    fraction: Float,
    style: SeekBarStyle,
    trackId: String,
    isPlaying: Boolean,
    reduceAnimations: Boolean,
    activeColor: Color,
    inactiveColor: Color,
    onScrub: (Float) -> Unit,
    onScrubFinished: (Float) -> Unit,
    modifier: Modifier = Modifier,
) {
    val clamped = fraction.coerceIn(0f, 1f)
    val bars = remember(trackId) {
        val rng = Random(trackId.hashCode())
        FloatArray(56) { idx ->
            val env = sin(idx / 55f * PI).toFloat().coerceAtLeast(0.22f)
            (0.22f + rng.nextFloat() * 0.78f * env).coerceIn(0.18f, 1f)
        }
    }

    val needsWaveAnim = isPlaying && !reduceAnimations &&
        (style == SeekBarStyle.WAVY || style == SeekBarStyle.EQUALIZER)
    val phase = if (needsWaveAnim) {
        val infinite = rememberInfiniteTransition(label = "seek_anim")
        val wavePhase by infinite.animateFloat(
            initialValue = 0f,
            targetValue = (2.0 * PI).toFloat(),
            animationSpec = infiniteRepeatable(tween(1500, easing = LinearEasing), RepeatMode.Restart),
            label = "seek_wave",
        )
        wavePhase
    } else {
        0f
    }

    Box(
        modifier = modifier
            .fillMaxWidth()
            .height(34.dp)
            .pointerInput(trackId) {
                detectTapGestures { offset ->
                    val f = (offset.x / size.width.toFloat()).coerceIn(0f, 1f)
                    onScrub(f)
                    onScrubFinished(f)
                }
            }
            .pointerInput(trackId) {
                var last = clamped
                detectHorizontalDragGestures(
                    onDragStart = { offset ->
                        last = (offset.x / size.width.toFloat()).coerceIn(0f, 1f)
                        onScrub(last)
                    },
                    onHorizontalDrag = { change, _ ->
                        change.consume()
                        last = (change.position.x / size.width.toFloat()).coerceIn(0f, 1f)
                        onScrub(last)
                    },
                    onDragEnd = { onScrubFinished(last) },
                    onDragCancel = { onScrubFinished(last) },
                )
            },
    ) {
        Canvas(modifier = Modifier.fillMaxSize()) {
            val w = size.width
            val h = size.height
            val cy = h * 0.5f
            val xPos = (w * clamped).coerceIn(0f, w)

            when (style) {
                SeekBarStyle.CLASSIC -> {
                    val stroke = 4.dp.toPx()
                    drawLine(inactiveColor, Offset(0f, cy), Offset(w, cy), stroke, StrokeCap.Round)
                    drawLine(activeColor, Offset(0f, cy), Offset(xPos, cy), stroke, StrokeCap.Round)
                    drawCircle(activeColor, radius = 6.5.dp.toPx(), center = Offset(xPos, cy))
                }

                SeekBarStyle.CAPSULE -> {
                    val pillH = 10.dp.toPx()
                    val r = CornerRadius(pillH / 2f, pillH / 2f)
                    drawRoundRect(inactiveColor, Offset(0f, cy - pillH / 2f), Size(w, pillH), r)
                    if (xPos > 2f) {
                        drawRoundRect(activeColor, Offset(0f, cy - pillH / 2f), Size(xPos, pillH), r)
                    }
                }

                SeekBarStyle.WAVY -> {
                    val stroke = 3.2.dp.toPx()
                    // Inactive straight track ahead of playhead
                    drawLine(inactiveColor, Offset(xPos, cy), Offset(w, cy), stroke, StrokeCap.Round)
                    // Animated sine wave behind playhead
                    if (xPos > 2f) {
                        val path = Path()
                        val amp = if (isPlaying && !reduceAnimations) 4.2.dp.toPx() else 1.5.dp.toPx()
                        val freq = 0.065f
                        var x = 0f
                        path.moveTo(0f, cy + sin(phase) * amp)
                        while (x <= xPos) {
                            val y = cy + sin(x * freq - phase) * amp
                            path.lineTo(x, y)
                            x += 4f
                        }
                        drawPath(path, activeColor, style = Stroke(width = stroke, cap = StrokeCap.Round))
                    }
                    drawCircle(activeColor, radius = 6.dp.toPx(), center = Offset(xPos, cy))
                }

                SeekBarStyle.WAVEFORM -> {
                    val count = bars.size
                    val gap = 2.5.dp.toPx()
                    val barW = ((w - gap * (count - 1)) / count).coerceAtLeast(2f)
                    for (i in 0 until count) {
                        val bx = i * (barW + gap)
                        val barH = (bars[i] * (h * 0.82f)).coerceAtLeast(4.dp.toPx())
                        val filled = (bx + barW * 0.5f) <= xPos
                        drawRoundRect(
                            color = if (filled) activeColor else inactiveColor,
                            topLeft = Offset(bx, cy - barH / 2f),
                            size = Size(barW, barH),
                            cornerRadius = CornerRadius(barW / 2f, barW / 2f),
                        )
                    }
                }

                SeekBarStyle.EQUALIZER -> {
                    val count = 36
                    val gap = 3.dp.toPx()
                    val barW = ((w - gap * (count - 1)) / count).coerceAtLeast(2.5f)
                    for (i in 0 until count) {
                        val bx = i * (barW + gap)
                        val filled = (bx + barW * 0.5f) <= xPos
                        val liveBoost = if (filled && isPlaying && !reduceAnimations) {
                            0.72f + 0.28f * sin(phase * 1.8f + i * 0.55f)
                        } else {
                            1f
                        }
                        val barH = (bars[i % bars.size] * liveBoost * (h * 0.78f)).coerceAtLeast(4.dp.toPx())
                        drawRoundRect(
                            color = if (filled) activeColor else inactiveColor,
                            topLeft = Offset(bx, h - barH - 2.dp.toPx()),
                            size = Size(barW, barH),
                            cornerRadius = CornerRadius(barW / 2f, barW / 2f),
                        )
                    }
                }

                SeekBarStyle.SEGMENTED -> {
                    val segs = 16
                    val gap = 4.dp.toPx()
                    val segW = ((w - gap * (segs - 1)) / segs).coerceAtLeast(4f)
                    val segH = 6.dp.toPx()
                    for (i in 0 until segs) {
                        val sx = i * (segW + gap)
                        val segStart = i.toFloat() / segs
                        val segEnd = (i + 1).toFloat() / segs
                        val fillRatio = ((clamped - segStart) / (segEnd - segStart)).coerceIn(0f, 1f)
                        drawRoundRect(
                            color = inactiveColor,
                            topLeft = Offset(sx, cy - segH / 2f),
                            size = Size(segW, segH),
                            cornerRadius = CornerRadius(segH / 2f, segH / 2f),
                        )
                        if (fillRatio > 0f) {
                            drawRoundRect(
                                color = activeColor,
                                topLeft = Offset(sx, cy - segH / 2f),
                                size = Size(segW * fillRatio, segH),
                                cornerRadius = CornerRadius(segH / 2f, segH / 2f),
                            )
                        }
                    }
                }
            }
        }
    }
}

/**
 * Live 120 Hz Audio Visualizer bar for the Now Playing screen (`Bars` / `Wave` / `Off`).
 */
@Composable
fun PlayerVisualizerBar(
    style: VisualizerStyle,
    isPlaying: Boolean,
    reduceAnimations: Boolean,
    accent: Color,
    modifier: Modifier = Modifier,
) {
    if (style == VisualizerStyle.OFF) return

    val phase = if (isPlaying && !reduceAnimations) {
        val infinite = rememberInfiniteTransition(label = "player_vis")
        val t by infinite.animateFloat(
            initialValue = 0f,
            targetValue = (2.0 * PI).toFloat(),
            animationSpec = infiniteRepeatable(tween(2400, easing = LinearEasing), RepeatMode.Restart),
            label = "vis_t",
        )
        t
    } else {
        0f
    }

    Canvas(
        modifier = modifier
            .fillMaxWidth()
            .height(26.dp),
    ) {
        val w = size.width
        val h = size.height
        if (w <= 0f) return@Canvas

        when (style) {
            VisualizerStyle.BARS -> {
                val count = 28
                val gap = 4.dp.toPx()
                val bw = ((w - gap * (count - 1)) / count).coerceAtLeast(2f)
                for (i in 0 until count) {
                    val centerDist = 1f - abs((i - count / 2f) / (count / 2f))
                    val energy = if (isPlaying && !reduceAnimations) {
                        val s1 = sin(phase * 2f + i * 0.65f)
                        val s2 = cos(phase * 3f - i * 0.42f)
                        (0.24f + 0.76f * abs(s1 * 0.6f + s2 * 0.4f) * (0.45f + 0.55f * centerDist))
                    } else {
                        0.16f + 0.14f * centerDist
                    }
                    val bh = (energy * h).coerceAtLeast(3.dp.toPx())
                    val x = i * (bw + gap)
                    drawRoundRect(
                        color = accent.copy(alpha = 0.25f + 0.55f * energy),
                        topLeft = Offset(x, (h - bh) / 2f),
                        size = Size(bw, bh),
                        cornerRadius = CornerRadius(bw / 2f, bw / 2f),
                    )
                }
            }

            VisualizerStyle.WAVE -> {
                val path = Path()
                val cy = h * 0.5f
                val amp = if (isPlaying && !reduceAnimations) h * 0.42f else h * 0.08f
                var x = 0f
                while (x <= w) {
                    val norm = x / w
                    val env = sin(norm * PI).toFloat()
                    val y = cy + (sin(norm * 14f - phase * 2f) * 0.65f + cos(norm * 23f + phase * 3f) * 0.35f) * amp * env
                    if (x == 0f) path.moveTo(x, y) else path.lineTo(x, y)
                    x += 4f
                }
                drawPath(
                    path = path,
                    color = accent.copy(alpha = 0.75f),
                    style = Stroke(width = 2.4.dp.toPx(), cap = StrokeCap.Round),
                )
            }

            VisualizerStyle.OFF -> Unit
        }
    }
}

/**
 * 5-style animated Home "Моя волна" hero background matching Sona Desktop:
 * DotBlob / Lines (Mesh) / Aurora (Ribbon) / Spectrum / Minimal.
 */
@Composable
fun HeroWaveCanvas(
    style: HeroWaveStyle,
    accent: Color,
    playing: Boolean,
    reduceAnimations: Boolean,
    modifier: Modifier = Modifier,
) {
    if (style == HeroWaveStyle.MINIMAL) return

    val t = if (!reduceAnimations) {
        val infinite = rememberInfiniteTransition(label = "hero_wave")
        val phase by infinite.animateFloat(
            initialValue = 0f,
            targetValue = (2.0 * PI).toFloat(),
            animationSpec = infiniteRepeatable(
                animation = tween(durationMillis = if (playing) 6500 else 13000, easing = LinearEasing),
                repeatMode = RepeatMode.Restart,
            ),
            label = "hero_wave_phase",
        )
        phase
    } else {
        0.8f
    }

    Canvas(modifier = modifier) {
        val w = size.width
        val h = size.height
        if (w <= 0f || h <= 0f) return@Canvas

        when (style) {
            HeroWaveStyle.DOT_BLOB -> {
                val step = 11.dp.toPx()
                val cols = (w / step).toInt()
                val rows = (h / step).toInt()
                val cx = w * 0.74f
                val cy = h * 0.52f
                val baseR = size.minDimension * 0.58f

                for (r in 0..rows) {
                    for (c in 0..cols) {
                        val x = c * step + step * 0.5f
                        val y = r * step + step * 0.5f
                        val dx = x - cx
                        val dy = y - cy
                        val dist = hypot(dx, dy)
                        val angle = kotlin.math.atan2(dy, dx)
                        val wobble = 1.0f +
                            0.18f * sin(angle * 3f + t) +
                            0.12f * cos(angle * 5f - t * 1.3f) +
                            0.07f * sin(dist * 0.02f - t * 2f)
                        val norm = dist / (baseR * wobble)
                        if (norm < 1.15f) {
                            val intensity = ((1.15f - norm) / 1.15f).coerceIn(0f, 1f)
                            val dotR = (step * 0.14f) + (step * 0.24f) * intensity * intensity
                            val alpha = (0.06f + 0.42f * intensity * intensity).coerceIn(0f, 0.52f)
                            drawCircle(accent.copy(alpha = alpha), dotR, Offset(x, y))
                        }
                    }
                }
            }

            HeroWaveStyle.LINES -> {
                val ribbons = 7
                for (i in 0 until ribbons) {
                    val path = Path()
                    val yBase = h * (0.24f + i * 0.09f)
                    val amp = (14f + i * 3.5f).dp.toPx()
                    var x = 0f
                    while (x <= w) {
                        val norm = x / w
                        val y = yBase + sin(norm * 5.5f + t + i * 0.7f) * amp * (0.4f + 0.6f * norm)
                        if (x == 0f) path.moveTo(x, y) else path.lineTo(x, y)
                        x += 8f
                    }
                    drawPath(
                        path = path,
                        color = accent.copy(alpha = 0.08f + (ribbons - i) * 0.045f),
                        style = Stroke(width = 1.6.dp.toPx(), cap = StrokeCap.Round),
                    )
                }
            }

            HeroWaveStyle.AURORA -> {
                val c1 = Offset(w * (0.68f + 0.14f * sin(t)), h * (0.35f + 0.18f * cos(t)))
                val c2 = Offset(w * (0.34f + 0.16f * cos(t * 0.8f)), h * (0.72f + 0.14f * sin(t * 1.1f)))
                drawRect(
                    brush = Brush.radialGradient(
                        colors = listOf(accent.copy(alpha = 0.42f), accent.copy(alpha = 0.12f), Color.Transparent),
                        center = c1,
                        radius = w * 0.68f,
                    ),
                )
                drawRect(
                    brush = Brush.radialGradient(
                        colors = listOf(accent.copy(alpha = 0.28f), Color.Transparent),
                        center = c2,
                        radius = w * 0.52f,
                    ),
                )
            }

            HeroWaveStyle.SPECTRUM -> {
                val count = 30
                val gap = 4.dp.toPx()
                val bw = ((w * 0.62f - gap * (count - 1)) / count).coerceAtLeast(3f)
                val startX = w * 0.36f
                for (i in 0 until count) {
                    val v = abs(sin(t * 1.5f + i * 0.45f) * 0.65f + cos(t * 2.2f - i * 0.28f) * 0.35f)
                    val bh = (h * (0.14f + 0.66f * v))
                    drawRoundRect(
                        color = accent.copy(alpha = 0.12f + 0.34f * v),
                        topLeft = Offset(startX + i * (bw + gap), h - bh),
                        size = Size(bw, bh),
                        cornerRadius = CornerRadius(bw / 2f, bw / 2f),
                    )
                }
            }

            HeroWaveStyle.MINIMAL -> Unit
        }
    }
}
