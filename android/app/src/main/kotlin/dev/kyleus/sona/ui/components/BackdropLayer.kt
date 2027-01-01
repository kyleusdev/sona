package dev.kyleus.sona.ui.components

import android.net.Uri
import android.view.TextureView
import androidx.annotation.OptIn
import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.RepeatMode
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.blur
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.media3.common.C
import androidx.media3.common.MediaItem
import androidx.media3.common.Player
import androidx.media3.common.util.UnstableApi
import androidx.media3.exoplayer.ExoPlayer
import coil.compose.AsyncImage
import dev.kyleus.sona.model.AppSettings
import dev.kyleus.sona.model.BackgroundMode
import dev.kyleus.sona.model.ParticleMode
import dev.kyleus.sona.ui.theme.LocalSonaTokens
import java.io.File
import kotlin.math.PI
import kotlin.math.sin
import kotlin.random.Random

/**
 * Global custom backdrop renderer supporting:
 * - Solid theme color
 * - Dynamic cover-art multi-stop atmospheric wash
 * - Custom Image / GIF or looping hardware-accelerated muted Video wallpaper (MP4/WebM/MOV)
 * - GPU Blur + Dim scrim
 * - 120 Hz Ambient Particles (Rain / Snow / Dust)
 */
@Composable
fun SonaBackdropLayer(
    settings: AppSettings,
    coverColor: Color?,
    modifier: Modifier = Modifier,
) {
    val tk = LocalSonaTokens.current

    Box(
        modifier = modifier
            .fillMaxSize()
            .background(tk.background),
    ) {
        when (settings.backgroundMode) {
            BackgroundMode.SOLID -> Unit
            BackgroundMode.COVER_COLORS -> {
                val glow = coverColor ?: tk.accent
                Box(
                    modifier = Modifier
                        .fillMaxSize()
                        .background(
                            Brush.verticalGradient(
                                listOf(
                                    glow.copy(alpha = if (tk.isLight) 0.24f else 0.34f),
                                    glow.copy(alpha = if (tk.isLight) 0.09f else 0.12f),
                                    tk.background,
                                ),
                            ),
                        ),
                )
            }
            BackgroundMode.MEDIA -> {
                val mediaPath = settings.backgroundMediaPath
                val mediaFile = remember(mediaPath) {
                    mediaPath?.let(::File)?.takeIf { it.exists() && it.length() > 0L }
                }
                if (mediaFile != null) {
                    val blurMod = if (settings.backgroundBlur > 0.5f) {
                        Modifier.blur(settings.backgroundBlur.coerceIn(0f, 36f).dp)
                    } else {
                        Modifier
                    }
                    if (settings.backgroundIsVideo) {
                        MutedVideoWallpaper(
                            file = mediaFile,
                            modifier = Modifier
                                .fillMaxSize()
                                .then(blurMod),
                        )
                    } else {
                        AsyncImage(
                            model = mediaFile,
                            contentDescription = null,
                            contentScale = ContentScale.Crop,
                            modifier = Modifier
                                .fillMaxSize()
                                .then(blurMod),
                        )
                    }
                    // Adjustable contrast dim scrim
                    val dimColor = if (tk.isLight) Color.White else Color.Black
                    Box(
                        modifier = Modifier
                            .fillMaxSize()
                            .background(dimColor.copy(alpha = settings.backgroundDim.coerceIn(0f, 0.92f))),
                    )
                }
            }
        }

        // Optional 120 Hz Ambient Particles overlay (Rain / Snow / Dust)
        if (settings.particleMode != ParticleMode.OFF && !settings.reduceAnimations) {
            AmbientParticlesCanvas(
                mode = settings.particleMode,
                density = settings.particleDensity,
                tint = if (tk.isLight) tk.accent else Color.White,
                modifier = Modifier.fillMaxSize(),
            )
        }
    }
}

@OptIn(UnstableApi::class)
@Composable
private fun MutedVideoWallpaper(
    file: File,
    modifier: Modifier = Modifier,
) {
    val context = LocalContext.current
    val lifecycleOwner = LocalLifecycleOwner.current

    val player = remember(file.absolutePath) {
        ExoPlayer.Builder(context)
            .build()
            .apply {
                volume = 0f
                trackSelectionParameters = trackSelectionParameters
                    .buildUpon()
                    .setTrackTypeDisabled(C.TRACK_TYPE_AUDIO, true)
                    .build()
                repeatMode = Player.REPEAT_MODE_ALL
                videoScalingMode = C.VIDEO_SCALING_MODE_SCALE_TO_FIT_WITH_CROPPING
                setMediaItem(MediaItem.fromUri(Uri.fromFile(file)))
                prepare()
                playWhenReady = true
            }
    }

    DisposableEffect(player, lifecycleOwner) {
        val observer = LifecycleEventObserver { _, event ->
            when (event) {
                Lifecycle.Event.ON_RESUME -> player.playWhenReady = true
                Lifecycle.Event.ON_PAUSE -> player.playWhenReady = false
                else -> Unit
            }
        }
        lifecycleOwner.lifecycle.addObserver(observer)
        onDispose {
            lifecycleOwner.lifecycle.removeObserver(observer)
            player.release()
        }
    }

    AndroidView(
        modifier = modifier,
        factory = { ctx ->
            TextureView(ctx).also { tv ->
                tv.tag = player
                player.setVideoTextureView(tv)
            }
        },
        update = { tv ->
            if (tv.tag !== player) {
                tv.tag = player
                player.setVideoTextureView(tv)
            }
        },
        onRelease = { tv ->
            player.clearVideoTextureView(tv)
            tv.tag = null
        },
    )
}

private data class ParticleSeed(
    val x: Float,
    val y: Float,
    val speed: Float,
    val size: Float,
    val phase: Float,
    val alpha: Float,
)

@Composable
private fun AmbientParticlesCanvas(
    mode: ParticleMode,
    density: Float,
    tint: Color,
    modifier: Modifier = Modifier,
) {
    val count = (24 + (density.coerceIn(0.1f, 1f) * 76f).toInt()).coerceIn(20, 110)
    val seeds = remember(mode, count) {
        val rng = Random(mode.ordinal * 7919 + count)
        List(count) {
            ParticleSeed(
                x = rng.nextFloat(),
                y = rng.nextFloat(),
                speed = 0.45f + rng.nextFloat() * 0.95f,
                size = 0.6f + rng.nextFloat() * 1.4f,
                phase = rng.nextFloat() * (2.0 * PI).toFloat(),
                alpha = 0.16f + rng.nextFloat() * 0.42f,
            )
        }
    }

    val infinite = rememberInfiniteTransition(label = "particles")
    val tick by infinite.animateFloat(
        initialValue = 0f,
        targetValue = 1f,
        animationSpec = infiniteRepeatable(
            animation = tween(
                durationMillis = when (mode) {
                    ParticleMode.RAIN -> 2400
                    ParticleMode.SNOW -> 9500
                    ParticleMode.DUST -> 14000
                    ParticleMode.OFF -> 10000
                },
                easing = LinearEasing,
            ),
            repeatMode = RepeatMode.Restart,
        ),
        label = "particle_tick",
    )

    Canvas(modifier = modifier) {
        val w = size.width
        val h = size.height
        if (w <= 0f || h <= 0f) return@Canvas

        for (p in seeds) {
            when (mode) {
                ParticleMode.RAIN -> {
                    val py = ((p.y + tick * p.speed * 2.2f) % 1f) * h
                    val px = ((p.x + tick * 0.14f) % 1f) * w
                    val len = (14f + p.size * 12f).dp.toPx() * 0.45f
                    drawLine(
                        color = tint.copy(alpha = p.alpha * 0.55f),
                        start = Offset(px, py),
                        end = Offset(px - len * 0.14f, py + len),
                        strokeWidth = (0.9f + p.size * 0.35f).dp.toPx(),
                    )
                }
                ParticleMode.SNOW -> {
                    val py = ((p.y + tick * p.speed) % 1f) * h
                    val sway = sin((tick * 2f * PI.toFloat() + p.phase).toDouble()).toFloat() * 18.dp.toPx()
                    val px = (p.x * w + sway + w) % w
                    drawCircle(
                        color = tint.copy(alpha = p.alpha * 0.65f),
                        radius = (1.4f + p.size * 1.4f).dp.toPx(),
                        center = Offset(px, py),
                    )
                }
                ParticleMode.DUST -> {
                    val angle = (tick * 2f * PI.toFloat() + p.phase).toDouble()
                    val px = (p.x * w + sin(angle).toFloat() * 26.dp.toPx() + w) % w
                    val py = ((p.y - tick * p.speed * 0.4f + 10f) % 1f) * h
                    val twinkle = (0.5f + 0.5f * sin(angle * 2.0).toFloat()).coerceIn(0.2f, 1f)
                    drawCircle(
                        color = tint.copy(alpha = p.alpha * 0.52f * twinkle),
                        radius = (1.1f + p.size * 1.1f).dp.toPx(),
                        center = Offset(px, py),
                    )
                }
                ParticleMode.OFF -> Unit
            }
        }
    }
}
