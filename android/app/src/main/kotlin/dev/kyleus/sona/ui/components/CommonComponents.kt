package dev.kyleus.sona.ui.components

import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.RepeatMode
import androidx.compose.animation.core.Spring
import androidx.compose.animation.core.animateDpAsState
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.PlaylistAdd
import androidx.compose.material.icons.rounded.Close
import androidx.compose.material.icons.rounded.DeleteOutline
import androidx.compose.material.icons.rounded.Download
import androidx.compose.material.icons.rounded.DownloadDone
import androidx.compose.material.icons.rounded.Favorite
import androidx.compose.material.icons.rounded.FavoriteBorder
import androidx.compose.material.icons.rounded.MoreVert
import androidx.compose.material.icons.rounded.MusicNote
import androidx.compose.material.icons.rounded.QueuePlayNext
import androidx.compose.material.icons.rounded.Schedule
import androidx.compose.material.icons.rounded.ThumbDownOffAlt
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ColorFilter
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import coil.compose.SubcomposeAsyncImage
import dev.kyleus.sona.R
import dev.kyleus.sona.model.AppLanguage
import dev.kyleus.sona.model.DownloadStatus
import dev.kyleus.sona.model.DownloadTaskState
import dev.kyleus.sona.model.Track
import dev.kyleus.sona.model.TrackSourceType
import dev.kyleus.sona.ui.theme.LocalSonaTokens
import java.io.File
import kotlin.math.PI
import kotlin.math.cos
import kotlin.math.hypot
import kotlin.math.sin

@Composable
fun SonaLogoMark(
    size: Dp = 24.dp,
    tint: Color = LocalSonaTokens.current.text,
    modifier: Modifier = Modifier,
) {
    Icon(
        painter = painterResource(R.drawable.ic_sona_logo),
        contentDescription = "Sona",
        tint = tint,
        modifier = modifier.size(size),
    )
}

@Composable
fun TrackArtwork(
    url: String?,
    size: Dp,
    cornerRadius: Dp = 10.dp,
    localCoverPath: String? = null,
    modifier: Modifier = Modifier,
) {
    val tk = LocalSonaTokens.current
    val shape = RoundedCornerShape(cornerRadius)
    val imageModel: Any? = localCoverPath?.let(::File)?.takeIf { it.isFile } ?: url
    Box(
        modifier = modifier
            .size(size)
            .clip(shape)
            .background(tk.raised)
            .border(0.75.dp, tk.border, shape),
        contentAlignment = Alignment.Center,
    ) {
        if (imageModel != null && (imageModel !is String || imageModel.isNotBlank())) {
            SubcomposeAsyncImage(
                model = imageModel,
                contentDescription = null,
                contentScale = ContentScale.Crop,
                modifier = Modifier.fillMaxSize(),
                error = {
                    Icon(
                        imageVector = Icons.Rounded.MusicNote,
                        contentDescription = null,
                        tint = tk.subtle,
                        modifier = Modifier.size(size * 0.44f),
                    )
                },
            )
        } else {
            Icon(
                imageVector = Icons.Rounded.MusicNote,
                contentDescription = null,
                tint = tk.subtle,
                modifier = Modifier.size(size * 0.44f),
            )
        }
    }
}

@Composable
fun AnimatedMiniEqualizer(
    playing: Boolean,
    tint: Color = LocalSonaTokens.current.accent,
    modifier: Modifier = Modifier,
) {
    val infinite = rememberInfiniteTransition(label = "mini_eq")
    val p1 by infinite.animateFloat(
        initialValue = 0.25f,
        targetValue = 1.0f,
        animationSpec = infiniteRepeatable(tween(420, easing = LinearEasing), RepeatMode.Reverse),
        label = "eq1",
    )
    val p2 by infinite.animateFloat(
        initialValue = 0.95f,
        targetValue = 0.30f,
        animationSpec = infiniteRepeatable(tween(340, easing = LinearEasing), RepeatMode.Reverse),
        label = "eq2",
    )
    val p3 by infinite.animateFloat(
        initialValue = 0.40f,
        targetValue = 0.90f,
        animationSpec = infiniteRepeatable(tween(510, easing = LinearEasing), RepeatMode.Reverse),
        label = "eq3",
    )
    Row(
        modifier = modifier.height(14.dp),
        horizontalArrangement = Arrangement.spacedBy(2.dp),
        verticalAlignment = Alignment.Bottom,
    ) {
        val bars = if (playing) listOf(p1, p2, p3) else listOf(0.35f, 0.55f, 0.30f)
        for (h in bars) {
            Box(
                modifier = Modifier
                    .width(2.5.dp)
                    .fillMaxHeight(h)
                    .clip(CircleShape)
                    .background(tint),
            )
        }
    }
}

/**
 * Animated halftone DotBlob hero background matching Sona Desktop's signature "Моя волна" shader.
 */
@Composable
fun WaveDotBlobCanvas(
    accent: Color,
    playing: Boolean,
    reduceAnimations: Boolean,
    modifier: Modifier = Modifier,
) {
    val infinite = rememberInfiniteTransition(label = "wave_blob")
    val phase by infinite.animateFloat(
        initialValue = 0f,
        targetValue = (2.0 * PI).toFloat(),
        animationSpec = infiniteRepeatable(
            animation = tween(durationMillis = if (playing) 7000 else 14000, easing = LinearEasing),
            repeatMode = RepeatMode.Restart,
        ),
        label = "wave_phase",
    )
    val t = if (reduceAnimations) 0.8f else phase

    Canvas(modifier = modifier) {
        val step = 11.dp.toPx()
        val cols = (size.width / step).toInt()
        val rows = (size.height / step).toInt()
        val cx = size.width * 0.72f
        val cy = size.height * 0.52f
        val baseRadius = size.minDimension * 0.56f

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
                val norm = dist / (baseRadius * wobble)
                if (norm < 1.15f) {
                    val intensity = ((1.15f - norm) / 1.15f).coerceIn(0f, 1f)
                    val dotR = (step * 0.14f) + (step * 0.24f) * intensity * intensity
                    val alpha = (0.06f + 0.42f * intensity * intensity).coerceIn(0f, 0.52f)
                    drawCircle(
                        color = accent.copy(alpha = alpha),
                        radius = dotR,
                        center = Offset(x, y),
                    )
                }
            }
        }
    }
}

/**
 * Silky spring-gliding segmented pill selector ("перекатка") shared across Search, Sound Panel, and Settings.
 */
@Composable
fun RollingPillSelector(
    labels: List<String>,
    selectedIndex: Int,
    onSelect: (Int) -> Unit,
    modifier: Modifier = Modifier,
) {
    val tk = LocalSonaTokens.current
    val safeIdx = selectedIndex.coerceIn(0, (labels.size - 1).coerceAtLeast(0))

    Surface(
        modifier = modifier.height(40.dp),
        shape = RoundedCornerShape(14.dp),
        color = tk.surface,
        border = BorderStroke(1.dp, tk.border),
    ) {
        BoxWithConstraints(
            modifier = Modifier
                .fillMaxSize()
                .padding(3.dp),
        ) {
            val slotWidth = maxWidth / labels.size.coerceAtLeast(1)
            val pillOffset by animateDpAsState(
                targetValue = slotWidth * safeIdx,
                animationSpec = spring(
                    dampingRatio = 0.84f,
                    stiffness = Spring.StiffnessMedium,
                ),
                label = "rolling_pill_x",
            )

            Box(
                modifier = Modifier
                    .offset(x = pillOffset)
                    .width(slotWidth)
                    .fillMaxHeight()
                    .clip(RoundedCornerShape(11.dp))
                    .background(tk.fillActive)
                    .border(0.75.dp, tk.borderHover, RoundedCornerShape(11.dp)),
            )

            Row(modifier = Modifier.fillMaxSize()) {
                labels.forEachIndexed { idx, label ->
                    val active = idx == safeIdx
                    Box(
                        modifier = Modifier
                            .weight(1f)
                            .fillMaxHeight()
                            .clip(RoundedCornerShape(11.dp))
                            .clickable { onSelect(idx) },
                        contentAlignment = Alignment.Center,
                    ) {
                        Text(
                            text = label,
                            fontSize = 12.sp,
                            fontWeight = if (active) FontWeight.SemiBold else FontWeight.Medium,
                            color = if (active) tk.text else tk.muted,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                    }
                }
            }
        }
    }
}

@Composable
fun TrackRowItem(
    track: Track,
    isCurrent: Boolean,
    isPlaying: Boolean,
    isLiked: Boolean,
    lang: AppLanguage,
    onClick: () -> Unit,
    onToggleLike: () -> Unit,
    onPlayNext: () -> Unit,
    onAddToPlaylist: () -> Unit,
    onDislike: (() -> Unit)? = null,
    isDownloaded: Boolean = false,
    downloadTask: DownloadTaskState? = null,
    localCoverPath: String? = null,
    onToggleDownload: (() -> Unit)? = null,
    modifier: Modifier = Modifier,
) {
    val tk = LocalSonaTokens.current
    var menuOpen by remember { mutableStateOf(false) }

    Row(
        modifier = modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(14.dp))
            .background(if (isCurrent) tk.fillSubtle else Color.Transparent)
            .clickable(onClick = onClick)
            .padding(horizontal = 12.dp, vertical = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Box(contentAlignment = Alignment.Center) {
            TrackArtwork(
                url = track.thumbnailUrl,
                size = 48.dp,
                cornerRadius = 11.dp,
                localCoverPath = localCoverPath,
            )
            if (isCurrent) {
                Box(
                    modifier = Modifier
                        .size(48.dp)
                        .clip(RoundedCornerShape(11.dp))
                        .background(Color.Black.copy(alpha = 0.52f)),
                    contentAlignment = Alignment.Center,
                ) {
                    AnimatedMiniEqualizer(playing = isPlaying, tint = tk.accent)
                }
            }
        }

        Spacer(Modifier.width(12.dp))

        Column(modifier = Modifier.weight(1f)) {
            Text(
                text = track.title,
                fontSize = 14.sp,
                fontWeight = if (isCurrent) FontWeight.SemiBold else FontWeight.Medium,
                color = if (isCurrent) tk.accent else tk.text,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            Spacer(Modifier.height(2.dp))
            Row(
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(5.dp),
            ) {
                if (downloadTask != null && downloadTask.status == DownloadStatus.DOWNLOADING) {
                    CircularProgressIndicator(
                        progress = { downloadTask.progress.coerceIn(0.06f, 1f) },
                        color = tk.accent,
                        trackColor = tk.raised,
                        strokeWidth = 1.8.dp,
                        modifier = Modifier.size(12.dp),
                    )
                } else if (downloadTask != null && downloadTask.status == DownloadStatus.QUEUED) {
                    Icon(
                        imageVector = Icons.Rounded.Schedule,
                        contentDescription = null,
                        tint = tk.subtle,
                        modifier = Modifier.size(12.dp),
                    )
                } else if (isDownloaded) {
                    Icon(
                        imageVector = Icons.Rounded.DownloadDone,
                        contentDescription = null,
                        tint = tk.accent,
                        modifier = Modifier.size(13.dp),
                    )
                }
                Text(
                    text = buildString {
                        append(track.artist)
                        if (track.durationSecs != null) {
                            append(" · ")
                            append(track.formatDuration())
                        }
                    },
                    fontSize = 12.sp,
                    color = tk.muted,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
        }

        IconButton(onClick = onToggleLike, modifier = Modifier.size(36.dp)) {
            Icon(
                imageVector = if (isLiked) Icons.Rounded.Favorite else Icons.Rounded.FavoriteBorder,
                contentDescription = null,
                tint = if (isLiked) tk.accent else tk.subtle,
                modifier = Modifier.size(19.dp),
            )
        }

        Box {
            IconButton(onClick = { menuOpen = true }, modifier = Modifier.size(34.dp)) {
                Icon(
                    imageVector = Icons.Rounded.MoreVert,
                    contentDescription = null,
                    tint = tk.subtle,
                    modifier = Modifier.size(19.dp),
                )
            }
            DropdownMenu(
                expanded = menuOpen,
                onDismissRequest = { menuOpen = false },
                containerColor = tk.raised,
            ) {
                if (onToggleDownload != null && track.sourceType == TrackSourceType.YOUTUBE_MUSIC) {
                    val activeDownload = downloadTask != null && downloadTask.status != DownloadStatus.FAILED
                    DropdownMenuItem(
                        text = {
                            Text(
                                text = when {
                                    activeDownload -> lang.t("Отменить загрузку", "Cancel download")
                                    isDownloaded -> lang.t("Удалить из оффлайна", "Remove download")
                                    else -> lang.t("Скачать оффлайн", "Download offline")
                                },
                                color = if (isDownloaded) tk.danger else tk.text,
                            )
                        },
                        leadingIcon = {
                            Icon(
                                imageVector = when {
                                    activeDownload -> Icons.Rounded.Close
                                    isDownloaded -> Icons.Rounded.DeleteOutline
                                    else -> Icons.Rounded.Download
                                },
                                contentDescription = null,
                                tint = if (isDownloaded) tk.danger else tk.accent,
                            )
                        },
                        onClick = {
                            menuOpen = false
                            onToggleDownload()
                        },
                    )
                }
                DropdownMenuItem(
                    text = { Text(lang.t("Играть следующим", "Play next"), color = tk.text) },
                    leadingIcon = { Icon(Icons.Rounded.QueuePlayNext, null, tint = tk.muted) },
                    onClick = {
                        menuOpen = false
                        onPlayNext()
                    },
                )
                DropdownMenuItem(
                    text = { Text(lang.t("В плейлист", "Add to playlist"), color = tk.text) },
                    leadingIcon = { Icon(Icons.AutoMirrored.Rounded.PlaylistAdd, null, tint = tk.muted) },
                    onClick = {
                        menuOpen = false
                        onAddToPlaylist()
                    },
                )
                if (onDislike != null) {
                    DropdownMenuItem(
                        text = { Text(lang.t("Реже такое предлагать", "Less like this"), color = tk.danger) },
                        leadingIcon = { Icon(Icons.Rounded.ThumbDownOffAlt, null, tint = tk.danger) },
                        onClick = {
                            menuOpen = false
                            onDislike()
                        },
                    )
                }
            }
        }
    }
}

@Composable
fun AmbientTopWash(accent: Color, modifier: Modifier = Modifier) {
    val tk = LocalSonaTokens.current
    Box(
        modifier = modifier
            .fillMaxWidth()
            .height(280.dp)
            .background(
                Brush.verticalGradient(
                    colors = listOf(
                        accent.copy(alpha = if (tk.isLight) 0.14f else 0.16f),
                        Color.Transparent,
                    ),
                ),
            ),
    )
}
