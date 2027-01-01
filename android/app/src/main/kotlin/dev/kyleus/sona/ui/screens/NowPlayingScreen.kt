package dev.kyleus.sona.ui.screens

import android.os.SystemClock
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.FastOutSlowInEasing
import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.RepeatMode
import androidx.compose.animation.core.Spring
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectHorizontalDragGestures
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.QueueMusic
import androidx.compose.material.icons.rounded.Close
import androidx.compose.material.icons.rounded.Computer
import androidx.compose.material.icons.rounded.Devices
import androidx.compose.material.icons.rounded.Download
import androidx.compose.material.icons.rounded.DownloadDone
import androidx.compose.material.icons.rounded.Favorite
import androidx.compose.material.icons.rounded.FavoriteBorder
import androidx.compose.material.icons.rounded.GraphicEq
import androidx.compose.material.icons.rounded.KeyboardArrowDown
import androidx.compose.material.icons.rounded.Lyrics
import androidx.compose.material.icons.rounded.Pause
import androidx.compose.material.icons.rounded.PlayArrow
import androidx.compose.material.icons.rounded.Repeat
import androidx.compose.material.icons.rounded.RepeatOne
import androidx.compose.material.icons.rounded.Shuffle
import androidx.compose.material.icons.rounded.SkipNext
import androidx.compose.material.icons.rounded.SkipPrevious
import androidx.compose.material.icons.rounded.ThumbDownOffAlt
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.blur
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.rotate
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.TransformOrigin
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.input.pointer.util.VelocityTracker
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import coil.compose.AsyncImage
import dev.kyleus.sona.audio.PlaybackUiState
import dev.kyleus.sona.model.AppSettings
import dev.kyleus.sona.model.ConnectSessionState
import dev.kyleus.sona.model.CoverShape
import dev.kyleus.sona.model.DownloadStatus
import dev.kyleus.sona.model.DownloadTaskState
import dev.kyleus.sona.model.LyricLine
import dev.kyleus.sona.model.LyricWord
import dev.kyleus.sona.model.LyricsDocument
import dev.kyleus.sona.model.PlayerBackdropMode
import dev.kyleus.sona.model.PlayerTitleAlign
import dev.kyleus.sona.model.RepeatMode as SonaRepeatMode
import dev.kyleus.sona.model.TrackSourceType
import dev.kyleus.sona.ui.components.PlayerVisualizerBar
import dev.kyleus.sona.ui.components.SonaSeekBar
import dev.kyleus.sona.ui.components.TrackArtwork
import dev.kyleus.sona.ui.theme.LocalSonaTokens
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import java.io.File
import kotlin.math.abs
import kotlin.math.floor

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun NowPlayingScreen(
    playback: PlaybackUiState,
    connect: ConnectSessionState,
    lyrics: LyricsDocument?,
    lyricsLoading: Boolean,
    lyricsOpen: Boolean,
    queueSheetOpen: Boolean,
    isLiked: Boolean,
    isDownloaded: Boolean,
    downloadTask: DownloadTaskState?,
    localCoverPath: String?,
    settings: AppSettings,
    onCollapse: () -> Unit,
    onTogglePlayPause: () -> Unit,
    onNext: () -> Unit,
    onPrevious: () -> Unit,
    onSeek: (Long) -> Unit,
    onToggleShuffle: () -> Unit,
    onCycleRepeat: () -> Unit,
    onToggleLike: () -> Unit,
    onToggleDownload: () -> Unit,
    onDislike: () -> Unit,
    onToggleLyrics: () -> Unit,
    onOpenSoundPanel: () -> Unit,
    onOpenConnect: () -> Unit,
    onUpdateSettings: ((AppSettings) -> AppSettings) -> Unit,
    onSetQueueSheetOpen: (Boolean) -> Unit,
    onJumpToQueueIndex: (Int) -> Unit,
    onRemoveFromQueue: (Int) -> Unit,
) {
    val track = playback.currentTrack ?: return
    val tk = LocalSonaTokens.current
    val lang = settings.language
    val haptic = LocalHapticFeedback.current
    fun buzz() {
        if (settings.hapticsEnabled) {
            haptic.performHapticFeedback(HapticFeedbackType.TextHandleMove)
        }
    }

    var seeking by remember { mutableStateOf(false) }
    var seekFraction by remember { mutableFloatStateOf(0f) }

    val durationMs = playback.durationMs.coerceAtLeast(1L)
    val liveFrac = (playback.positionMs.toFloat() / durationMs.toFloat()).coerceIn(0f, 1f)
    val displayFrac = if (seeking) seekFraction else liveFrac
    val displayPosMs = if (seeking) (seekFraction * durationMs).toLong() else playback.positionMs
    val artModel: Any? = remember(localCoverPath, track.id, track.thumbnailUrl) {
        localCoverPath?.let(::File)?.takeIf { it.isFile } ?: track.highResThumbnail()
    }

    Box(
        modifier = Modifier
            .fillMaxSize()
            .background(
                when (settings.playerBackdropMode) {
                    PlayerBackdropMode.AMOLED_DARK -> Color.Black
                    PlayerBackdropMode.APP_BACKDROP -> Color(0x99000000)
                    PlayerBackdropMode.BLURRED_COVER -> Color(0xFF09090B)
                },
            ),
    ) {
        if (settings.playerBackdropMode == PlayerBackdropMode.BLURRED_COVER) {
            if (artModel != null && (artModel !is String || artModel.isNotBlank())) {
                AsyncImage(
                    model = artModel,
                    contentDescription = null,
                    contentScale = ContentScale.Crop,
                    modifier = Modifier
                        .fillMaxSize()
                        .blur(64.dp),
                )
            }
            Box(
                modifier = Modifier
                    .fillMaxSize()
                    .background(
                        Brush.verticalGradient(
                            listOf(
                                Color(0xB809090B),
                                Color(0xD409090B),
                                Color(0xF509090B),
                            ),
                        ),
                    ),
            )
        } else if (settings.playerBackdropMode == PlayerBackdropMode.APP_BACKDROP) {
            Box(
                modifier = Modifier
                    .fillMaxSize()
                    .background(
                        Brush.verticalGradient(
                            listOf(
                                Color(0x66000000),
                                Color(0x99000000),
                                Color(0xCC000000),
                            ),
                        ),
                    ),
            )
        }

        Column(
            modifier = Modifier
                .fillMaxSize()
                .statusBarsPadding()
                .navigationBarsPadding()
                .padding(horizontal = 24.dp, vertical = 10.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
        ) {
            // Top bar
            Row(
                modifier = Modifier.fillMaxWidth(),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.SpaceBetween,
            ) {
                IconButton(onClick = onCollapse) {
                    Icon(Icons.Rounded.KeyboardArrowDown, contentDescription = null, tint = Color.White, modifier = Modifier.size(30.dp))
                }

                Column(
                    horizontalAlignment = Alignment.CenterHorizontally,
                    modifier = Modifier.clickable(enabled = connect.isRemoteActive, onClick = onOpenConnect),
                ) {
                    if (connect.isRemoteActive) {
                        Row(
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(5.dp),
                        ) {
                            Icon(Icons.Rounded.Computer, null, tint = tk.accent, modifier = Modifier.size(13.dp))
                            Text(
                                text = lang.t(
                                    "ИГРАЕТ НА ${(connect.activeDevice?.name ?: "ПК").uppercase()}",
                                    "PLAYING ON ${(connect.activeDevice?.name ?: "PC").uppercase()}",
                                ),
                                fontSize = 10.sp,
                                fontWeight = FontWeight.Bold,
                                color = tk.accent,
                                letterSpacing = 0.8.sp,
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                            )
                        }
                    } else {
                        Text(
                            text = if (playback.playingWave) lang.t("МОЯ ВОЛНА", "MY WAVE") else "SONA",
                            fontSize = 10.sp,
                            fontWeight = FontWeight.SemiBold,
                            color = Color.White.copy(alpha = 0.6f),
                            letterSpacing = 1.4.sp,
                        )
                        playback.formatLabel?.let { fmt ->
                            Text(
                                text = fmt,
                                fontSize = 10.sp,
                                color = tk.accent,
                                fontWeight = FontWeight.Medium,
                            )
                        }
                    }
                }

                IconButton(onClick = onOpenSoundPanel) {
                    Icon(Icons.Rounded.GraphicEq, contentDescription = null, tint = Color.White)
                }
            }

            Spacer(Modifier.height(10.dp))

            // Center Stage: Artwork (+ optional live visualizer) OR Desktop-grade 120Hz Karaoke Lyrics
            Box(
                modifier = Modifier
                    .weight(1f)
                    .fillMaxWidth(),
                contentAlignment = Alignment.Center,
            ) {
                AnimatedContent(targetState = lyricsOpen, label = "artwork_or_lyrics") { showLyrics ->
                    if (showLyrics) {
                        val matchedLyrics = lyrics?.takeIf { it.trackId == track.id }
                        val latestPlayback by rememberUpdatedState(playback)
                        SyncedLyricsPane(
                            trackId = track.id,
                            isPlaying = playback.isPlaying,
                            playbackSpeed = playback.playbackSpeed,
                            positionProvider = { latestPlayback.positionMs },
                            updatedElapsedProvider = { latestPlayback.positionUpdatedAtElapsedMs },
                            lyrics = matchedLyrics,
                            loading = lyricsLoading || (lyrics != null && matchedLyrics == null),
                            settings = settings,
                            accent = tk.accent,
                            onSeek = onSeek,
                            onUpdateSettings = onUpdateSettings,
                        )
                    } else {
                        val nextTrack = when {
                            playback.currentIndex + 1 in playback.queue.indices -> playback.queue[playback.currentIndex + 1]
                            playback.repeatMode == SonaRepeatMode.ALL && playback.queue.size > 1 -> playback.queue.first()
                            else -> null
                        }
                        val prevTrack = when {
                            playback.currentIndex - 1 in playback.queue.indices -> playback.queue[playback.currentIndex - 1]
                            playback.repeatMode == SonaRepeatMode.ALL && playback.queue.size > 1 -> playback.queue.last()
                            else -> null
                        }
                        Column(
                            modifier = Modifier.fillMaxSize(),
                            horizontalAlignment = Alignment.CenterHorizontally,
                            verticalArrangement = Arrangement.Center,
                        ) {
                            PlayerArtworkStage(
                                trackId = track.id,
                                model = artModel,
                                prevModel = prevTrack?.highResThumbnail(),
                                nextModel = nextTrack?.highResThumbnail(),
                                coverShape = settings.coverShape,
                                isPlaying = playback.isPlaying && !settings.reduceAnimations,
                                reduceAnimations = settings.reduceAnimations,
                                onSwipeNext = {
                                    buzz()
                                    onNext()
                                },
                                onSwipePrevious = {
                                    buzz()
                                    onPrevious()
                                },
                                onThresholdHaptic = { buzz() },
                            )
                            Spacer(Modifier.height(14.dp))
                            PlayerVisualizerBar(
                                style = settings.visualizerStyle,
                                isPlaying = playback.isPlaying,
                                reduceAnimations = settings.reduceAnimations,
                                accent = tk.accent,
                                modifier = Modifier.padding(horizontal = 20.dp),
                            )
                        }
                    }
                }
            }

            Spacer(Modifier.height(14.dp))

            // Title, Artist & Like/Dislike (respects PlayerTitleAlign!)
            val titleAlign = when (settings.playerTitleAlign) {
                PlayerTitleAlign.LEFT -> TextAlign.Start
                PlayerTitleAlign.CENTER -> TextAlign.Center
                PlayerTitleAlign.RIGHT -> TextAlign.End
            }
            Row(
                modifier = Modifier.fillMaxWidth(),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                if (settings.playerTitleAlign == PlayerTitleAlign.CENTER) {
                    IconButton(onClick = onDislike) {
                        Icon(Icons.Rounded.ThumbDownOffAlt, null, tint = Color.White.copy(alpha = 0.55f))
                    }
                }
                Column(
                    modifier = Modifier.weight(1f),
                    horizontalAlignment = when (settings.playerTitleAlign) {
                        PlayerTitleAlign.LEFT -> Alignment.Start
                        PlayerTitleAlign.CENTER -> Alignment.CenterHorizontally
                        PlayerTitleAlign.RIGHT -> Alignment.End
                    },
                ) {
                    Text(
                        text = track.title,
                        fontSize = 22.sp,
                        fontWeight = FontWeight.Bold,
                        color = Color.White,
                        textAlign = titleAlign,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                    Spacer(Modifier.height(3.dp))
                    Text(
                        text = track.artist,
                        fontSize = 15.sp,
                        color = Color.White.copy(alpha = 0.65f),
                        textAlign = titleAlign,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
                if (settings.playerTitleAlign != PlayerTitleAlign.CENTER) {
                    IconButton(onClick = onDislike) {
                        Icon(Icons.Rounded.ThumbDownOffAlt, null, tint = Color.White.copy(alpha = 0.55f))
                    }
                }
                IconButton(
                    onClick = {
                        buzz()
                        onToggleLike()
                    },
                ) {
                    Icon(
                        imageVector = if (isLiked) Icons.Rounded.Favorite else Icons.Rounded.FavoriteBorder,
                        contentDescription = null,
                        tint = if (isLiked) tk.accent else Color.White.copy(alpha = 0.7f),
                        modifier = Modifier.size(26.dp),
                    )
                }
            }

            Spacer(Modifier.height(10.dp))

            // 6-Style Customizable Seek Bar
            SonaSeekBar(
                fraction = displayFrac,
                style = settings.seekBarStyle,
                trackId = track.id,
                isPlaying = playback.isPlaying,
                reduceAnimations = settings.reduceAnimations,
                activeColor = Color.White,
                inactiveColor = Color.White.copy(alpha = 0.22f),
                onScrub = { frac ->
                    seeking = true
                    seekFraction = frac
                },
                onScrubFinished = { frac ->
                    onSeek((frac * durationMs).toLong())
                    seeking = false
                },
            )
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(horizontal = 2.dp),
                horizontalArrangement = Arrangement.SpaceBetween,
            ) {
                Text(formatMs(displayPosMs), fontSize = 11.sp, color = Color.White.copy(alpha = 0.55f))
                Text(formatMs(playback.durationMs), fontSize = 11.sp, color = Color.White.copy(alpha = 0.55f))
            }

            Spacer(Modifier.height(14.dp))

            // Transport Controls
            Row(
                modifier = Modifier.fillMaxWidth(),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.SpaceEvenly,
            ) {
                IconButton(onClick = onToggleShuffle) {
                    Icon(
                        Icons.Rounded.Shuffle,
                        contentDescription = null,
                        tint = if (playback.shuffle) tk.accent else Color.White.copy(alpha = 0.5f),
                        modifier = Modifier.size(24.dp),
                    )
                }

                IconButton(
                    onClick = {
                        buzz()
                        onPrevious()
                    },
                    modifier = Modifier.size(50.dp),
                ) {
                    Icon(Icons.Rounded.SkipPrevious, contentDescription = null, tint = Color.White, modifier = Modifier.size(36.dp))
                }

                Box(
                    modifier = Modifier
                        .size(68.dp)
                        .clip(CircleShape)
                        .background(Color.White)
                        .clickable {
                            buzz()
                            onTogglePlayPause()
                        },
                    contentAlignment = Alignment.Center,
                ) {
                    if (playback.isBuffering && !playback.isPlaying) {
                        CircularProgressIndicator(
                            color = Color(0xFF09090B),
                            strokeWidth = 3.dp,
                            modifier = Modifier.size(28.dp),
                        )
                    } else {
                        Icon(
                            imageVector = if (playback.isPlaying) Icons.Rounded.Pause else Icons.Rounded.PlayArrow,
                            contentDescription = null,
                            tint = Color(0xFF09090B),
                            modifier = Modifier.size(36.dp),
                        )
                    }
                }

                IconButton(
                    onClick = {
                        buzz()
                        onNext()
                    },
                    modifier = Modifier.size(50.dp),
                ) {
                    Icon(Icons.Rounded.SkipNext, contentDescription = null, tint = Color.White, modifier = Modifier.size(36.dp))
                }

                IconButton(onClick = onCycleRepeat) {
                    val icon = if (playback.repeatMode == SonaRepeatMode.ONE) Icons.Rounded.RepeatOne else Icons.Rounded.Repeat
                    Icon(
                        icon,
                        contentDescription = null,
                        tint = if (playback.repeatMode != SonaRepeatMode.OFF) tk.accent else Color.White.copy(alpha = 0.5f),
                        modifier = Modifier.size(24.dp),
                    )
                }
            }

            Spacer(Modifier.height(16.dp))

            // Bottom Action Row (Lyrics / Sona Connect / Download / Queue) — Spotify Connect layout!
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceEvenly,
                verticalAlignment = Alignment.CenterVertically,
            ) {
                PlayerFooterPill(
                    icon = Icons.Rounded.Lyrics,
                    label = lang.t("Текст", "Lyrics"),
                    active = lyricsOpen,
                    accentTint = null,
                    onClick = onToggleLyrics,
                )
                PlayerFooterPill(
                    icon = Icons.Rounded.Devices,
                    label = if (connect.isRemoteActive) {
                        (connect.activeDevice?.name ?: "PC").take(8)
                    } else {
                        lang.t("Коннект", "Connect")
                    },
                    active = connect.connected,
                    accentTint = if (connect.connected) tk.accent else null,
                    onClick = onOpenConnect,
                )
                if (track.sourceType == TrackSourceType.YOUTUBE_MUSIC) {
                    val activeDl = downloadTask?.takeIf { it.status != DownloadStatus.FAILED }
                    PlayerFooterPill(
                        icon = if (isDownloaded) Icons.Rounded.DownloadDone else Icons.Rounded.Download,
                        label = when {
                            activeDl?.status == DownloadStatus.DOWNLOADING -> "${(activeDl.progress * 100).toInt()}%"
                            activeDl?.status == DownloadStatus.QUEUED -> lang.t("Очер.", "Queue")
                            isDownloaded -> lang.t("Оффлайн", "Saved")
                            else -> lang.t("Скачать", "Save")
                        },
                        active = isDownloaded || activeDl != null,
                        accentTint = null,
                        onClick = onToggleDownload,
                    )
                }
                PlayerFooterPill(
                    icon = Icons.AutoMirrored.Rounded.QueueMusic,
                    label = lang.t("Очередь", "Queue"),
                    active = queueSheetOpen,
                    accentTint = null,
                    onClick = { onSetQueueSheetOpen(true) },
                )
            }

            Spacer(Modifier.height(8.dp))
        }
    }

    if (queueSheetOpen) {
        ModalBottomSheet(
            onDismissRequest = { onSetQueueSheetOpen(false) },
            sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true),
            containerColor = tk.surface,
        ) {
            Column(
                modifier = Modifier
                    .fillMaxWidth()
                    .navigationBarsPadding()
                    .padding(bottom = 16.dp),
            ) {
                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .padding(horizontal = 20.dp, vertical = 10.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.SpaceBetween,
                ) {
                    Text(
                        text = lang.t("Очередь (${playback.queue.size})", "Queue (${playback.queue.size})"),
                        fontSize = 18.sp,
                        fontWeight = FontWeight.Bold,
                        color = tk.text,
                    )
                    Surface(
                        modifier = Modifier.clickable {
                            buzz()
                            onToggleShuffle()
                        },
                        shape = CircleShape,
                        color = if (playback.shuffle) tk.accent.copy(alpha = 0.2f) else tk.raised,
                        border = BorderStroke(
                            1.dp,
                            if (playback.shuffle) tk.accent.copy(alpha = 0.5f) else tk.border,
                        ),
                    ) {
                        Row(
                            modifier = Modifier.padding(horizontal = 12.dp, vertical = 6.dp),
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(5.dp),
                        ) {
                            Icon(
                                Icons.Rounded.Shuffle,
                                contentDescription = null,
                                tint = if (playback.shuffle) tk.accent else tk.muted,
                                modifier = Modifier.size(16.dp),
                            )
                            Text(
                                text = if (playback.shuffle) lang.t("Микс вкл", "Shuffle on") else lang.t("Перемешать", "Shuffle"),
                                fontSize = 12.sp,
                                fontWeight = FontWeight.Medium,
                                color = if (playback.shuffle) tk.accent else tk.text,
                            )
                        }
                    }
                }
                LazyColumn(modifier = Modifier.height(420.dp)) {
                    itemsIndexed(playback.queue, key = { idx, t -> "q_${idx}_${t.id}" }) { idx, tr ->
                        val isCur = idx == playback.currentIndex
                        Row(
                            modifier = Modifier
                                .fillMaxWidth()
                                .background(if (isCur) tk.fillSubtle else Color.Transparent)
                                .clickable { onJumpToQueueIndex(idx) }
                                .padding(horizontal = 18.dp, vertical = 8.dp),
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            TrackArtwork(url = tr.thumbnailUrl, size = 42.dp, cornerRadius = tk.coverRadius)
                            Spacer(Modifier.width(12.dp))
                            Column(modifier = Modifier.weight(1f)) {
                                Text(
                                    tr.title,
                                    fontSize = 14.sp,
                                    fontWeight = if (isCur) FontWeight.SemiBold else FontWeight.Medium,
                                    color = if (isCur) tk.accent else tk.text,
                                    maxLines = 1,
                                    overflow = TextOverflow.Ellipsis,
                                )
                                Text(tr.artist, fontSize = 12.sp, color = tk.muted, maxLines = 1, overflow = TextOverflow.Ellipsis)
                            }
                            if (!isCur && !connect.isRemoteActive) {
                                IconButton(onClick = { onRemoveFromQueue(idx) }) {
                                    Icon(Icons.Rounded.Close, null, tint = tk.subtle, modifier = Modifier.size(18.dp))
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun PlayerArtworkStage(
    trackId: String,
    model: Any?,
    prevModel: Any?,
    nextModel: Any?,
    coverShape: CoverShape,
    isPlaying: Boolean,
    reduceAnimations: Boolean,
    onSwipeNext: () -> Unit,
    onSwipePrevious: () -> Unit,
    onThresholdHaptic: () -> Unit,
) {
    val shape = when (coverShape) {
        CoverShape.ROUNDED -> RoundedCornerShape(24.dp)
        CoverShape.SQUARE -> RoundedCornerShape(6.dp)
        CoverShape.CIRCLE, CoverShape.VINYL -> CircleShape
    }
    val rot = if (coverShape == CoverShape.VINYL && isPlaying && !reduceAnimations) {
        val infinite = rememberInfiniteTransition(label = "vinyl_spin")
        val spin by infinite.animateFloat(
            initialValue = 0f,
            targetValue = 360f,
            animationSpec = infiniteRepeatable(tween(14000, easing = LinearEasing), RepeatMode.Restart),
            label = "vinyl_deg",
        )
        spin
    } else {
        0f
    }

    val scope = rememberCoroutineScope()
    val dragOffset = remember { Animatable(0f) }
    val latestOnNext by rememberUpdatedState(onSwipeNext)
    val latestOnPrev by rememberUpdatedState(onSwipePrevious)
    val latestThresholdHaptic by rememberUpdatedState(onThresholdHaptic)
    val latestPrevModel by rememberUpdatedState(prevModel)
    val latestNextModel by rememberUpdatedState(nextModel)

    // Seamlessly snap back to center whenever the active track actually changes
    LaunchedEffect(trackId) {
        dragOffset.snapTo(0f)
    }

    BoxWithConstraints(
        modifier = Modifier.fillMaxWidth(),
        contentAlignment = Alignment.Center,
    ) {
        val density = LocalDensity.current
        val stageWidthPx = with(density) { maxWidth.toPx() }.coerceAtLeast(1f)
        val travelPx = stageWidthPx * 1.05f
        val thresholdPx = stageWidthPx * 0.23f

        val offset = dragOffset.value
        val progress = (abs(offset) / stageWidthPx).coerceIn(0f, 1f)
        val currentScale = if (reduceAnimations) 1f else (1f - 0.06f * progress)
        val currentTilt = if (reduceAnimations || coverShape == CoverShape.VINYL) {
            0f
        } else {
            (offset / stageWidthPx).coerceIn(-1f, 1f) * 5.5f
        }
        val currentAlpha = (1f - 0.35f * progress).coerceIn(0.45f, 1f)

        Box(
            modifier = Modifier
                .fillMaxWidth()
                .pointerInput(trackId, stageWidthPx) {
                    val velocityTracker = VelocityTracker()
                    var crossedThreshold = false
                    detectHorizontalDragGestures(
                        onDragStart = {
                            velocityTracker.resetTracking()
                            crossedThreshold = false
                            scope.launch { dragOffset.stop() }
                        },
                        onHorizontalDrag = { change, dragAmount ->
                            change.consume()
                            velocityTracker.addPosition(change.uptimeMillis, change.position)
                            val pullingIntoEmpty = (dragOffset.value + dragAmount < 0f && latestNextModel == null) ||
                                (dragOffset.value + dragAmount > 0f && latestPrevModel == null)
                            val resistance = if (pullingIntoEmpty) 0.55f else 1f
                            val nextVal = (dragOffset.value + dragAmount * resistance)
                                .coerceIn(-travelPx, travelPx)
                            if (!crossedThreshold && abs(nextVal) >= thresholdPx) {
                                crossedThreshold = true
                                latestThresholdHaptic()
                            } else if (crossedThreshold && abs(nextVal) < thresholdPx * 0.8f) {
                                crossedThreshold = false
                            }
                            scope.launch { dragOffset.snapTo(nextVal) }
                        },
                        onDragCancel = {
                            scope.launch {
                                dragOffset.animateTo(
                                    0f,
                                    spring(dampingRatio = 0.74f, stiffness = Spring.StiffnessMedium),
                                )
                            }
                        },
                        onDragEnd = {
                            val vx = runCatching { velocityTracker.calculateVelocity().x }.getOrDefault(0f)
                            val cur = dragOffset.value
                            val goNext = cur <= -thresholdPx || (vx <= -700f && cur < -24f)
                            val goPrev = cur >= thresholdPx || (vx >= 700f && cur > 24f)
                            scope.launch {
                                when {
                                    goNext -> {
                                        if (latestNextModel != null && !reduceAnimations) {
                                            dragOffset.animateTo(
                                                -travelPx,
                                                tween(durationMillis = 155, easing = FastOutSlowInEasing),
                                            )
                                        }
                                        latestOnNext()
                                        // Fallback snap-back if track ID doesn't change (e.g. end of queue or slow Connect ACK)
                                        delay(320)
                                        if (abs(dragOffset.value) > 1f) {
                                            dragOffset.animateTo(
                                                0f,
                                                spring(dampingRatio = 0.76f, stiffness = Spring.StiffnessMedium),
                                            )
                                        }
                                    }
                                    goPrev -> {
                                        if (latestPrevModel != null && !reduceAnimations) {
                                            dragOffset.animateTo(
                                                travelPx,
                                                tween(durationMillis = 155, easing = FastOutSlowInEasing),
                                            )
                                        }
                                        latestOnPrev()
                                        // Always gently return if Previous merely restarted the current song from 0:00
                                        delay(260)
                                        if (abs(dragOffset.value) > 1f) {
                                            dragOffset.animateTo(
                                                0f,
                                                spring(dampingRatio = 0.76f, stiffness = Spring.StiffnessMedium),
                                            )
                                        }
                                    }
                                    else -> {
                                        dragOffset.animateTo(
                                            0f,
                                            spring(dampingRatio = 0.74f, stiffness = Spring.StiffnessMedium),
                                        )
                                    }
                                }
                            }
                        },
                    )
                },
            contentAlignment = Alignment.Center,
        ) {
            // Incoming NEXT artwork peeking from the right during left swipe
            if (offset < -4f && nextModel != null) {
                val peekScale = (0.86f + 0.14f * progress).coerceIn(0.86f, 1f)
                val peekAlpha = (0.35f + 0.65f * progress).coerceIn(0f, 1f)
                ArtworkCard(
                    model = nextModel,
                    shape = shape,
                    isVinyl = coverShape == CoverShape.VINYL,
                    vinylRot = 0f,
                    modifier = Modifier
                        .fillMaxWidth(0.84f)
                        .aspectRatio(1f)
                        .graphicsLayer {
                            translationX = travelPx + offset
                            scaleX = peekScale
                            scaleY = peekScale
                            alpha = peekAlpha
                        },
                )
            }

            // Incoming PREVIOUS artwork peeking from the left during right swipe
            if (offset > 4f && prevModel != null) {
                val peekScale = (0.86f + 0.14f * progress).coerceIn(0.86f, 1f)
                val peekAlpha = (0.35f + 0.65f * progress).coerceIn(0f, 1f)
                ArtworkCard(
                    model = prevModel,
                    shape = shape,
                    isVinyl = coverShape == CoverShape.VINYL,
                    vinylRot = 0f,
                    modifier = Modifier
                        .fillMaxWidth(0.84f)
                        .aspectRatio(1f)
                        .graphicsLayer {
                            translationX = -travelPx + offset
                            scaleX = peekScale
                            scaleY = peekScale
                            alpha = peekAlpha
                        },
                )
            }

            // Active current track artwork following the user's finger 1:1
            ArtworkCard(
                model = model,
                shape = shape,
                isVinyl = coverShape == CoverShape.VINYL,
                vinylRot = rot,
                modifier = Modifier
                    .fillMaxWidth(0.84f)
                    .aspectRatio(1f)
                    .graphicsLayer {
                        translationX = offset
                        scaleX = currentScale
                        scaleY = currentScale
                        rotationZ = currentTilt
                        alpha = currentAlpha
                    },
            )
        }
    }
}

@Composable
private fun ArtworkCard(
    model: Any?,
    shape: androidx.compose.ui.graphics.Shape,
    isVinyl: Boolean,
    vinylRot: Float,
    modifier: Modifier = Modifier,
) {
    Box(
        modifier = modifier
            .rotate(vinylRot)
            .clip(shape)
            .background(Color(0xFF1A1A20))
            .border(1.dp, Color.White.copy(alpha = 0.14f), shape),
        contentAlignment = Alignment.Center,
    ) {
        AsyncImage(
            model = model,
            contentDescription = null,
            contentScale = ContentScale.Crop,
            modifier = Modifier.fillMaxSize(),
        )
        if (isVinyl) {
            Box(
                modifier = Modifier
                    .size(44.dp)
                    .clip(CircleShape)
                    .background(Color(0xFF0B0B0C))
                    .border(2.dp, Color.White.copy(alpha = 0.25f), CircleShape),
            )
        }
    }
}

private const val INTRO_INTERLUDE_THRESHOLD_MS = 3_500L
private const val BREAK_INTERLUDE_THRESHOLD_MS = 2_500L
private const val MAX_BRIDGED_WORD_GAP_MS = 400L
// Calibrated Android AudioFlinger + visual scroll lead so lyrics switch right on the beat (matching Windows PC!)
private const val ANDROID_LYRICS_SYNC_LEAD_MS = 240L

@Composable
private fun SyncedLyricsPane(
    trackId: String,
    isPlaying: Boolean,
    playbackSpeed: Float,
    positionProvider: () -> Long,
    updatedElapsedProvider: () -> Long,
    lyrics: LyricsDocument?,
    loading: Boolean,
    settings: AppSettings,
    accent: Color,
    onSeek: (Long) -> Unit,
    onUpdateSettings: ((AppSettings) -> AppSettings) -> Unit,
) {
    val lang = settings.language

    // Isolated 120 Hz monotonic frame clock: NEVER read `.longValue` directly in SyncedLyricsPane's
    // body! Only `derivedStateOf` (re-emitting solely on line changes) and the single active
    // `KaraokeActiveLineText` read it, eliminating 120 Hz LazyColumn + blur recomposition jank.
    val smoothPosState = remember(trackId) { mutableLongStateOf(positionProvider()) }
    val latestPosProvider by rememberUpdatedState(positionProvider)
    val latestElapsedProvider by rememberUpdatedState(updatedElapsedProvider)
    val latestSpeed by rememberUpdatedState(playbackSpeed)

    LaunchedEffect(trackId, isPlaying) {
        smoothPosState.longValue = latestPosProvider()
        if (!isPlaying) return@LaunchedEffect
        while (true) {
            withFrameNanos {
                val basePos = latestPosProvider()
                val baseElapsed = latestElapsedProvider()
                val speed = latestSpeed.coerceIn(0.5f, 2.0f)
                // Allow up to 10s of continuous interpolation so 3s Sona Connect ticks never stall!
                val dtMs = if (baseElapsed > 0L) {
                    (SystemClock.elapsedRealtime() - baseElapsed).coerceIn(0L, 10_000L)
                } else {
                    0L
                }
                val targetMs = basePos + (dtMs * speed).toLong()
                val curMs = smoothPosState.longValue
                val diff = targetMs - curMs
                // Monotonic jitter-free clock: snap on real seeks (>400ms), smoothly advance forward,
                // and ignore tiny negative polling jitter (<180ms) so lines never stutter or double-fire.
                smoothPosState.longValue = when {
                    abs(diff) > 400L -> targetMs
                    diff >= 0L -> targetMs
                    diff < -180L -> targetMs
                    else -> curMs
                }
            }
        }
    }

    // Keep paused position fresh when user seeks while paused (without 20 Hz churn during playback)
    if (!isPlaying) {
        val pausedPos = positionProvider()
        LaunchedEffect(trackId, pausedPos) {
            smoothPosState.longValue = pausedPos
        }
    }

    if (loading) {
        Box(modifier = Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
            CircularProgressIndicator(color = accent, strokeWidth = 2.5.dp)
        }
        return
    }
    if (lyrics == null || lyrics.lines.isEmpty()) {
        Box(modifier = Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
            Text(
                text = lang.t("Текст песни не найден", "Lyrics unavailable for this track"),
                fontSize = 15.sp,
                color = Color.White.copy(alpha = 0.5f),
            )
        }
        return
    }

    val lines = lyrics.lines
    val totalOffsetMs = ANDROID_LYRICS_SYNC_LEAD_MS + lyrics.lrcOffsetMs + settings.lyricsUserOffsetMs
    val hasIntro = lyrics.synced && lines.first().startMs >= INTRO_INTERLUDE_THRESHOLD_MS

    // `derivedStateOf` only triggers recomposition when the active line actually changes (~every 2-4s),
    // instead of 120 times per second!
    val syncSnap by remember(lines, lyrics.synced, totalOffsetMs) {
        derivedStateOf {
            evaluateSyncSnapshot(lines, lyrics.synced, smoothPosState.longValue + totalOffsetMs)
        }
    }
    val scrollIdx by remember(lines, lyrics.synced, totalOffsetMs) {
        derivedStateOf {
            evaluateSyncSnapshot(lines, lyrics.synced, smoothPosState.longValue + totalOffsetMs + 120L).activeIdx
        }
    }

    val activeIdx = syncSnap.activeIdx
    val nextIdx = syncSnap.nextIdx
    val inInterlude = syncSnap.inInterlude
    val anchorIdx = if (activeIdx >= 0) activeIdx else nextIdx.coerceAtLeast(0)
    val listState = rememberLazyListState()

    // Smoothly center the active line right inside the viewport without main-thread contention
    LaunchedEffect(scrollIdx, lyrics.trackId) {
        if (scrollIdx >= 0 && lyrics.synced) {
            val itemIdx = if (hasIntro) scrollIdx + 1 else scrollIdx
            val vpHeight = listState.layoutInfo.viewportSize.height
            val centerOffset = if (vpHeight > 0) -(vpHeight / 3) else -180
            listState.animateScrollToItem(itemIdx, scrollOffset = centerOffset)
        }
    }

    val centered = settings.lyricsCentered
    val wordKaraokeOn = settings.lyricsWordHighlight && lyrics.hasWordSync
    val fontScale = settings.lyricsFontScale.coerceIn(0.8f, 1.4f)
    val textAlign = if (centered) TextAlign.Center else TextAlign.Start
    val horizontalAlign = if (centered) Alignment.CenterHorizontally else Alignment.Start
    val scaleOrigin = remember(centered) { TransformOrigin(if (centered) 0.5f else 0f, 0.5f) }
    val effectiveClockProvider = remember(totalOffsetMs) { { smoothPosState.longValue + totalOffsetMs } }

    Column(modifier = Modifier.fillMaxSize()) {
        // Desktop-style Lyrics Toolbar: Source/Mode badge, Word Karaoke toggle, Alignment, ±100ms Offset
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .horizontalScroll(rememberScrollState())
                .padding(bottom = 8.dp),
            horizontalArrangement = Arrangement.spacedBy(6.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            val modeLabel = when {
                lyrics.hasWordSync -> lang.t("Караоке · ${lyrics.source}", "Karaoke · ${lyrics.source}")
                lyrics.synced -> lang.t("Синхро · ${lyrics.source}", "Synced · ${lyrics.source}")
                else -> lang.t("Обычный · ${lyrics.source}", "Plain · ${lyrics.source}")
            }
            LyricsToolbarChip(
                text = modeLabel,
                active = lyrics.hasWordSync,
                accent = accent,
                onClick = {},
            )

            if (lyrics.hasWordSync) {
                LyricsToolbarChip(
                    text = if (settings.lyricsWordHighlight) {
                        lang.t("Слова: вкл", "Words: on")
                    } else {
                        lang.t("Слова: выкл", "Words: off")
                    },
                    active = settings.lyricsWordHighlight,
                    accent = accent,
                    onClick = { onUpdateSettings { it.copy(lyricsWordHighlight = !it.lyricsWordHighlight) } },
                )
            }

            LyricsToolbarChip(
                text = if (centered) lang.t("По центру", "Center") else lang.t("По левому", "Left"),
                active = centered,
                accent = accent,
                onClick = { onUpdateSettings { it.copy(lyricsCentered = !it.lyricsCentered) } },
            )

            if (lyrics.synced) {
                val off = settings.lyricsUserOffsetMs
                val offText = if (off > 0) "+${off}мс" else "${off}мс"
                Surface(
                    shape = CircleShape,
                    color = Color.White.copy(alpha = 0.08f),
                    border = BorderStroke(0.75.dp, Color.White.copy(alpha = 0.14f)),
                ) {
                    Row(
                        verticalAlignment = Alignment.CenterVertically,
                        modifier = Modifier.padding(horizontal = 4.dp, vertical = 2.dp),
                    ) {
                        Text(
                            text = "−",
                            fontSize = 13.sp,
                            fontWeight = FontWeight.Bold,
                            color = Color.White,
                            modifier = Modifier
                                .clip(CircleShape)
                                .clickable {
                                    onUpdateSettings {
                                        it.copy(lyricsUserOffsetMs = (it.lyricsUserOffsetMs - 100L).coerceIn(-5000L, 5000L))
                                    }
                                }
                                .padding(horizontal = 7.dp, vertical = 2.dp),
                        )
                        Text(
                            text = offText,
                            fontSize = 10.sp,
                            fontWeight = FontWeight.Medium,
                            color = if (off != 0L) accent else Color.White.copy(alpha = 0.72f),
                            modifier = Modifier
                                .clip(CircleShape)
                                .clickable { onUpdateSettings { it.copy(lyricsUserOffsetMs = 0L) } }
                                .padding(horizontal = 4.dp, vertical = 2.dp),
                        )
                        Text(
                            text = "+",
                            fontSize = 13.sp,
                            fontWeight = FontWeight.Bold,
                            color = Color.White,
                            modifier = Modifier
                                .clip(CircleShape)
                                .clickable {
                                    onUpdateSettings {
                                        it.copy(lyricsUserOffsetMs = (it.lyricsUserOffsetMs + 100L).coerceIn(-5000L, 5000L))
                                    }
                                }
                                .padding(horizontal = 7.dp, vertical = 2.dp),
                        )
                    }
                }
            }
        }

        LazyColumn(
            state = listState,
            modifier = Modifier.weight(1f).fillMaxWidth(),
            contentPadding = PaddingValues(top = 28.dp, bottom = 140.dp),
            verticalArrangement = Arrangement.spacedBy(16.dp),
            horizontalAlignment = horizontalAlign,
        ) {
            if (hasIntro) {
                item(key = "intro_interlude") {
                    val introActive = inInterlude && nextIdx == 0
                    val introSpan = lines.first().startMs.coerceAtLeast(1L).toFloat()
                    InterludeDotsRow(
                        centered = centered,
                        visible = introActive,
                        progressProvider = if (introActive) {
                            { (effectiveClockProvider().coerceAtLeast(0L).toFloat() / introSpan).coerceIn(0f, 1f) }
                        } else {
                            null
                        },
                        active = isPlaying && !settings.reduceAnimations,
                    )
                }
            }

            itemsIndexed(lines, key = { idx, line -> "${idx}_${line.startMs}" }) { idx, line ->
                val isActive = idx == activeIdx
                val dist = abs(idx - anchorIdx)
                val targetAlpha = when {
                    !lyrics.synced -> 0.88f
                    isActive -> 1.0f
                    dist <= 1 -> 0.54f
                    dist == 2 -> 0.30f
                    dist == 3 -> 0.17f
                    else -> 0.09f
                }
                val animAlpha by animateFloatAsState(
                    targetValue = targetAlpha,
                    animationSpec = tween(durationMillis = if (settings.reduceAnimations) 30 else 120),
                    label = "lyric_alpha_$idx",
                )
                val targetScale = if (!lyrics.synced || settings.reduceAnimations) {
                    1f
                } else if (isActive) {
                    1.05f
                } else {
                    0.96f
                }
                val animScale by animateFloatAsState(
                    targetValue = targetScale,
                    animationSpec = tween(durationMillis = if (settings.reduceAnimations) 30 else 160),
                    label = "lyric_scale_$idx",
                )

                val blurMod = if (settings.lyricsBlurInactive && lyrics.synced && !isActive && !settings.reduceAnimations) {
                    val d = dist.coerceAtMost(3)
                    Modifier.blur((d * 1.1f).dp)
                } else {
                    Modifier
                }
                val pillMod = if (isActive && settings.lyricsActivePill) {
                    Modifier
                        .clip(RoundedCornerShape(16.dp))
                        .background(Color.White.copy(alpha = 0.10f))
                        .border(0.75.dp, Color.White.copy(alpha = 0.16f), RoundedCornerShape(16.dp))
                } else {
                    Modifier.clip(RoundedCornerShape(12.dp))
                }

                val nextLineStart = lines.getOrNull(idx + 1)?.startMs
                val lineEndMs = if (line.hasExplicitEnd) line.endMs else (nextLineStart ?: line.endMs)
                val seekTargetMs = (line.startMs - lyrics.lrcOffsetMs - settings.lyricsUserOffsetMs).coerceAtLeast(0L)

                Column(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalAlignment = horizontalAlign,
                ) {
                    Row(
                        modifier = Modifier
                            .fillMaxWidth()
                            .then(pillMod)
                            .clickable(enabled = lyrics.synced) { onSeek(seekTargetMs) }
                            .padding(horizontal = 12.dp, vertical = 6.dp),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        if (settings.lyricsActivePill && isActive) {
                            Box(
                                modifier = Modifier
                                    .width(3.dp)
                                    .height(26.dp)
                                    .clip(RoundedCornerShape(2.dp))
                                    .background(accent),
                            )
                            Spacer(Modifier.width(10.dp))
                        }

                        if (isActive && wordKaraokeOn && line.words.isNotEmpty()) {
                            // Isolated composable: ONLY this single active line reads the 120 Hz clock!
                            KaraokeActiveLineText(
                                words = line.words,
                                lineEndMs = lineEndMs,
                                effectiveClockProvider = effectiveClockProvider,
                                fontSizeSp = 22f * fontScale,
                                lineHeightSp = 30f * fontScale,
                                textAlign = textAlign,
                                modifier = Modifier
                                    .fillMaxWidth()
                                    .graphicsLayer {
                                        scaleX = animScale
                                        scaleY = animScale
                                        transformOrigin = scaleOrigin
                                    },
                            )
                        } else {
                            // Stable fontSize + GPU scale/alpha -> zero line-wrap layout reflow during scroll!
                            Text(
                                text = line.text,
                                fontSize = (22f * fontScale).sp,
                                fontWeight = if (isActive) FontWeight.Bold else FontWeight.SemiBold,
                                lineHeight = (30f * fontScale).sp,
                                color = Color.White,
                                textAlign = textAlign,
                                modifier = Modifier
                                    .fillMaxWidth()
                                    .then(blurMod)
                                    .graphicsLayer {
                                        alpha = animAlpha
                                        scaleX = animScale
                                        scaleY = animScale
                                        transformOrigin = scaleOrigin
                                    },
                            )
                        }
                    }

                    // Fixed-height instrumental break slot whenever there's an explicit >= 2.5s break
                    val hasBreak = line.hasExplicitEnd &&
                        nextLineStart != null &&
                        (nextLineStart - line.endMs) >= BREAK_INTERLUDE_THRESHOLD_MS
                    if (hasBreak) {
                        val breakActive = inInterlude && nextIdx == idx + 1
                        val span = (nextLineStart - line.endMs).coerceAtLeast(1L).toFloat()
                        InterludeDotsRow(
                            centered = centered,
                            visible = breakActive,
                            progressProvider = if (breakActive) {
                                { ((effectiveClockProvider() - line.endMs).coerceAtLeast(0L).toFloat() / span).coerceIn(0f, 1f) }
                            } else {
                                null
                            },
                            active = isPlaying && !settings.reduceAnimations,
                        )
                    }
                }
            }
        }
    }
}

@Composable
private fun KaraokeActiveLineText(
    words: List<LyricWord>,
    lineEndMs: Long,
    effectiveClockProvider: () -> Long,
    fontSizeSp: Float,
    lineHeightSp: Float,
    textAlign: TextAlign,
    modifier: Modifier = Modifier,
) {
    val effectiveMs = effectiveClockProvider()
    val annotated = buildKaraokeAnnotatedString(
        words = words,
        lineEndMs = lineEndMs,
        effectiveMs = effectiveMs,
    )
    Text(
        text = annotated,
        fontSize = fontSizeSp.sp,
        lineHeight = lineHeightSp.sp,
        textAlign = textAlign,
        modifier = modifier,
    )
}

private data class SyncSnap(val activeIdx: Int, val nextIdx: Int, val inInterlude: Boolean)

private fun evaluateSyncSnapshot(lines: List<LyricLine>, synced: Boolean, effectiveMs: Long): SyncSnap {
    if (!synced || lines.isEmpty()) return SyncSnap(-1, -1, false)
    if (effectiveMs < lines[0].startMs) {
        return SyncSnap(activeIdx = -1, nextIdx = 0, inInterlude = true)
    }

    // Binary search for last line with startMs <= effectiveMs
    var lo = 0
    var hi = lines.size
    while (lo < hi) {
        val mid = (lo + hi) ushr 1
        if (lines[mid].startMs <= effectiveMs) lo = mid + 1 else hi = mid
    }
    val candIdx = lo - 1
    if (candIdx < 0) return SyncSnap(-1, 0, true)

    val line = lines[candIdx]
    val nextIdx = if (candIdx + 1 < lines.size) candIdx + 1 else -1

    if (line.hasExplicitEnd && effectiveMs >= line.endMs) {
        val gap = if (nextIdx >= 0) lines[nextIdx].startMs - line.endMs else effectiveMs - line.endMs
        if (gap >= BREAK_INTERLUDE_THRESHOLD_MS) {
            return SyncSnap(activeIdx = -1, nextIdx = nextIdx, inInterlude = true)
        }
    }
    return SyncSnap(activeIdx = candIdx, nextIdx = nextIdx, inInterlude = false)
}

/**
 * Exact Kotlin port of Desktop Sona's `emit_active_word_spans`:
 * - Sung words stay bright 100% white (`#FFFFFF`)
 * - Active word smoothly wipes letter-by-letter with a soft 2-character cubic-eased feather
 * - Unsung words stay dimmed (`0.30`) and NEVER light up prematurely!
 */
private fun buildKaraokeAnnotatedString(
    words: List<LyricWord>,
    lineEndMs: Long,
    effectiveMs: Long,
) = buildAnnotatedString {
    val upcomingAlpha = 0.30f
    val passedColor = Color.White.copy(alpha = 0.96f)
    val upcomingColor = Color.White.copy(alpha = upcomingAlpha)

    for (i in words.indices) {
        val w = words[i]
        val nextStart = words.getOrNull(i + 1)?.startMs
        val rawEnd = if (w.endMs > w.startMs) w.endMs else (nextStart ?: lineEndMs.coerceAtLeast(w.startMs + 350L))
        val effEnd = if (nextStart != null && nextStart > rawEnd && (nextStart - rawEnd) <= MAX_BRIDGED_WORD_GAP_MS) {
            nextStart
        } else {
            rawEnd
        }

        // Preserve exact trailing spaces from Musixmatch RichSync or insert natural separator for Enhanced LRC
        val hasTrailingSpace = w.text.lastOrNull()?.isWhitespace() == true
        val core = w.text.trimEnd()
        val trailingWs = if (hasTrailingSpace) {
            w.text.substring(core.length)
        } else if (i < words.lastIndex) {
            " "
        } else {
            ""
        }

        when {
            effectiveMs < w.startMs -> {
                withStyle(SpanStyle(color = upcomingColor, fontWeight = FontWeight.Bold)) {
                    append(core)
                    append(trailingWs)
                }
            }
            effectiveMs >= effEnd -> {
                withStyle(SpanStyle(color = passedColor, fontWeight = FontWeight.Bold)) {
                    append(core)
                    append(trailingWs)
                }
            }
            else -> {
                val spanMs = (effEnd - w.startMs).coerceAtLeast(1L).toFloat()
                val p = ((effectiveMs - w.startMs).toFloat() / spanMs).coerceIn(0f, 1f)
                val n = core.length
                if (n <= 1) {
                    val eased = easeOutCubic(p)
                    val alpha = upcomingAlpha + (1f - upcomingAlpha) * eased
                    withStyle(SpanStyle(color = Color.White.copy(alpha = alpha), fontWeight = FontWeight.Bold)) {
                        append(core)
                    }
                } else {
                    val cursor = p * (n.toFloat() + 1.2f)
                    val fullIdx = (floor(cursor).toInt() - 1).coerceIn(0, n)
                    val frontierEnd = (fullIdx + 2).coerceAtMost(n)

                    if (fullIdx > 0) {
                        withStyle(SpanStyle(color = Color.White, fontWeight = FontWeight.Bold)) {
                            append(core.substring(0, fullIdx))
                        }
                    }
                    for (ci in fullIdx until frontierEnd) {
                        val localP = (cursor - ci.toFloat()).coerceIn(0f, 1f)
                        val alpha = upcomingAlpha + (1f - upcomingAlpha) * easeOutCubic(localP)
                        withStyle(SpanStyle(color = Color.White.copy(alpha = alpha), fontWeight = FontWeight.Bold)) {
                            append(core[ci])
                        }
                    }
                    if (frontierEnd < n) {
                        withStyle(SpanStyle(color = upcomingColor, fontWeight = FontWeight.Bold)) {
                            append(core.substring(frontierEnd))
                        }
                    }
                }
                if (trailingWs.isNotEmpty()) {
                    val wsAlpha = if (p > 0.88f) 0.96f else upcomingAlpha
                    withStyle(SpanStyle(color = Color.White.copy(alpha = wsAlpha), fontWeight = FontWeight.Bold)) {
                        append(trailingWs)
                    }
                }
            }
        }
    }
}

private fun easeOutCubic(x: Float): Float {
    val inv = 1f - x.coerceIn(0f, 1f)
    return 1f - inv * inv * inv
}

@Composable
private fun LyricsToolbarChip(
    text: String,
    active: Boolean,
    accent: Color,
    onClick: () -> Unit,
) {
    Surface(
        modifier = Modifier.clickable(onClick = onClick),
        shape = CircleShape,
        color = if (active) accent.copy(alpha = 0.22f) else Color.White.copy(alpha = 0.08f),
        border = BorderStroke(0.75.dp, if (active) accent.copy(alpha = 0.45f) else Color.White.copy(alpha = 0.14f)),
    ) {
        Text(
            text = text,
            fontSize = 10.sp,
            fontWeight = FontWeight.SemiBold,
            color = if (active) Color.White else Color.White.copy(alpha = 0.72f),
            modifier = Modifier.padding(horizontal = 10.dp, vertical = 4.dp),
        )
    }
}

@Composable
private fun InterludeDotsRow(
    centered: Boolean,
    visible: Boolean,
    progressProvider: (() -> Float?)?,
    active: Boolean,
) {
    val rowAlpha by animateFloatAsState(
        targetValue = if (visible) 1f else 0f,
        animationSpec = tween(220),
        label = "interlude_alpha",
    )
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .height(26.dp)
            .padding(horizontal = 12.dp),
        horizontalArrangement = if (centered) Arrangement.spacedBy(8.dp, Alignment.CenterHorizontally) else Arrangement.spacedBy(8.dp, Alignment.Start),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        if (rowAlpha > 0.02f) {
            val progress = progressProvider?.invoke()
            val fallbackPhase = if (progress == null && active) {
                val infinite = rememberInfiniteTransition(label = "interlude_dots")
                infinite.animateFloat(
                    initialValue = 0f,
                    targetValue = 3f,
                    animationSpec = infiniteRepeatable(tween(1400, easing = LinearEasing), RepeatMode.Restart),
                    label = "dots_phase",
                ).value
            } else {
                0f
            }
            for (i in 0 until 3) {
                val dotAlpha = if (progress != null) {
                    val threshold = (i + 1) / 3f
                    val fill = ((progress - i / 3f) * 3f).coerceIn(0f, 1f)
                    val base = if (progress >= threshold) 0.95f else (0.28f + 0.67f * fill)
                    base * rowAlpha
                } else {
                    val dist = abs(fallbackPhase - i)
                    (if (active) (1f - (dist * 0.5f).coerceIn(0f, 0.7f)) else 0.55f) * rowAlpha
                }
                Box(
                    modifier = Modifier
                        .size(9.dp)
                        .clip(CircleShape)
                        .background(Color.White.copy(alpha = dotAlpha.coerceIn(0f, 1f))),
                )
            }
        }
    }
}

@Composable
private fun PlayerFooterPill(
    icon: androidx.compose.ui.graphics.vector.ImageVector,
    label: String,
    active: Boolean,
    accentTint: Color?,
    onClick: () -> Unit,
) {
    val fg = accentTint ?: Color.White
    Surface(
        modifier = Modifier.clickable(onClick = onClick),
        shape = CircleShape,
        color = if (active) (accentTint ?: Color.White).copy(alpha = 0.22f) else Color.White.copy(alpha = 0.08f),
        border = BorderStroke(0.75.dp, (accentTint ?: Color.White).copy(alpha = if (active) 0.36f else 0.12f)),
    ) {
        Row(
            modifier = Modifier.padding(horizontal = 12.dp, vertical = 7.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(5.dp),
        ) {
            Icon(icon, contentDescription = null, tint = fg, modifier = Modifier.size(15.dp))
            Text(label, fontSize = 11.sp, fontWeight = FontWeight.Medium, color = fg, maxLines = 1)
        }
    }
}

private fun formatMs(ms: Long): String {
    val totalSec = (ms / 1000L).coerceAtLeast(0L)
    val m = totalSec / 60L
    val s = totalSec % 60L
    return "%d:%02d".format(m, s)
}
