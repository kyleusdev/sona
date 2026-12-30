package dev.kyleus.sona.ui.components

import androidx.compose.animation.core.Spring
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.spring
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.composed
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.unit.dp
import com.kyant.backdrop.Backdrop
import com.kyant.backdrop.drawBackdrop
import com.kyant.backdrop.effects.blur
import com.kyant.backdrop.effects.lens
import com.kyant.backdrop.effects.vibrancy

/**
 * Live backdrop source shared across Sona Android screens so floating glass surfaces
 * (Bottom Dock, Mini-Player, Connect Strip, Toast Pill) refract the real scrolling content
 * and wallpaper underneath at 120 fps via Android 13+ AGSL GPU shaders (`kyant0:backdrop`).
 */
val LocalSonaBackdrop = compositionLocalOf<Backdrop?> { null }

data class SonaGlassConfig(
    val enabled: Boolean = true,
    val opacity: Float = 0.28f,
    val blurDp: Float = 16f,
    val lensStrength: Float = 0.78f,
    val reduceAnimations: Boolean = false,
    val isLight: Boolean = false,
    val surfaceColor: Color = Color(0xFF131317),
    val borderColor: Color = Color(0x1EFFFFFF),
)

val LocalSonaGlassConfig = compositionLocalOf { SonaGlassConfig() }

/**
 * Applies authentic Apple iOS 26-style **Liquid Glass** (live GPU backdrop blur, vibrancy,
 * curved-edge optical lens refraction, chromatic rim dispersion, and directional specular rim)
 * when a [LocalSonaBackdrop] is available and glass mode is enabled.
 */
fun Modifier.sonaLiquidGlass(
    shape: Shape,
    tintOverride: Color? = null,
    opacityScale: Float = 1f,
    blurScale: Float = 1f,
    lensScale: Float = 1f,
    chromatic: Boolean = true,
): Modifier = composed {
    val backdrop = LocalSonaBackdrop.current
    val cfg = LocalSonaGlassConfig.current

    if (backdrop != null && cfg.enabled && !cfg.reduceAnimations) {
        val effOpacity = (cfg.opacity * opacityScale).coerceIn(0.06f, 0.92f)
        val tint = tintOverride ?: cfg.surfaceColor.copy(alpha = effOpacity)
        val blurDp = (cfg.blurDp * blurScale).coerceIn(0f, 36f)
        val lensFactor = (cfg.lensStrength * lensScale).coerceIn(0f, 1.35f)
        val rimBrush = Brush.verticalGradient(
            colors = if (cfg.isLight) {
                listOf(
                    Color.White.copy(alpha = 0.85f),
                    Color.White.copy(alpha = 0.28f),
                    Color.Black.copy(alpha = 0.10f),
                )
            } else {
                listOf(
                    Color.White.copy(alpha = 0.36f),
                    Color.White.copy(alpha = 0.10f),
                    Color.White.copy(alpha = 0.18f),
                )
            },
        )
        this
            .drawBackdrop(
                backdrop = backdrop,
                shape = { shape },
                effects = {
                    vibrancy()
                    if (blurDp > 0.5f) {
                        blur(blurDp.dp.toPx())
                    }
                    if (lensFactor > 0.04f) {
                        lens(
                            refractionHeight = (14f * lensFactor).dp.toPx(),
                            refractionAmount = (26f * lensFactor).dp.toPx(),
                            depthEffect = true,
                            chromaticAberration = chromatic && lensFactor >= 0.25f,
                        )
                    }
                },
                onDrawSurface = {
                    drawRect(tint)
                },
            )
            .border(width = 0.85.dp, brush = rimBrush, shape = shape)
    } else {
        val fallbackColor = tintOverride ?: cfg.surfaceColor.copy(
            alpha = if (cfg.enabled) cfg.opacity.coerceIn(0.45f, 0.96f) else 0.97f,
        )
        this
            .clip(shape)
            .background(fallbackColor, shape)
            .border(width = 0.85.dp, color = cfg.borderColor, shape = shape)
    }
}

/**
 * Tactile 120 Hz spring press bounce for pills, play buttons, and dock controls.
 */
fun Modifier.sonaBounceClickable(
    enabled: Boolean = true,
    pressedScale: Float = 0.94f,
    onClick: () -> Unit,
): Modifier = composed {
    val interactionSource = remember { MutableInteractionSource() }
    val pressed by interactionSource.collectIsPressedAsState()
    val scale by animateFloatAsState(
        targetValue = if (pressed && enabled) pressedScale else 1f,
        animationSpec = spring(
            dampingRatio = 0.62f,
            stiffness = Spring.StiffnessMedium,
        ),
        label = "bounce_scale",
    )
    this
        .graphicsLayer {
            scaleX = scale
            scaleY = scale
        }
        .clickable(
            interactionSource = interactionSource,
            indication = null,
            enabled = enabled,
            onClick = onClick,
        )
}
