package dev.kyleus.sona.ui.screens

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.expandVertically
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.shrinkVertically
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Devices
import androidx.compose.material.icons.rounded.GraphicEq
import androidx.compose.material.icons.rounded.Pause
import androidx.compose.material.icons.rounded.PlayArrow
import androidx.compose.material.icons.rounded.Refresh
import androidx.compose.material.icons.rounded.Tune
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.kyleus.sona.audio.PlaybackUiState
import dev.kyleus.sona.data.PersistedLibrary
import dev.kyleus.sona.model.AppLanguage
import dev.kyleus.sona.model.AppSettings
import dev.kyleus.sona.model.BackgroundMode
import dev.kyleus.sona.model.CollectionSummary
import dev.kyleus.sona.model.DownloadTaskState
import dev.kyleus.sona.model.Track
import dev.kyleus.sona.model.WaveLanguage
import dev.kyleus.sona.model.WaveMood
import dev.kyleus.sona.ui.SonaUiState
import dev.kyleus.sona.ui.components.AmbientTopWash
import dev.kyleus.sona.ui.components.HeroWaveCanvas
import dev.kyleus.sona.ui.components.RollingPillSelector
import dev.kyleus.sona.ui.components.SmallChoiceChip
import dev.kyleus.sona.ui.components.SonaLogoMark
import dev.kyleus.sona.ui.components.TrackArtwork
import dev.kyleus.sona.ui.components.TrackRowItem
import dev.kyleus.sona.ui.theme.LocalSonaTokens

@Composable
fun HomeScreen(
    ui: SonaUiState,
    playback: PlaybackUiState,
    library: PersistedLibrary,
    downloads: Map<String, DownloadTaskState>,
    connectConnected: Boolean,
    settings: AppSettings,
    bottomPadding: PaddingValues,
    onPlayWave: () -> Unit,
    onPlayWaveAt: (Int) -> Unit,
    onToggleWaveConfig: () -> Unit,
    onSelectMood: (WaveMood) -> Unit,
    onSelectWaveLang: (WaveLanguage) -> Unit,
    onPlayTracks: (List<Track>, Int) -> Unit,
    onOpenCollection: (CollectionSummary) -> Unit,
    onToggleLike: (Track) -> Unit,
    onToggleDownload: (Track) -> Unit,
    onPlayNext: (Track) -> Unit,
    onAddToPlaylist: (Track) -> Unit,
    onDislike: (Track) -> Unit,
    onOpenSoundPanel: () -> Unit,
    onOpenConnect: () -> Unit,
    onRefresh: () -> Unit,
) {
    val tk = LocalSonaTokens.current
    val lang = settings.language
    val reduceAnimations = settings.reduceAnimations
    val haptic = LocalHapticFeedback.current
    val likedIds = library.likedTracks.map { it.id }.toSet()

    Box(modifier = Modifier.fillMaxSize()) {
        if (settings.backgroundMode == BackgroundMode.SOLID) {
            AmbientTopWash(accent = tk.accent)
        }

        LazyColumn(
            modifier = Modifier
                .fillMaxSize()
                .statusBarsPadding(),
            contentPadding = PaddingValues(
                top = 8.dp,
                bottom = bottomPadding.calculateBottomPadding() + 18.dp,
            ),
            verticalArrangement = Arrangement.spacedBy(20.dp),
        ) {
            // Top Brand Header
            item(key = "header") {
                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .padding(horizontal = 18.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.SpaceBetween,
                ) {
                    Row(
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(10.dp),
                    ) {
                        SonaLogoMark(size = 26.dp, tint = tk.text)
                        Text(
                            text = "Sona",
                            fontSize = 22.sp,
                            fontWeight = FontWeight.Bold,
                            color = tk.text,
                            letterSpacing = (-0.5).sp,
                        )
                    }

                    Row(horizontalArrangement = Arrangement.spacedBy(2.dp)) {
                        IconButton(onClick = onOpenConnect) {
                            Box {
                                Icon(
                                    Icons.Rounded.Devices,
                                    contentDescription = "Sona Connect",
                                    tint = if (connectConnected) tk.accent else tk.muted,
                                )
                                if (connectConnected) {
                                    Box(
                                        modifier = Modifier
                                            .align(Alignment.TopEnd)
                                            .size(7.dp)
                                            .clip(CircleShape)
                                            .background(tk.accent),
                                    )
                                }
                            }
                        }
                        IconButton(onClick = onOpenSoundPanel) {
                            Icon(Icons.Rounded.GraphicEq, contentDescription = null, tint = tk.muted)
                        }
                        IconButton(onClick = onRefresh) {
                            Icon(Icons.Rounded.Refresh, contentDescription = null, tint = tk.muted)
                        }
                    }
                }
            }

            // "Моя волна" Hero Card with animated DotBlob Canvas + 12 Moods Drawer
            item(key = "wave_hero") {
                Column(
                    modifier = Modifier
                        .fillMaxWidth()
                        .padding(horizontal = 16.dp),
                    verticalArrangement = Arrangement.spacedBy(12.dp),
                ) {
                    Surface(
                        modifier = Modifier
                            .fillMaxWidth()
                            .height(176.dp)
                            .clickable {
                                haptic.performHapticFeedback(HapticFeedbackType.TextHandleMove)
                                onPlayWave()
                            },
                        shape = RoundedCornerShape(tk.cardRadius),
                        color = tk.surface,
                        border = BorderStroke(1.dp, tk.border),
                    ) {
                        Box(modifier = Modifier.fillMaxSize()) {
                            HeroWaveCanvas(
                                style = settings.heroWaveStyle,
                                accent = tk.accent,
                                playing = playback.playingWave && playback.isPlaying,
                                reduceAnimations = reduceAnimations,
                                modifier = Modifier.fillMaxSize(),
                            )

                            Column(
                                modifier = Modifier
                                    .fillMaxSize()
                                    .padding(20.dp),
                                verticalArrangement = Arrangement.SpaceBetween,
                            ) {
                                Row(
                                    modifier = Modifier.fillMaxWidth(),
                                    horizontalArrangement = Arrangement.SpaceBetween,
                                    verticalAlignment = Alignment.CenterVertically,
                                ) {
                                    Surface(
                                        shape = CircleShape,
                                        color = tk.fillActive,
                                        border = BorderStroke(0.75.dp, tk.border),
                                    ) {
                                        Text(
                                            text = buildString {
                                                append(ui.waveMood.label(lang))
                                                if (ui.waveLanguage != WaveLanguage.ANY) {
                                                    append(" · ")
                                                    append(ui.waveLanguage.label(lang))
                                                }
                                            },
                                            fontSize = 11.sp,
                                            fontWeight = FontWeight.Medium,
                                            color = tk.text,
                                            modifier = Modifier.padding(horizontal = 10.dp, vertical = 4.dp),
                                        )
                                    }

                                    Surface(
                                        modifier = Modifier.clickable(onClick = onToggleWaveConfig),
                                        shape = CircleShape,
                                        color = if (ui.waveConfigOpen) tk.accent else tk.fillActive,
                                    ) {
                                        Row(
                                            modifier = Modifier.padding(horizontal = 11.dp, vertical = 6.dp),
                                            verticalAlignment = Alignment.CenterVertically,
                                            horizontalArrangement = Arrangement.spacedBy(5.dp),
                                        ) {
                                            Icon(
                                                imageVector = Icons.Rounded.Tune,
                                                contentDescription = null,
                                                tint = if (ui.waveConfigOpen) tk.onAccent else tk.text,
                                                modifier = Modifier.size(14.dp),
                                            )
                                            Text(
                                                text = lang.t("Настроить", "Tune"),
                                                fontSize = 11.sp,
                                                fontWeight = FontWeight.Medium,
                                                color = if (ui.waveConfigOpen) tk.onAccent else tk.text,
                                            )
                                        }
                                    }
                                }

                                Row(
                                    modifier = Modifier.fillMaxWidth(),
                                    verticalAlignment = Alignment.Bottom,
                                    horizontalArrangement = Arrangement.SpaceBetween,
                                ) {
                                    Column {
                                        Text(
                                            text = lang.t("Моя волна", "My Wave"),
                                            fontSize = 28.sp,
                                            fontWeight = FontWeight.Bold,
                                            color = tk.text,
                                            letterSpacing = (-0.7).sp,
                                        )
                                        Text(
                                            text = lang.t(
                                                "Подстраивается под твой вкус",
                                                "Adapts live to your taste",
                                            ),
                                            fontSize = 12.sp,
                                            color = tk.muted,
                                        )
                                    }

                                    Box(
                                        modifier = Modifier
                                            .size(52.dp)
                                            .clip(CircleShape)
                                            .background(tk.accent),
                                        contentAlignment = Alignment.Center,
                                    ) {
                                        if (ui.waveLoading && ui.waveTracks.isEmpty()) {
                                            CircularProgressIndicator(
                                                color = tk.onAccent,
                                                strokeWidth = 2.4.dp,
                                                modifier = Modifier.size(22.dp),
                                            )
                                        } else {
                                            Icon(
                                                imageVector = if (playback.playingWave && playback.isPlaying) {
                                                    Icons.Rounded.Pause
                                                } else {
                                                    Icons.Rounded.PlayArrow
                                                },
                                                contentDescription = null,
                                                tint = tk.onAccent,
                                                modifier = Modifier.size(28.dp),
                                            )
                                        }
                                    }
                                }
                            }
                        }
                    }

                    // Expandable 12 Moods + Language Filter
                    AnimatedVisibility(
                        visible = ui.waveConfigOpen,
                        enter = expandVertically() + fadeIn(),
                        exit = shrinkVertically() + fadeOut(),
                    ) {
                        Surface(
                            shape = RoundedCornerShape(20.dp),
                            color = tk.surface,
                            border = BorderStroke(1.dp, tk.border),
                        ) {
                            Column(
                                modifier = Modifier
                                    .fillMaxWidth()
                                    .padding(14.dp),
                                verticalArrangement = Arrangement.spacedBy(12.dp),
                            ) {
                                Text(
                                    text = lang.t("Какое настроение?", "Choose your mood"),
                                    fontSize = 13.sp,
                                    fontWeight = FontWeight.SemiBold,
                                    color = tk.text,
                                )
                                val moods = WaveMood.entries
                                for (rowStart in moods.indices step 3) {
                                    Row(
                                        modifier = Modifier.fillMaxWidth(),
                                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                                    ) {
                                        for (col in 0 until 3) {
                                            val mood = moods.getOrNull(rowStart + col)
                                            if (mood != null) {
                                                val selected = ui.waveMood == mood
                                                Surface(
                                                    modifier = Modifier
                                                        .weight(1f)
                                                        .clickable { onSelectMood(mood) },
                                                    shape = RoundedCornerShape(12.dp),
                                                    color = if (selected) tk.accent else tk.raised,
                                                    border = if (selected) null else BorderStroke(0.75.dp, tk.border),
                                                ) {
                                                    Box(
                                                        modifier = Modifier.padding(vertical = 10.dp),
                                                        contentAlignment = Alignment.Center,
                                                    ) {
                                                        Text(
                                                            text = mood.label(lang),
                                                            fontSize = 12.sp,
                                                            fontWeight = if (selected) FontWeight.SemiBold else FontWeight.Medium,
                                                            color = if (selected) tk.onAccent else tk.text,
                                                            maxLines = 1,
                                                        )
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }

                                Text(
                                    text = lang.t("Язык треков", "Track language"),
                                    fontSize = 12.sp,
                                    color = tk.muted,
                                )
                                RollingPillSelector(
                                    labels = WaveLanguage.entries.map { it.label(lang) },
                                    selectedIndex = WaveLanguage.entries.indexOf(ui.waveLanguage),
                                    onSelect = { onSelectWaveLang(WaveLanguage.entries[it]) },
                                )
                            }
                        }
                    }
                }
            }

            // Recent Listening strip
            if (library.history.isNotEmpty()) {
                item(key = "recent_header") {
                    SectionHeading(lang.t("Недавнее", "Recently Played"))
                }
                item(key = "recent_row") {
                    val recent = library.history.take(12)
                    LazyRow(
                        contentPadding = PaddingValues(horizontal = 16.dp),
                        horizontalArrangement = Arrangement.spacedBy(12.dp),
                    ) {
                        itemsIndexed(recent, key = { _, t -> "recent_${t.id}" }) { idx, track ->
                            Column(
                                modifier = Modifier
                                    .width(126.dp)
                                    .clickable { onPlayTracks(recent, idx) },
                            ) {
                                TrackArtwork(
                                    url = track.thumbnailUrl,
                                    size = 126.dp,
                                    cornerRadius = tk.coverRadius,
                                    localCoverPath = library.downloadedTracks[track.id]?.coverPath,
                                )
                                Spacer(Modifier.height(7.dp))
                                Text(
                                    text = track.title,
                                    fontSize = 13.sp,
                                    fontWeight = FontWeight.Medium,
                                    color = tk.text,
                                    maxLines = 1,
                                    overflow = TextOverflow.Ellipsis,
                                    modifier = Modifier.padding(horizontal = 2.dp),
                                )
                                Text(
                                    text = track.artist,
                                    fontSize = 11.sp,
                                    color = tk.muted,
                                    maxLines = 1,
                                    overflow = TextOverflow.Ellipsis,
                                    modifier = Modifier.padding(horizontal = 2.dp),
                                )
                            }
                        }
                    }
                }
            }

            // Wave Picks Preview
            if (ui.waveTracks.isNotEmpty()) {
                item(key = "wave_picks_header") {
                    SectionHeading(lang.t("Подобрано для тебя", "Picked for you"))
                }
                itemsIndexed(
                    ui.waveTracks.take(8),
                    key = { _, t -> "wave_${t.id}" },
                ) { idx, track ->
                    TrackRowItem(
                        track = track,
                        isCurrent = playback.currentTrack?.id == track.id,
                        isPlaying = playback.isPlaying,
                        isLiked = track.id in likedIds,
                        lang = lang,
                        onClick = { onPlayWaveAt(idx) },
                        onToggleLike = { onToggleLike(track) },
                        onPlayNext = { onPlayNext(track) },
                        onAddToPlaylist = { onAddToPlaylist(track) },
                        onDislike = { onDislike(track) },
                        isDownloaded = library.downloadedTracks.containsKey(track.id),
                        downloadTask = downloads[track.id],
                        localCoverPath = library.downloadedTracks[track.id]?.coverPath,
                        onToggleDownload = { onToggleDownload(track) },
                        modifier = Modifier.padding(horizontal = 6.dp),
                    )
                }
            }

            // Dynamic YouTube Music Home Sections
            ui.homeSections.take(5).forEachIndexed { secIdx, section ->
                item(key = "sec_h_$secIdx") {
                    SectionHeading(section.title)
                }
                if (section.collections.isNotEmpty()) {
                    item(key = "sec_c_$secIdx") {
                        LazyRow(
                            contentPadding = PaddingValues(horizontal = 16.dp),
                            horizontalArrangement = Arrangement.spacedBy(12.dp),
                        ) {
                            items(section.collections.take(12), key = { "col_${secIdx}_${it.id}" }) { col ->
                                Column(
                                    modifier = Modifier
                                        .width(140.dp)
                                        .clickable { onOpenCollection(col) },
                                ) {
                                    TrackArtwork(
                                        url = col.thumbnailUrl,
                                        size = 140.dp,
                                        cornerRadius = if (col.isArtist) 70.dp else tk.coverRadius,
                                    )
                                    Spacer(Modifier.height(8.dp))
                                    Text(
                                        text = col.title,
                                        fontSize = 13.sp,
                                        fontWeight = FontWeight.Medium,
                                        color = tk.text,
                                        maxLines = 1,
                                        overflow = TextOverflow.Ellipsis,
                                        modifier = Modifier.padding(horizontal = 2.dp),
                                    )
                                    if (col.subtitle.isNotBlank()) {
                                        Text(
                                            text = col.subtitle,
                                            fontSize = 11.sp,
                                            color = tk.muted,
                                            maxLines = 1,
                                            overflow = TextOverflow.Ellipsis,
                                            modifier = Modifier.padding(horizontal = 2.dp),
                                        )
                                    }
                                }
                            }
                        }
                    }
                } else if (section.tracks.isNotEmpty()) {
                    itemsIndexed(
                        section.tracks.take(6),
                        key = { _, t -> "sec_t_${secIdx}_${t.id}" },
                    ) { idx, track ->
                        TrackRowItem(
                            track = track,
                            isCurrent = playback.currentTrack?.id == track.id,
                            isPlaying = playback.isPlaying,
                            isLiked = track.id in likedIds,
                            lang = lang,
                            onClick = { onPlayTracks(section.tracks, idx) },
                            onToggleLike = { onToggleLike(track) },
                            onPlayNext = { onPlayNext(track) },
                            onAddToPlaylist = { onAddToPlaylist(track) },
                            isDownloaded = library.downloadedTracks.containsKey(track.id),
                            downloadTask = downloads[track.id],
                            localCoverPath = library.downloadedTracks[track.id]?.coverPath,
                            onToggleDownload = { onToggleDownload(track) },
                            modifier = Modifier.padding(horizontal = 6.dp),
                        )
                    }
                }
            }
        }
    }
}

@Composable
fun SectionHeading(title: String, modifier: Modifier = Modifier) {
    val tk = LocalSonaTokens.current
    Text(
        text = title,
        fontSize = 18.sp,
        fontWeight = FontWeight.Bold,
        color = tk.text,
        letterSpacing = (-0.3).sp,
        modifier = modifier.padding(horizontal = 18.dp),
    )
}
