package dev.kyleus.sona.ui.screens

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.expandVertically
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.shrinkVertically
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Check
import androidx.compose.material.icons.rounded.DeleteOutline
import androidx.compose.material.icons.rounded.Image
import androidx.compose.material.icons.rounded.Link
import androidx.compose.material.icons.rounded.Refresh
import androidx.compose.material.icons.rounded.VideoLibrary
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.Slider
import androidx.compose.material3.SliderDefaults
import androidx.compose.material3.Surface
import androidx.compose.material3.Switch
import androidx.compose.material3.SwitchDefaults
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalUriHandler
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.kyleus.sona.BuildConfig
import dev.kyleus.sona.model.AccentPreset
import dev.kyleus.sona.model.AppLanguage
import dev.kyleus.sona.model.AppSettings
import dev.kyleus.sona.model.BackgroundMode
import dev.kyleus.sona.model.CornerStyle
import dev.kyleus.sona.model.CoverShape
import dev.kyleus.sona.model.HeroWaveStyle
import dev.kyleus.sona.model.ParticleMode
import dev.kyleus.sona.model.PlayerBackdropMode
import dev.kyleus.sona.model.PlayerDockStyle
import dev.kyleus.sona.model.PlayerTitleAlign
import dev.kyleus.sona.model.SeekBarStyle
import dev.kyleus.sona.model.ThemePreset
import dev.kyleus.sona.model.VisualizerStyle
import dev.kyleus.sona.ui.components.RollingPillSelector
import dev.kyleus.sona.ui.components.SmallChoiceChip
import dev.kyleus.sona.ui.components.SonaLogoMark
import dev.kyleus.sona.ui.theme.LocalSonaTokens
import dev.kyleus.sona.ui.theme.hsvToColor
import dev.kyleus.sona.ui.theme.paletteForPreset
import dev.kyleus.sona.ui.theme.resolveAccentSwatch
import java.io.File
import kotlin.math.roundToInt

private enum class SettingsSection(val labelRu: String, val labelEn: String) {
    GENERAL("Общее", "General"),
    APPEARANCE("Вид", "Theme"),
    BACKDROP("Фон", "Backdrop"),
    PLAYER("Плеер", "Player"),
    LYRICS("Текст", "Lyrics"),
    AUDIO("Звук", "Audio"),
}

@Composable
fun SettingsScreen(
    settings: AppSettings,
    isSignedIn: Boolean,
    likedCount: Int,
    remotePlaylistCount: Int,
    syncingLibrary: Boolean,
    offlineTrackCount: Int,
    offlineBytes: Long,
    audioCacheBytes: Long,
    bottomPadding: PaddingValues,
    onOpenGoogleLogin: () -> Unit,
    onSyncGoogle: () -> Unit,
    onSignOutGoogle: () -> Unit,
    onUpdateSettings: ((AppSettings) -> AppSettings) -> Unit,
    onResetAppearance: () -> Unit,
    onPickBackgroundMedia: () -> Unit,
    onClearBackgroundMedia: () -> Unit,
    onClearAllDownloads: () -> Unit,
    onClearCache: () -> Unit,
    onOpenSoundPanel: () -> Unit,
) {
    val tk = LocalSonaTokens.current
    val lang = settings.language
    var activeSection by rememberSaveable { mutableStateOf(SettingsSection.APPEARANCE) }
    val listState = rememberLazyListState()

    Column(
        modifier = Modifier
            .fillMaxWidth()
            .statusBarsPadding(),
    ) {
        // Header + Reset appearance button
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = 18.dp, vertical = 10.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.SpaceBetween,
        ) {
            Text(
                text = lang.t("Настройки", "Settings"),
                fontSize = 26.sp,
                fontWeight = FontWeight.Bold,
                color = tk.text,
            )
            Surface(
                modifier = Modifier.clickable(onClick = onResetAppearance),
                shape = CircleShape,
                color = tk.surface,
                border = BorderStroke(0.75.dp, tk.danger.copy(alpha = 0.45f)),
            ) {
                Row(
                    modifier = Modifier.padding(horizontal = 12.dp, vertical = 6.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(5.dp),
                ) {
                    Icon(Icons.Rounded.Refresh, null, tint = tk.danger, modifier = Modifier.size(14.dp))
                    Text(
                        text = lang.t("Сброс вида", "Reset look"),
                        fontSize = 11.sp,
                        fontWeight = FontWeight.Medium,
                        color = tk.danger,
                    )
                }
            }
        }

        // Section Strip (scroll-preserving pill selector)
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .horizontalScroll(rememberScrollState())
                .padding(horizontal = 18.dp, vertical = 4.dp),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            SettingsSection.entries.forEach { sec ->
                val selected = sec == activeSection
                Surface(
                    modifier = Modifier.clickable { activeSection = sec },
                    shape = CircleShape,
                    color = if (selected) tk.accent else tk.surface,
                    border = if (selected) null else BorderStroke(0.75.dp, tk.border),
                ) {
                    Text(
                        text = lang.t(sec.labelRu, sec.labelEn),
                        fontSize = 13.sp,
                        fontWeight = if (selected) FontWeight.SemiBold else FontWeight.Medium,
                        color = if (selected) tk.onAccent else tk.muted,
                        modifier = Modifier.padding(horizontal = 15.dp, vertical = 8.dp),
                    )
                }
            }
        }

        Spacer(Modifier.height(6.dp))

        LazyColumn(
            state = listState,
            contentPadding = PaddingValues(
                start = 18.dp,
                end = 18.dp,
                top = 6.dp,
                bottom = bottomPadding.calculateBottomPadding() + 26.dp,
            ),
            verticalArrangement = Arrangement.spacedBy(14.dp),
        ) {
            when (activeSection) {
                SettingsSection.GENERAL -> {
                    item(key = "account") {
                        SettingsCard {
                            Row(
                                modifier = Modifier.fillMaxWidth(),
                                verticalAlignment = Alignment.CenterVertically,
                                horizontalArrangement = Arrangement.SpaceBetween,
                            ) {
                                Column(modifier = Modifier.weight(1f)) {
                                    Text(
                                        text = lang.t("Аккаунт Google / YTM", "Google / YouTube Music"),
                                        fontSize = 15.sp,
                                        fontWeight = FontWeight.SemiBold,
                                        color = tk.text,
                                    )
                                    Text(
                                        text = when {
                                            syncingLibrary -> lang.t(
                                                "Загружаем всю библиотеку ($likedCount треков)...",
                                                "Syncing full library ($likedCount tracks)...",
                                            )
                                            isSignedIn -> lang.t(
                                                "Подключён · $likedCount избранных · $remotePlaylistCount плейлистов",
                                                "Connected · $likedCount liked · $remotePlaylistCount playlists",
                                            )
                                            else -> lang.t("Не подключён", "Not signed in")
                                        },
                                        fontSize = 12.sp,
                                        color = tk.muted,
                                    )
                                }
                                if (syncingLibrary) {
                                    CircularProgressIndicator(
                                        color = tk.accent,
                                        strokeWidth = 2.2.dp,
                                        modifier = Modifier.size(22.dp),
                                    )
                                } else if (isSignedIn) {
                                    Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                                        SmallChoiceChip(lang.t("Синхр.", "Sync"), selected = true, onClick = onSyncGoogle)
                                        SmallChoiceChip(lang.t("Выйти", "Out"), selected = false, onClick = onSignOutGoogle)
                                    }
                                } else {
                                    SmallChoiceChip(lang.t("Войти", "Sign in"), selected = true, onClick = onOpenGoogleLogin)
                                }
                            }
                        }
                    }

                    item(key = "lang_haptics") {
                        SettingsCard {
                            SectionTitle(lang.t("Язык интерфейса", "Language"))
                            Spacer(Modifier.height(10.dp))
                            RollingPillSelector(
                                labels = listOf("Русский", "English"),
                                selectedIndex = if (lang == AppLanguage.RU) 0 else 1,
                                onSelect = { idx ->
                                    onUpdateSettings { it.copy(language = if (idx == 0) AppLanguage.RU else AppLanguage.EN) }
                                },
                            )
                            Spacer(Modifier.height(14.dp))
                            SettingsToggleRow(
                                title = lang.t("Виброотклик", "Haptic feedback"),
                                subtitle = lang.t("Тактильный отклик при свайпах и переключении", "Tactile click on swipes and buttons"),
                                checked = settings.hapticsEnabled,
                                onCheckedChange = { v -> onUpdateSettings { it.copy(hapticsEnabled = v) } },
                            )
                            Spacer(Modifier.height(8.dp))
                            SettingsToggleRow(
                                title = lang.t("Уменьшить анимации", "Reduce animations"),
                                subtitle = lang.t("Экономит заряд, отключает частицы и вращение", "Saves battery, disables particles & spin"),
                                checked = settings.reduceAnimations,
                                onCheckedChange = { v -> onUpdateSettings { it.copy(reduceAnimations = v) } },
                            )
                        }
                    }

                    item(key = "about") {
                        val uriHandler = LocalUriHandler.current
                        SettingsCard {
                            Row(
                                verticalAlignment = Alignment.CenterVertically,
                                horizontalArrangement = Arrangement.spacedBy(14.dp),
                            ) {
                                Box(
                                    modifier = Modifier
                                        .size(46.dp)
                                        .clip(RoundedCornerShape(14.dp))
                                        .background(tk.raised),
                                    contentAlignment = Alignment.Center,
                                ) {
                                    SonaLogoMark(size = 24.dp, tint = tk.text)
                                }
                                Column {
                                    Text(
                                        text = "Sona for Android v${BuildConfig.VERSION_NAME}",
                                        fontSize = 15.sp,
                                        fontWeight = FontWeight.Bold,
                                        color = tk.text,
                                    )
                                    Text(
                                        text = "by kyleusdev · Sona Connect · Offline · 64-bit DSP",
                                        fontSize = 12.sp,
                                        color = tk.muted,
                                    )
                                }
                            }
                            Spacer(Modifier.height(12.dp))
                            Row(
                                modifier = Modifier
                                    .fillMaxWidth()
                                    .horizontalScroll(rememberScrollState()),
                                horizontalArrangement = Arrangement.spacedBy(8.dp),
                            ) {
                                AuthorLinkChip(
                                    label = "GitHub (@kyleusdev)",
                                    onClick = { runCatching { uriHandler.openUri("https://github.com/kyleusdev") } },
                                )
                                AuthorLinkChip(
                                    label = lang.t("Репозиторий", "Repository"),
                                    onClick = { runCatching { uriHandler.openUri("https://github.com/kyleusdev/sona") } },
                                )
                                AuthorLinkChip(
                                    label = lang.t("Сайт", "Website"),
                                    onClick = { runCatching { uriHandler.openUri("https://kyleusdev.github.io/sona/") } },
                                )
                            }
                        }
                    }
                }

                SettingsSection.APPEARANCE -> {
                    // 24 Built-in Themes + Custom Theme Grid (1:1 with Sona Desktop!)
                    item(key = "themes_24") {
                        SettingsCard {
                            SectionTitle(lang.t("Тема оформления (24 + Своя)", "Themes (24 + Custom)"))
                            Spacer(Modifier.height(10.dp))

                            val allThemes = ThemePreset.entries
                            for (rowStart in allThemes.indices step 4) {
                                Row(
                                    modifier = Modifier.fillMaxWidth(),
                                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                                ) {
                                    for (c in 0 until 4) {
                                        val preset = allThemes.getOrNull(rowStart + c)
                                        if (preset != null) {
                                            ThemeSwatchTile(
                                                preset = preset,
                                                selected = settings.theme == preset,
                                                customHue = settings.customThemeHue,
                                                customIsLight = settings.customThemeIsLight,
                                                lang = lang,
                                                onClick = { onUpdateSettings { it.copy(theme = preset) } },
                                                modifier = Modifier.weight(1f),
                                            )
                                        } else {
                                            Spacer(Modifier.weight(1f))
                                        }
                                    }
                                }
                                Spacer(Modifier.height(8.dp))
                            }

                            if (settings.theme == ThemePreset.CUSTOM) {
                                Spacer(Modifier.height(6.dp))
                                HueSliderRow(
                                    title = lang.t("Оттенок своей темы", "Custom theme hue"),
                                    hue = settings.customThemeHue,
                                    onHueChange = { h -> onUpdateSettings { it.copy(customThemeHue = h) } },
                                )
                                SettingsToggleRow(
                                    title = lang.t("Светлая база своей темы", "Light custom theme"),
                                    checked = settings.customThemeIsLight,
                                    onCheckedChange = { v -> onUpdateSettings { it.copy(customThemeIsLight = v) } },
                                )
                            }

                            Spacer(Modifier.height(6.dp))
                            SettingsToggleRow(
                                title = lang.t("Адаптация фона под обложку", "Cover-adaptive tint"),
                                subtitle = lang.t("Мягко тонирует интерфейс в цвет трека", "Tints UI surfaces softly to match cover"),
                                checked = settings.coverAdaptiveTheme,
                                onCheckedChange = { v -> onUpdateSettings { it.copy(coverAdaptiveTheme = v) } },
                            )
                        }
                    }

                    // Accent Color Presets + Custom Hue
                    item(key = "accent_studio") {
                        SettingsCard {
                            SectionTitle(lang.t("Цвет акцента", "Accent Color"))
                            Spacer(Modifier.height(10.dp))

                            val presets = AccentPreset.entries
                            for (rowStart in presets.indices step 2) {
                                Row(
                                    modifier = Modifier.fillMaxWidth(),
                                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                                ) {
                                    for (c in 0 until 2) {
                                        val acc = presets.getOrNull(rowStart + c)
                                        if (acc != null) {
                                            val sel = settings.accentPreset == acc
                                            val swatch = resolveAccentSwatch(acc, settings.customAccentHue, tk.isLight)
                                            Surface(
                                                modifier = Modifier
                                                    .weight(1f)
                                                    .clickable {
                                                        onUpdateSettings {
                                                            it.copy(
                                                                accentPreset = acc,
                                                                dynamicCoverAccent = acc == AccentPreset.DYNAMIC_COVER,
                                                            )
                                                        }
                                                    },
                                                shape = RoundedCornerShape(14.dp),
                                                color = if (sel) tk.fillActive else tk.raised,
                                                border = BorderStroke(
                                                    width = if (sel) 1.5.dp else 0.75.dp,
                                                    color = if (sel) tk.accent else tk.border,
                                                ),
                                            ) {
                                                Row(
                                                    modifier = Modifier.padding(horizontal = 12.dp, vertical = 10.dp),
                                                    verticalAlignment = Alignment.CenterVertically,
                                                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                                                ) {
                                                    Box(
                                                        modifier = Modifier
                                                            .size(14.dp)
                                                            .clip(CircleShape)
                                                            .background(swatch)
                                                            .border(0.75.dp, tk.borderHover, CircleShape),
                                                    )
                                                    Text(
                                                        text = acc.label(lang),
                                                        fontSize = 12.sp,
                                                        fontWeight = if (sel) FontWeight.SemiBold else FontWeight.Medium,
                                                        color = tk.text,
                                                        maxLines = 1,
                                                        overflow = TextOverflow.Ellipsis,
                                                    )
                                                }
                                            }
                                        }
                                    }
                                }
                                Spacer(Modifier.height(8.dp))
                            }

                            if (settings.accentPreset == AccentPreset.CUSTOM_HUE) {
                                Spacer(Modifier.height(4.dp))
                                HueSliderRow(
                                    title = lang.t("Свой цвет акцента", "Custom accent hue"),
                                    hue = settings.customAccentHue,
                                    onHueChange = { h -> onUpdateSettings { it.copy(customAccentHue = h) } },
                                )
                            }
                        }
                    }

                    // Corner Roundness & Hero Wave Style
                    item(key = "geometry_wave") {
                        SettingsCard {
                            SectionTitle(lang.t("Скругление углов", "Corner Roundness"))
                            Spacer(Modifier.height(8.dp))
                            RollingPillSelector(
                                labels = CornerStyle.entries.map { it.label(lang) },
                                selectedIndex = CornerStyle.entries.indexOf(settings.cornerStyle),
                                onSelect = { idx -> onUpdateSettings { it.copy(cornerStyle = CornerStyle.entries[idx]) } },
                            )

                            Spacer(Modifier.height(16.dp))
                            SectionTitle(lang.t("Стиль «Моей волны»", "My Wave Hero Style"))
                            Spacer(Modifier.height(8.dp))
                            Row(
                                modifier = Modifier
                                    .fillMaxWidth()
                                    .horizontalScroll(rememberScrollState()),
                                horizontalArrangement = Arrangement.spacedBy(6.dp),
                            ) {
                                HeroWaveStyle.entries.forEach { st ->
                                    SmallChoiceChip(
                                        label = st.label(lang),
                                        selected = settings.heroWaveStyle == st,
                                        onClick = { onUpdateSettings { it.copy(heroWaveStyle = st) } },
                                    )
                                }
                            }
                        }
                    }
                }

                SettingsSection.BACKDROP -> {
                    // Photo / Video Wallpaper + Blur + Dim
                    item(key = "backdrop_media") {
                        SettingsCard {
                            SectionTitle(lang.t("Фон приложения", "App Backdrop"))
                            Spacer(Modifier.height(10.dp))
                            RollingPillSelector(
                                labels = BackgroundMode.entries.map { it.label(lang) },
                                selectedIndex = BackgroundMode.entries.indexOf(settings.backgroundMode),
                                onSelect = { idx ->
                                    onUpdateSettings { it.copy(backgroundMode = BackgroundMode.entries[idx]) }
                                },
                            )

                            Spacer(Modifier.height(14.dp))
                            val mediaFile = settings.backgroundMediaPath?.let(::File)?.takeIf { it.exists() }
                            Row(
                                modifier = Modifier.fillMaxWidth(),
                                verticalAlignment = Alignment.CenterVertically,
                                horizontalArrangement = Arrangement.spacedBy(8.dp),
                            ) {
                                Surface(
                                    modifier = Modifier
                                        .weight(1f)
                                        .clickable(onClick = onPickBackgroundMedia),
                                    shape = RoundedCornerShape(14.dp),
                                    color = tk.accent,
                                ) {
                                    Row(
                                        modifier = Modifier.padding(horizontal = 14.dp, vertical = 11.dp),
                                        verticalAlignment = Alignment.CenterVertically,
                                        horizontalArrangement = Arrangement.Center,
                                    ) {
                                        Icon(
                                            imageVector = if (settings.backgroundIsVideo) Icons.Rounded.VideoLibrary else Icons.Rounded.Image,
                                            contentDescription = null,
                                            tint = tk.onAccent,
                                            modifier = Modifier.size(18.dp),
                                        )
                                        Spacer(Modifier.width(8.dp))
                                        Text(
                                            text = lang.t("Выбрать фото / видео", "Pick photo or video"),
                                            fontSize = 13.sp,
                                            fontWeight = FontWeight.SemiBold,
                                            color = tk.onAccent,
                                        )
                                    }
                                }

                                if (mediaFile != null) {
                                    Surface(
                                        modifier = Modifier.clickable(onClick = onClearBackgroundMedia),
                                        shape = RoundedCornerShape(14.dp),
                                        color = tk.raised,
                                        border = BorderStroke(0.75.dp, tk.border),
                                    ) {
                                        Box(modifier = Modifier.padding(11.dp)) {
                                            Icon(Icons.Rounded.DeleteOutline, null, tint = tk.danger, modifier = Modifier.size(18.dp))
                                        }
                                    }
                                }
                            }

                            if (mediaFile != null) {
                                Spacer(Modifier.height(6.dp))
                                Text(
                                    text = (if (settings.backgroundIsVideo) "🎬 " else "🖼 ") + mediaFile.name,
                                    fontSize = 11.sp,
                                    color = tk.muted,
                                    maxLines = 1,
                                    overflow = TextOverflow.Ellipsis,
                                )
                            }

                            if (settings.backgroundMode == BackgroundMode.MEDIA) {
                                Spacer(Modifier.height(14.dp))
                                LabeledSlider(
                                    title = lang.t("Затемнение фона", "Backdrop dim"),
                                    valueText = "${(settings.backgroundDim * 100).roundToInt()}%",
                                    value = settings.backgroundDim,
                                    range = 0f..0.90f,
                                    onChange = { v -> onUpdateSettings { it.copy(backgroundDim = v) } },
                                )
                                LabeledSlider(
                                    title = lang.t("Размытие фона", "Backdrop blur"),
                                    valueText = "${settings.backgroundBlur.roundToInt()} dp",
                                    value = settings.backgroundBlur,
                                    range = 0f..32f,
                                    onChange = { v -> onUpdateSettings { it.copy(backgroundBlur = v) } },
                                )
                            }
                        }
                    }

                    // Real Apple iOS 26-style Liquid Glass (GPU AGSL Lens Refraction + Live Blur)
                    item(key = "glass_card") {
                        SettingsCard {
                            SettingsToggleRow(
                                title = lang.t("Жидкое стекло (Liquid Glass)", "Liquid Glass"),
                                subtitle = lang.t(
                                    "Настоящее GPU-преломление линзы, хроматика и живое размытие фона (Android 13+)",
                                    "Real-time GPU lens refraction, chromatic rim & live backdrop blur",
                                ),
                                checked = settings.glassEnabled,
                                onCheckedChange = { v -> onUpdateSettings { it.copy(glassEnabled = v) } },
                            )
                            AnimatedVisibility(
                                visible = settings.glassEnabled,
                                enter = expandVertically() + fadeIn(),
                                exit = shrinkVertically() + fadeOut(),
                            ) {
                                Column {
                                    Spacer(Modifier.height(10.dp))
                                    LabeledSlider(
                                        title = lang.t("Прозрачность стекла", "Glass tint opacity"),
                                        valueText = "${(settings.glassOpacity * 100).roundToInt()}%",
                                        value = settings.glassOpacity,
                                        range = 0.08f..0.88f,
                                        onChange = { v -> onUpdateSettings { it.copy(glassOpacity = v) } },
                                    )
                                    LabeledSlider(
                                        title = lang.t("Размытие стекла", "Glass blur"),
                                        valueText = "${settings.glassBlur.roundToInt()} dp",
                                        value = settings.glassBlur,
                                        range = 0f..32f,
                                        onChange = { v -> onUpdateSettings { it.copy(glassBlur = v) } },
                                    )
                                    LabeledSlider(
                                        title = lang.t("Преломление линзы", "Lens refraction"),
                                        valueText = "${(settings.liquidGlassLens * 100).roundToInt()}%",
                                        value = settings.liquidGlassLens,
                                        range = 0f..1.0f,
                                        onChange = { v -> onUpdateSettings { it.copy(liquidGlassLens = v) } },
                                    )
                                }
                            }
                        }
                    }

                    // Ambient Particles (Rain / Snow / Dust)
                    item(key = "particles_card") {
                        SettingsCard {
                            SectionTitle(lang.t("Живые частицы поверх фона", "Ambient Particles"))
                            Spacer(Modifier.height(10.dp))
                            RollingPillSelector(
                                labels = ParticleMode.entries.map { it.label(lang) },
                                selectedIndex = ParticleMode.entries.indexOf(settings.particleMode),
                                onSelect = { idx ->
                                    onUpdateSettings { it.copy(particleMode = ParticleMode.entries[idx]) }
                                },
                            )
                            AnimatedVisibility(
                                visible = settings.particleMode != ParticleMode.OFF,
                                enter = expandVertically() + fadeIn(),
                                exit = shrinkVertically() + fadeOut(),
                            ) {
                                Column {
                                    Spacer(Modifier.height(12.dp))
                                    LabeledSlider(
                                        title = lang.t("Плотность частиц", "Particle density"),
                                        valueText = "${(settings.particleDensity * 100).roundToInt()}%",
                                        value = settings.particleDensity,
                                        range = 0.15f..1.0f,
                                        onChange = { v -> onUpdateSettings { it.copy(particleDensity = v) } },
                                    )
                                }
                            }
                        }
                    }
                }

                SettingsSection.PLAYER -> {
                    item(key = "player_visuals") {
                        SettingsCard {
                            SectionTitle(lang.t("Форма обложки", "Cover Shape"))
                            Spacer(Modifier.height(8.dp))
                            RollingPillSelector(
                                labels = CoverShape.entries.map { lang.t(it.labelRu, it.labelEn) },
                                selectedIndex = CoverShape.entries.indexOf(settings.coverShape),
                                onSelect = { idx -> onUpdateSettings { it.copy(coverShape = CoverShape.entries[idx]) } },
                            )

                            Spacer(Modifier.height(16.dp))
                            SectionTitle(lang.t("Фон экрана плеера", "Player Backdrop"))
                            Spacer(Modifier.height(8.dp))
                            RollingPillSelector(
                                labels = PlayerBackdropMode.entries.map { it.label(lang) },
                                selectedIndex = PlayerBackdropMode.entries.indexOf(settings.playerBackdropMode),
                                onSelect = { idx ->
                                    onUpdateSettings { it.copy(playerBackdropMode = PlayerBackdropMode.entries[idx]) }
                                },
                            )

                            Spacer(Modifier.height(16.dp))
                            SectionTitle(lang.t("Выравнивание названия", "Title Alignment"))
                            Spacer(Modifier.height(8.dp))
                            RollingPillSelector(
                                labels = PlayerTitleAlign.entries.map { it.label(lang) },
                                selectedIndex = PlayerTitleAlign.entries.indexOf(settings.playerTitleAlign),
                                onSelect = { idx ->
                                    onUpdateSettings { it.copy(playerTitleAlign = PlayerTitleAlign.entries[idx]) }
                                },
                            )
                        }
                    }

                    item(key = "seekbar_visualizer") {
                        SettingsCard {
                            SectionTitle(lang.t("Стиль полосы перемотки", "Seek Bar Style"))
                            Spacer(Modifier.height(10.dp))
                            val styles = SeekBarStyle.entries
                            for (rowStart in styles.indices step 3) {
                                Row(
                                    modifier = Modifier.fillMaxWidth(),
                                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                                ) {
                                    for (c in 0 until 3) {
                                        val st = styles.getOrNull(rowStart + c)
                                        if (st != null) {
                                            val sel = settings.seekBarStyle == st
                                            Surface(
                                                modifier = Modifier
                                                    .weight(1f)
                                                    .clickable { onUpdateSettings { it.copy(seekBarStyle = st) } },
                                                shape = RoundedCornerShape(12.dp),
                                                color = if (sel) tk.accent else tk.raised,
                                                border = if (sel) null else BorderStroke(0.75.dp, tk.border),
                                            ) {
                                                Box(
                                                    modifier = Modifier.padding(vertical = 9.dp, horizontal = 4.dp),
                                                    contentAlignment = Alignment.Center,
                                                ) {
                                                    Text(
                                                        text = st.label(lang),
                                                        fontSize = 11.sp,
                                                        fontWeight = if (sel) FontWeight.SemiBold else FontWeight.Medium,
                                                        color = if (sel) tk.onAccent else tk.text,
                                                        maxLines = 1,
                                                    )
                                                }
                                            }
                                        }
                                    }
                                }
                                Spacer(Modifier.height(8.dp))
                            }

                            Spacer(Modifier.height(8.dp))
                            SectionTitle(lang.t("Визуализатор в плеере", "Player Visualizer"))
                            Spacer(Modifier.height(8.dp))
                            RollingPillSelector(
                                labels = VisualizerStyle.entries.map { it.label(lang) },
                                selectedIndex = VisualizerStyle.entries.indexOf(settings.visualizerStyle),
                                onSelect = { idx ->
                                    onUpdateSettings { it.copy(visualizerStyle = VisualizerStyle.entries[idx]) }
                                },
                            )
                        }
                    }

                    item(key = "dock_miniplayer") {
                        SettingsCard {
                            SectionTitle(lang.t("Нижняя панель и мини-плеер", "Dock & Mini-Player"))
                            Spacer(Modifier.height(8.dp))
                            RollingPillSelector(
                                labels = PlayerDockStyle.entries.map { it.label(lang) },
                                selectedIndex = PlayerDockStyle.entries.indexOf(settings.dockStyle),
                                onSelect = { idx ->
                                    onUpdateSettings { it.copy(dockStyle = PlayerDockStyle.entries[idx]) }
                                },
                            )

                            Spacer(Modifier.height(12.dp))
                            SettingsToggleRow(
                                title = lang.t("Только иконки в нижней панели", "Icon-only bottom dock"),
                                checked = settings.dockCompactIcons,
                                onCheckedChange = { v -> onUpdateSettings { it.copy(dockCompactIcons = v) } },
                            )
                            Spacer(Modifier.height(6.dp))
                            SettingsToggleRow(
                                title = lang.t("Компактный мини-плеер", "Compact mini-player"),
                                checked = settings.miniPlayerCompact,
                                onCheckedChange = { v -> onUpdateSettings { it.copy(miniPlayerCompact = v) } },
                            )
                            Spacer(Modifier.height(10.dp))
                            LabeledSlider(
                                title = lang.t("Прозрачность мини-плеера", "Mini-player opacity"),
                                valueText = "${(settings.miniPlayerOpacity * 100).roundToInt()}%",
                                value = settings.miniPlayerOpacity,
                                range = 0.50f..1.0f,
                                onChange = { v -> onUpdateSettings { it.copy(miniPlayerOpacity = v) } },
                            )
                        }
                    }
                }

                SettingsSection.LYRICS -> {
                    item(key = "lyrics_studio") {
                        SettingsCard {
                            SectionTitle(lang.t("Выравнивание текста песен", "Lyrics Alignment"))
                            Spacer(Modifier.height(8.dp))
                            RollingPillSelector(
                                labels = listOf(lang.t("Слева", "Left"), lang.t("По центру", "Centered")),
                                selectedIndex = if (settings.lyricsCentered) 1 else 0,
                                onSelect = { idx -> onUpdateSettings { it.copy(lyricsCentered = idx == 1) } },
                            )

                            Spacer(Modifier.height(14.dp))
                            SettingsToggleRow(
                                title = lang.t("Подсветка активной строки плашкой", "Active line glass pill"),
                                checked = settings.lyricsActivePill,
                                onCheckedChange = { v -> onUpdateSettings { it.copy(lyricsActivePill = v) } },
                            )
                            Spacer(Modifier.height(8.dp))
                            SettingsToggleRow(
                                title = lang.t("Размытие неактивных строк", "Blur inactive lines"),
                                subtitle = lang.t("Киношный фокус на текущей строке (GPU blur)", "Soft depth-of-field blur on inactive lines"),
                                checked = settings.lyricsBlurInactive,
                                onCheckedChange = { v -> onUpdateSettings { it.copy(lyricsBlurInactive = v) } },
                            )
                            Spacer(Modifier.height(12.dp))
                            LabeledSlider(
                                title = lang.t("Размер шрифта текста", "Lyrics font size"),
                                valueText = "${(settings.lyricsFontScale * 100).roundToInt()}%",
                                value = settings.lyricsFontScale,
                                range = 0.85f..1.35f,
                                onChange = { v -> onUpdateSettings { it.copy(lyricsFontScale = v) } },
                            )
                        }
                    }
                }

                SettingsSection.AUDIO -> {
                    item(key = "dsp_and_cache") {
                        SettingsCard {
                            Row(
                                modifier = Modifier.fillMaxWidth(),
                                verticalAlignment = Alignment.CenterVertically,
                                horizontalArrangement = Arrangement.SpaceBetween,
                            ) {
                                Column(modifier = Modifier.weight(1f)) {
                                    Text(lang.t("Панель звука и 64-bit DSP", "Sound Panel & 64-bit DSP"), fontSize = 14.sp, fontWeight = FontWeight.SemiBold, color = tk.text)
                                    Text(lang.t("10-полосный EQ, свои пресеты, 8D/16D, эхо", "10-band EQ, custom presets, 8D/16D, reverb"), fontSize = 12.sp, color = tk.muted)
                                }
                                SmallChoiceChip(lang.t("Открыть", "Open"), selected = true, onClick = onOpenSoundPanel)
                            }

                            Spacer(Modifier.height(16.dp))
                            SectionTitle(lang.t("Лимит аудио-кэша", "Audio Cache Limit"))
                            Spacer(Modifier.height(8.dp))
                            val cacheOptions = listOf(512, 1024, 2048, 5120)
                            val cacheLabels = listOf(
                                lang.t("512 МБ", "512 MB"),
                                lang.t("1 ГБ", "1 GB"),
                                lang.t("2 ГБ", "2 GB"),
                                lang.t("5 ГБ", "5 GB"),
                            )
                            val curCacheIdx = cacheOptions.indexOf(settings.audioCacheMaxMb).coerceAtLeast(1)
                            RollingPillSelector(
                                labels = cacheLabels,
                                selectedIndex = curCacheIdx,
                                onSelect = { idx -> onUpdateSettings { it.copy(audioCacheMaxMb = cacheOptions[idx]) } },
                            )

                            Spacer(Modifier.height(14.dp))
                            val offlineMb = offlineBytes / (1024.0 * 1024.0)
                            Row(
                                modifier = Modifier.fillMaxWidth(),
                                verticalAlignment = Alignment.CenterVertically,
                                horizontalArrangement = Arrangement.SpaceBetween,
                            ) {
                                Column {
                                    Text(lang.t("Скачанные (Оффлайн)", "Offline Downloads"), fontSize = 14.sp, fontWeight = FontWeight.SemiBold, color = tk.text)
                                    Text(
                                        lang.t(
                                            "$offlineTrackCount треков · %.1f МБ".format(offlineMb),
                                            "$offlineTrackCount tracks · %.1f MB".format(offlineMb),
                                        ),
                                        fontSize = 12.sp,
                                        color = tk.muted,
                                    )
                                }
                                SmallChoiceChip(
                                    lang.t("Удалить все", "Delete all"),
                                    selected = false,
                                    onClick = onClearAllDownloads,
                                )
                            }

                            Spacer(Modifier.height(14.dp))
                            val mb = audioCacheBytes / (1024.0 * 1024.0)
                            Row(
                                modifier = Modifier.fillMaxWidth(),
                                verticalAlignment = Alignment.CenterVertically,
                                horizontalArrangement = Arrangement.SpaceBetween,
                            ) {
                                Column {
                                    Text(lang.t("Занято кэшем", "Used Audio Cache"), fontSize = 14.sp, fontWeight = FontWeight.SemiBold, color = tk.text)
                                    Text("%.1f МБ".format(mb), fontSize = 12.sp, color = tk.muted)
                                }
                                SmallChoiceChip(lang.t("Очистить", "Clear"), selected = false, onClick = onClearCache)
                            }
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun ThemeSwatchTile(
    preset: ThemePreset,
    selected: Boolean,
    customHue: Float,
    customIsLight: Boolean,
    lang: AppLanguage,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val tk = LocalSonaTokens.current
    val pal = paletteForPreset(preset, customHue, customIsLight)
    Surface(
        modifier = modifier.clickable(onClick = onClick),
        shape = RoundedCornerShape(14.dp),
        color = pal.background,
        border = BorderStroke(
            width = if (selected) 2.dp else 1.dp,
            color = if (selected) tk.accent else pal.raised,
        ),
    ) {
        Column(
            modifier = Modifier.padding(vertical = 8.dp, horizontal = 6.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
            verticalArrangement = Arrangement.spacedBy(5.dp),
        ) {
            Box(
                modifier = Modifier
                    .size(22.dp)
                    .clip(CircleShape)
                    .background(pal.accent),
                contentAlignment = Alignment.Center,
            ) {
                if (selected) {
                    val lum = 0.2126f * pal.accent.red + 0.7152f * pal.accent.green + 0.0722f * pal.accent.blue
                    Icon(
                        Icons.Rounded.Check,
                        contentDescription = null,
                        tint = if (lum > 0.52f) Color.Black else Color.White,
                        modifier = Modifier.size(14.dp),
                    )
                }
            }
            Text(
                text = lang.t(preset.labelRu, preset.labelEn),
                fontSize = 10.sp,
                fontWeight = if (selected) FontWeight.Bold else FontWeight.Medium,
                color = if (pal.isLight) Color(0xFF141418) else Color(0xFFF4F4F8),
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        }
    }
}

@Composable
private fun HueSliderRow(
    title: String,
    hue: Float,
    onHueChange: (Float) -> Unit,
) {
    val tk = LocalSonaTokens.current
    val preview = hsvToColor(hue, 0.75f, 0.95f)
    Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
        Row(
            modifier = Modifier.fillMaxWidth(),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.SpaceBetween,
        ) {
            Text(title, fontSize = 13.sp, color = tk.text)
            Box(
                modifier = Modifier
                    .size(20.dp)
                    .clip(CircleShape)
                    .background(preview)
                    .border(1.dp, tk.borderHover, CircleShape),
            )
        }
        Box(
            modifier = Modifier
                .fillMaxWidth()
                .height(8.dp)
                .clip(CircleShape)
                .background(
                    Brush.horizontalGradient(
                        listOf(
                            Color(0xFFFF3B30),
                            Color(0xFFFFCC00),
                            Color(0xFF34C759),
                            Color(0xFF00C7BE),
                            Color(0xFF007AFF),
                            Color(0xFFAF52DE),
                            Color(0xFFFF2D55),
                            Color(0xFFFF3B30),
                        ),
                    ),
                ),
        )
        Slider(
            value = hue.coerceIn(0f, 360f),
            onValueChange = onHueChange,
            valueRange = 0f..360f,
            colors = SliderDefaults.colors(
                thumbColor = preview,
                activeTrackColor = preview,
                inactiveTrackColor = tk.raised,
            ),
        )
    }
}

@Composable
private fun LabeledSlider(
    title: String,
    valueText: String,
    value: Float,
    range: ClosedFloatingPointRange<Float>,
    onChange: (Float) -> Unit,
) {
    val tk = LocalSonaTokens.current
    Column {
        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.SpaceBetween,
        ) {
            Text(title, fontSize = 13.sp, color = tk.text)
            Text(valueText, fontSize = 12.sp, fontWeight = FontWeight.Medium, color = tk.muted)
        }
        Slider(
            value = value.coerceIn(range.start, range.endInclusive),
            onValueChange = onChange,
            valueRange = range,
            colors = SliderDefaults.colors(
                thumbColor = tk.accent,
                activeTrackColor = tk.accent,
                inactiveTrackColor = tk.raised,
            ),
        )
    }
}

@Composable
private fun SectionTitle(text: String) {
    val tk = LocalSonaTokens.current
    Text(
        text = text,
        fontSize = 14.sp,
        fontWeight = FontWeight.SemiBold,
        color = tk.text,
    )
}

@Composable
private fun SettingsCard(content: @Composable () -> Unit) {
    val tk = LocalSonaTokens.current
    Surface(
        shape = RoundedCornerShape(tk.cardRadius),
        color = tk.surface,
        border = BorderStroke(1.dp, tk.border),
    ) {
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .padding(16.dp),
        ) {
            content()
        }
    }
}

@Composable
private fun SettingsToggleRow(
    title: String,
    subtitle: String? = null,
    checked: Boolean,
    onCheckedChange: (Boolean) -> Unit,
) {
    val tk = LocalSonaTokens.current
    Row(
        modifier = Modifier.fillMaxWidth(),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.SpaceBetween,
    ) {
        Column(modifier = Modifier.weight(1f).padding(end = 12.dp)) {
            Text(title, fontSize = 13.sp, fontWeight = FontWeight.Medium, color = tk.text)
            if (!subtitle.isNullOrBlank()) {
                Text(subtitle, fontSize = 11.sp, color = tk.muted, lineHeight = 14.sp)
            }
        }
        Switch(
            checked = checked,
            onCheckedChange = onCheckedChange,
            colors = SwitchDefaults.colors(
                checkedThumbColor = tk.onAccent,
                checkedTrackColor = tk.accent,
                uncheckedThumbColor = tk.muted,
                uncheckedTrackColor = tk.raised,
            ),
        )
    }
}

@Composable
private fun AuthorLinkChip(
    label: String,
    onClick: () -> Unit,
) {
    val tk = LocalSonaTokens.current
    Surface(
        modifier = Modifier
            .clip(CircleShape)
            .clickable(onClick = onClick),
        shape = CircleShape,
        color = tk.raised,
        border = BorderStroke(0.75.dp, tk.border),
    ) {
        Row(
            modifier = Modifier.padding(horizontal = 12.dp, vertical = 7.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(6.dp),
        ) {
            Icon(
                imageVector = Icons.Rounded.Link,
                contentDescription = null,
                tint = tk.accent,
                modifier = Modifier.size(14.dp),
            )
            Text(
                text = label,
                fontSize = 12.sp,
                fontWeight = FontWeight.Medium,
                color = tk.text,
                maxLines = 1,
            )
        }
    }
}
