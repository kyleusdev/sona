package dev.kyleus.sona.ui.theme

import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.tween
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Typography
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.lerp
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.Font
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.kyleus.sona.R
import dev.kyleus.sona.model.AccentPreset
import dev.kyleus.sona.model.AppSettings
import dev.kyleus.sona.model.CornerStyle
import dev.kyleus.sona.model.ThemePreset

val SonaInterFont = FontFamily(
    Font(R.font.inter_regular, FontWeight.Normal),
    Font(R.font.inter_medium, FontWeight.Medium),
    Font(R.font.inter_semibold, FontWeight.SemiBold),
    Font(R.font.inter_bold, FontWeight.Bold),
)

@Immutable
data class ThemePalette(
    val isLight: Boolean,
    val background: Color,
    val surface: Color,
    val raised: Color,
    val accent: Color,
)

@Immutable
data class SonaTokens(
    val isLight: Boolean,
    val background: Color,
    val surface: Color,
    val raised: Color,
    val glassSurface: Color,
    val border: Color,
    val borderHover: Color,
    val text: Color,
    val muted: Color,
    val subtle: Color,
    val accent: Color,
    val onAccent: Color,
    val danger: Color,
    val fillSubtle: Color,
    val fillActive: Color,
    val cardRadius: Dp,
    val dockRadius: Dp,
    val coverRadius: Dp,
    val glassEnabled: Boolean,
)

fun hsvToColor(hue: Float, saturation: Float, value: Float): Color {
    val h = ((hue % 360f) + 360f) % 360f
    val c = value * saturation
    val x = c * (1f - kotlin.math.abs((h / 60f) % 2f - 1f))
    val m = value - c
    val (r1, g1, b1) = when {
        h < 60f -> Triple(c, x, 0f)
        h < 120f -> Triple(x, c, 0f)
        h < 180f -> Triple(0f, c, x)
        h < 240f -> Triple(0f, x, c)
        h < 300f -> Triple(x, 0f, c)
        else -> Triple(c, 0f, x)
    }
    return Color(r1 + m, g1 + m, b1 + m, 1f)
}

/**
 * Exact 24 built-in themes ported 1:1 from Sona Desktop (`src/app/theme/presets.rs`) + Custom theme.
 */
fun paletteForPreset(
    preset: ThemePreset,
    customHue: Float = 240f,
    customIsLight: Boolean = false,
): ThemePalette = when (preset) {
    ThemePreset.OBSIDIAN -> ThemePalette(false, Color(0xFF09090B), Color(0xFF131316), Color(0xFF1C1C21), Color(0xFFFFFFFF))
    ThemePreset.GRAPHITE -> ThemePalette(false, Color(0xFF111114), Color(0xFF1A1A1E), Color(0xFF24242A), Color(0xFFEEEEF2))
    ThemePreset.AMBER_DARK -> ThemePalette(false, Color(0xFF140E09), Color(0xFF1E150D), Color(0xFF2A1E12), Color(0xFFF5A642))
    ThemePreset.GOLD_DARK -> ThemePalette(false, Color(0xFF141209), Color(0xFF1E1B0E), Color(0xFF2A2614), Color(0xFFECCA4A))
    ThemePreset.AMETHYST -> ThemePalette(false, Color(0xFF100B18), Color(0xFF191224), Color(0xFF241A34), Color(0xFFB078F8))
    ThemePreset.MIDNIGHT -> ThemePalette(false, Color(0xFF090D18), Color(0xFF0F1525), Color(0xFF172036), Color(0xFF5EAEFA))
    ThemePreset.EMERALD -> ThemePalette(false, Color(0xFF08130E), Color(0xFF0E1D16), Color(0xFF152A20), Color(0xFF44D69A))
    ThemePreset.CRIMSON -> ThemePalette(false, Color(0xFF160A0D), Color(0xFF221014), Color(0xFF30171D), Color(0xFFEE5E70))

    ThemePreset.TEAL_DARK -> ThemePalette(false, Color(0xFF081415), Color(0xFF0E1F21), Color(0xFF152C2F), Color(0xFF40D6CE))
    ThemePreset.ROSE_DARK -> ThemePalette(false, Color(0xFF160B11), Color(0xFF22121B), Color(0xFF301A27), Color(0xFFF672A8))
    ThemePreset.MAGENTA_DARK -> ThemePalette(false, Color(0xFF150A17), Color(0xFF201024), Color(0xFF2E1834), Color(0xFFD86CF4))
    ThemePreset.CYAN_DARK -> ThemePalette(false, Color(0xFF081218), Color(0xFF0E1C25), Color(0xFF162834), Color(0xFF48CCF6))
    ThemePreset.CARBON -> ThemePalette(false, Color(0xFF14110E), Color(0xFF1E1A16), Color(0xFF2A241E), Color(0xFFE0B680))
    ThemePreset.LIME_DARK -> ThemePalette(false, Color(0xFF0E1409), Color(0xFF161F0F), Color(0xFF202C16), Color(0xFFAEE24E))
    ThemePreset.INDIGO_DARK -> ThemePalette(false, Color(0xFF0B0C1A), Color(0xFF121428), Color(0xFF1B1E3A), Color(0xFF8692FC))
    ThemePreset.SUNSET_DARK -> ThemePalette(false, Color(0xFF170C0E), Color(0xFF231316), Color(0xFF321C20), Color(0xFFF88468))

    ThemePreset.LIGHT -> ThemePalette(true, Color(0xFFF4F4F6), Color(0xFFFFFFFF), Color(0xFFE9E9EE), Color(0xFF141418))
    ThemePreset.LIGHT_SKY -> ThemePalette(true, Color(0xFFECF3FA), Color(0xFFF8FBFF), Color(0xFFDEEAF7), Color(0xFF246ECC))
    ThemePreset.LIGHT_SAGE -> ThemePalette(true, Color(0xFFECF6F0), Color(0xFFF8FDFA), Color(0xFFDCEEE4), Color(0xFF1C8A58))
    ThemePreset.LIGHT_LAVENDER -> ThemePalette(true, Color(0xFFF2EEFA), Color(0xFFFBF9FF), Color(0xFFE6DFF5), Color(0xFF7046C4))
    ThemePreset.LIGHT_ROSE -> ThemePalette(true, Color(0xFFFAEFF3), Color(0xFFFFF9FB), Color(0xFFF4E0E8), Color(0xFFC03666))
    ThemePreset.LIGHT_SAND -> ThemePalette(true, Color(0xFFF7F3EA), Color(0xFFFEFCF8), Color(0xFFECE5D6), Color(0xFF9C6622))
    ThemePreset.LIGHT_ICE -> ThemePalette(true, Color(0xFFEAF5F7), Color(0xFFF8FDFE), Color(0xFFDAECF0), Color(0xFF168092))
    ThemePreset.LIGHT_PEACH -> ThemePalette(true, Color(0xFFFAF1EB), Color(0xFFFFFAF7), Color(0xFFF2E2D8), Color(0xFFB84822))

    ThemePreset.CUSTOM -> if (customIsLight) {
        ThemePalette(
            isLight = true,
            background = hsvToColor(customHue, 0.08f, 0.96f),
            surface = hsvToColor(customHue, 0.04f, 0.99f),
            raised = hsvToColor(customHue, 0.12f, 0.91f),
            accent = hsvToColor(customHue, 0.72f, 0.62f),
        )
    } else {
        ThemePalette(
            isLight = false,
            background = hsvToColor(customHue, 0.42f, 0.09f),
            surface = hsvToColor(customHue, 0.38f, 0.14f),
            raised = hsvToColor(customHue, 0.34f, 0.20f),
            accent = hsvToColor(customHue, 0.65f, 0.95f),
        )
    }
}

fun resolveAccentSwatch(preset: AccentPreset, customHue: Float, isLight: Boolean): Color = when (preset) {
    AccentPreset.THEME_DEFAULT -> if (isLight) Color(0xFF141418) else Color(0xFFFFFFFF)
    AccentPreset.MONOCHROME -> if (isLight) Color(0xFF141418) else Color(0xFFEDEDEF)
    AccentPreset.DYNAMIC_COVER -> Color(0xFFA884F8)
    AccentPreset.VIOLET -> Color(0xFFA861F7)
    AccentPreset.SKY -> Color(0xFF3DBDFA)
    AccentPreset.EMERALD -> Color(0xFF38D499)
    AccentPreset.AMBER -> Color(0xFFF5A324)
    AccentPreset.ROSE -> Color(0xFFFA738F)
    AccentPreset.CRIMSON -> Color(0xFFED4A57)
    AccentPreset.CUSTOM_HUE -> hsvToColor(customHue, if (isLight) 0.75f else 0.68f, if (isLight) 0.68f else 0.96f)
}

fun resolveTokens(
    settings: AppSettings,
    dynamicCoverColor: Color?,
): SonaTokens {
    val pal = paletteForPreset(settings.theme, settings.customThemeHue, settings.customThemeIsLight)
    val isLight = pal.isLight

    // Optional Cover-Adaptive Theme tinting (blends background & surfaces softly toward album cover)
    val bgTint = if (settings.coverAdaptiveTheme && dynamicCoverColor != null) {
        lerp(pal.background, dynamicCoverColor, if (isLight) 0.07f else 0.11f)
    } else {
        pal.background
    }
    val surfBase = if (settings.coverAdaptiveTheme && dynamicCoverColor != null) {
        lerp(pal.surface, dynamicCoverColor, if (isLight) 0.06f else 0.13f)
    } else {
        pal.surface
    }
    val raisedBase = if (settings.coverAdaptiveTheme && dynamicCoverColor != null) {
        lerp(pal.raised, dynamicCoverColor, if (isLight) 0.08f else 0.15f)
    } else {
        pal.raised
    }

    val effectiveAccent = when (settings.accentPreset) {
        AccentPreset.THEME_DEFAULT -> pal.accent
        AccentPreset.DYNAMIC_COVER -> dynamicCoverColor ?: pal.accent
        else -> resolveAccentSwatch(settings.accentPreset, settings.customAccentHue, isLight)
    }

    val lum = 0.2126f * effectiveAccent.red + 0.7152f * effectiveAccent.green + 0.0722f * effectiveAccent.blue
    val onAccent = if (lum > 0.52f) Color(0xFF09090B) else Color(0xFFFFFFFF)

    // Glassmorphism translucency when Glass Mode is active (great over Photo/Video/Cover wallpapers!)
    val glassAlpha = settings.glassOpacity.coerceIn(0.32f, 0.96f)
    val finalSurface = if (settings.glassEnabled) surfBase.copy(alpha = glassAlpha) else surfBase
    val finalRaised = if (settings.glassEnabled) raisedBase.copy(alpha = (glassAlpha + 0.10f).coerceAtMost(0.95f)) else raisedBase
    val finalGlassDock = surfBase.copy(alpha = if (settings.glassEnabled) glassAlpha else 0.97f)

    val (cardR, dockR, coverR) = when (settings.cornerStyle) {
        CornerStyle.NONE -> Triple(2.dp, 4.dp, 2.dp)
        CornerStyle.SHARP -> Triple(10.dp, 12.dp, 6.dp)
        CornerStyle.ROUNDED -> Triple(20.dp, 24.dp, 12.dp)
        CornerStyle.PILL -> Triple(26.dp, 30.dp, 16.dp)
    }

    return SonaTokens(
        isLight = isLight,
        background = bgTint,
        surface = finalSurface,
        raised = finalRaised,
        glassSurface = finalGlassDock,
        border = if (isLight) Color(0x18000000) else Color(0x1AFFFFFF),
        borderHover = if (isLight) Color(0x2C000000) else Color(0x2EFFFFFF),
        text = if (isLight) Color(0xFF111114) else Color(0xFFF7F7FA),
        muted = if (isLight) Color(0xFF5A5A66) else Color(0x9EFFFFFF),
        subtle = if (isLight) Color(0xFF8C8C99) else Color(0x62FFFFFF),
        accent = effectiveAccent,
        onAccent = onAccent,
        danger = if (isLight) Color(0xFFD43640) else Color(0xFFF07676),
        fillSubtle = if (isLight) Color(0x0D000000) else Color(0x12FFFFFF),
        fillActive = if (isLight) Color(0x1A000000) else Color(0x20FFFFFF),
        cardRadius = cardR,
        dockRadius = dockR,
        coverRadius = coverR,
        glassEnabled = settings.glassEnabled,
    )
}

val LocalSonaTokens = staticCompositionLocalOf { resolveTokens(AppSettings(), null) }

private val SonaTypography = Typography(
    displayLarge = TextStyle(fontFamily = SonaInterFont, fontWeight = FontWeight.Bold, fontSize = 34.sp, letterSpacing = (-0.8).sp),
    headlineMedium = TextStyle(fontFamily = SonaInterFont, fontWeight = FontWeight.Bold, fontSize = 24.sp, letterSpacing = (-0.5).sp),
    titleLarge = TextStyle(fontFamily = SonaInterFont, fontWeight = FontWeight.SemiBold, fontSize = 19.sp, letterSpacing = (-0.3).sp),
    titleMedium = TextStyle(fontFamily = SonaInterFont, fontWeight = FontWeight.SemiBold, fontSize = 15.sp),
    bodyLarge = TextStyle(fontFamily = SonaInterFont, fontWeight = FontWeight.Normal, fontSize = 14.sp),
    bodyMedium = TextStyle(fontFamily = SonaInterFont, fontWeight = FontWeight.Normal, fontSize = 13.sp),
    labelLarge = TextStyle(fontFamily = SonaInterFont, fontWeight = FontWeight.Medium, fontSize = 13.sp),
    labelMedium = TextStyle(fontFamily = SonaInterFont, fontWeight = FontWeight.Medium, fontSize = 11.sp),
)

@Composable
fun SonaTheme(
    settings: AppSettings,
    dynamicCoverColor: Color?,
    content: @Composable () -> Unit,
) {
    val target = resolveTokens(settings, dynamicCoverColor)
    val dur = if (settings.reduceAnimations) 0 else 480
    val animatedAccent = animateColorAsState(target.accent, tween(dur), label = "sona_accent").value
    val animatedBg = animateColorAsState(target.background, tween(dur), label = "sona_bg").value
    val tokens = target.copy(accent = animatedAccent, background = animatedBg)

    val scheme = if (tokens.isLight) {
        lightColorScheme(
            primary = tokens.accent,
            onPrimary = tokens.onAccent,
            background = tokens.background,
            onBackground = tokens.text,
            surface = tokens.surface,
            onSurface = tokens.text,
            surfaceVariant = tokens.raised,
            onSurfaceVariant = tokens.muted,
            outline = tokens.border,
            error = tokens.danger,
        )
    } else {
        darkColorScheme(
            primary = tokens.accent,
            onPrimary = tokens.onAccent,
            background = tokens.background,
            onBackground = tokens.text,
            surface = tokens.surface,
            onSurface = tokens.text,
            surfaceVariant = tokens.raised,
            onSurfaceVariant = tokens.muted,
            outline = tokens.border,
            error = tokens.danger,
        )
    }

    CompositionLocalProvider(LocalSonaTokens provides tokens) {
        MaterialTheme(
            colorScheme = scheme,
            typography = SonaTypography,
            content = content,
        )
    }
}
