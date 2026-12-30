package dev.kyleus.sona.ui.components

import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.core.Spring
import androidx.compose.animation.core.animateDpAsState
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.slideOutVertically
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectHorizontalDragGestures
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
import androidx.compose.material.icons.rounded.Devices
import androidx.compose.material.icons.rounded.Favorite
import androidx.compose.material.icons.rounded.FavoriteBorder
import androidx.compose.material.icons.rounded.Home
import androidx.compose.material.icons.rounded.LibraryMusic
import androidx.compose.material.icons.rounded.Pause
import androidx.compose.material.icons.rounded.PlayArrow
import androidx.compose.material.icons.rounded.Search
import androidx.compose.material.icons.rounded.Settings
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.kyleus.sona.audio.PlaybackUiState
import dev.kyleus.sona.model.AppSettings
import dev.kyleus.sona.model.PlayerDockStyle
import dev.kyleus.sona.ui.MainTab
import dev.kyleus.sona.ui.theme.LocalSonaTokens

/**
 * Apple iOS 26-style **Liquid Glass** Mini-Player hovering above the bottom dock.
 * Refracts live scrolling covers & wallpaper underneath via AGSL GPU shaders (`kyant0:backdrop`),
 * crossfades track metadata smoothly, and supports swipe left/right to skip with spring haptics.
 */
@Composable
fun FloatingMiniPlayer(
    playback: PlaybackUiState,
    isLiked: Boolean,
    localCoverPath: String? = null,
    settings: AppSettings,
    onExpand: () -> Unit,
    onTogglePlayPause: () -> Unit,
    onToggleLike: () -> Unit,
    onNext: () -> Unit,
    onPrevious: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val track = playback.currentTrack ?: return
    val tk = LocalSonaTokens.current
    val haptic = LocalHapticFeedback.current
    fun buzz() {
        if (settings.hapticsEnabled) haptic.performHapticFeedback(HapticFeedbackType.TextHandleMove)
    }

    var dragAccum by remember { mutableFloatStateOf(0f) }
    val compact = settings.miniPlayerCompact
    val isFloating = settings.dockStyle == PlayerDockStyle.FLOATING

    val progress = if (playback.durationMs > 0L) {
        (playback.positionMs.toFloat() / playback.durationMs.toFloat()).coerceIn(0f, 1f)
    } else {
        0f
    }

    val shape = if (isFloating) {
        RoundedCornerShape((tk.dockRadius - 4.dp).coerceAtLeast(8.dp))
    } else {
        RoundedCornerShape(topStart = tk.cardRadius, topEnd = tk.cardRadius)
    }

    Box(
        modifier = modifier
            .fillMaxWidth()
            .padding(horizontal = if (isFloating) 14.dp else 0.dp)
            .sonaLiquidGlass(
                shape = shape,
                opacityScale = if (settings.glassEnabled) 1.0f else settings.miniPlayerOpacity,
                lensScale = if (isFloating) 1.05f else 0.75f,
                blurScale = 1.0f,
            )
            .pointerInput(track.id) {
                detectHorizontalDragGestures(
                    onDragStart = { dragAccum = 0f },
                    onHorizontalDrag = { _, dragAmount -> dragAccum += dragAmount },
                    onDragEnd = {
                        if (dragAccum < -90f) {
                            buzz()
                            onNext()
                        } else if (dragAccum > 90f) {
                            buzz()
                            onPrevious()
                        }
                        dragAccum = 0f
                    },
                )
            }
            .clickable(onClick = onExpand),
    ) {
        Column {
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(
                        horizontal = if (compact) 10.dp else 12.dp,
                        vertical = if (compact) 6.dp else 9.dp,
                    ),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                AnimatedContent(
                    targetState = track.id,
                    transitionSpec = {
                        (fadeIn(tween(180)) + slideInVertically(tween(200)) { it / 4 }) togetherWith
                            (fadeOut(tween(120)) + slideOutVertically(tween(140)) { -it / 4 })
                    },
                    modifier = Modifier.weight(1f),
                    label = "mini_track_swap",
                ) { _ ->
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        TrackArtwork(
                            url = track.thumbnailUrl,
                            size = if (compact) 36.dp else 44.dp,
                            cornerRadius = tk.coverRadius,
                            localCoverPath = localCoverPath,
                        )
                        Spacer(Modifier.width(12.dp))
                        Column(modifier = Modifier.weight(1f)) {
                            Text(
                                text = track.title,
                                fontSize = if (compact) 13.sp else 14.sp,
                                fontWeight = FontWeight.SemiBold,
                                color = tk.text,
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                            )
                            if (!compact) {
                                Text(
                                    text = track.artist,
                                    fontSize = 12.sp,
                                    color = tk.muted,
                                    maxLines = 1,
                                    overflow = TextOverflow.Ellipsis,
                                )
                            }
                        }
                    }
                }

                IconButton(onClick = {
                    buzz()
                    onToggleLike()
                }, modifier = Modifier.size(if (compact) 34.dp else 38.dp)) {
                    val likeScale by animateFloatAsState(
                        targetValue = if (isLiked) 1.12f else 1.0f,
                        animationSpec = spring(dampingRatio = 0.45f, stiffness = Spring.StiffnessMedium),
                        label = "mini_like_pop",
                    )
                    Icon(
                        imageVector = if (isLiked) Icons.Rounded.Favorite else Icons.Rounded.FavoriteBorder,
                        contentDescription = null,
                        tint = if (isLiked) tk.accent else tk.muted,
                        modifier = Modifier
                            .size(if (compact) 18.dp else 20.dp)
                            .graphicsLayer { scaleX = likeScale; scaleY = likeScale },
                    )
                }

                Spacer(Modifier.width(2.dp))

                Box(
                    modifier = Modifier
                        .size(if (compact) 34.dp else 38.dp)
                        .clip(CircleShape)
                        .background(tk.accent)
                        .sonaBounceClickable(pressedScale = 0.88f) {
                            buzz()
                            onTogglePlayPause()
                        },
                    contentAlignment = Alignment.Center,
                ) {
                    if (playback.isBuffering && !playback.isPlaying) {
                        CircularProgressIndicator(
                            color = tk.onAccent,
                            strokeWidth = 2.2.dp,
                            modifier = Modifier.size(16.dp),
                        )
                    } else {
                        Icon(
                            imageVector = if (playback.isPlaying) Icons.Rounded.Pause else Icons.Rounded.PlayArrow,
                            contentDescription = null,
                            tint = tk.onAccent,
                            modifier = Modifier.size(if (compact) 20.dp else 22.dp),
                        )
                    }
                }
            }

            // Ultra-clean 2dp bottom progress hairline
            Box(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(horizontal = 14.dp)
                    .height(2.dp)
                    .clip(CircleShape)
                    .background(tk.fillSubtle),
            ) {
                Box(
                    modifier = Modifier
                        .fillMaxWidth(progress)
                        .fillMaxHeight()
                        .clip(CircleShape)
                        .background(tk.accent),
                )
            }
            Spacer(Modifier.height(2.dp))
        }
    }
}

private data class DockTabItem(
    val tab: MainTab,
    val icon: ImageVector,
    val labelRu: String,
    val labelEn: String,
)

private val DOCK_TABS = listOf(
    DockTabItem(MainTab.HOME, Icons.Rounded.Home, "Главная", "Home"),
    DockTabItem(MainTab.SEARCH, Icons.Rounded.Search, "Поиск", "Search"),
    DockTabItem(MainTab.LIBRARY, Icons.Rounded.LibraryMusic, "Медиатека", "Library"),
    DockTabItem(MainTab.ROOMS, Icons.Rounded.Devices, "Коннект", "Connect"),
    DockTabItem(MainTab.SETTINGS, Icons.Rounded.Settings, "Настройки", "Settings"),
)

/**
 * Apple iOS 26-style **Liquid Glass Bottom Dock** with real optical backdrop refraction and
 * spring-gliding luminous active tab pill ("перекатка").
 */
@Composable
fun FloatingBottomDock(
    activeTab: MainTab,
    settings: AppSettings,
    roomConnected: Boolean,
    onSelect: (MainTab) -> Unit,
    modifier: Modifier = Modifier,
) {
    val tk = LocalSonaTokens.current
    val lang = settings.language
    val haptic = LocalHapticFeedback.current
    val selectedIdx = DOCK_TABS.indexOfFirst { it.tab == activeTab }.coerceAtLeast(0)
    val isFloating = settings.dockStyle == PlayerDockStyle.FLOATING
    val iconOnly = settings.dockCompactIcons

    val dockShape = if (isFloating) RoundedCornerShape(tk.dockRadius) else RoundedCornerShape(0.dp)
    val innerRadius = (tk.dockRadius - 5.dp).coerceAtLeast(8.dp)

    Box(
        modifier = modifier
            .fillMaxWidth()
            .padding(horizontal = if (isFloating) 14.dp else 0.dp)
            .height(if (iconOnly) 54.dp else 62.dp)
            .sonaLiquidGlass(
                shape = dockShape,
                opacityScale = 0.92f,
                lensScale = if (isFloating) 1.15f else 0.70f,
                blurScale = 1.05f,
            ),
    ) {
        BoxWithConstraints(
            modifier = Modifier
                .fillMaxSize()
                .padding(5.dp),
        ) {
            val slotW = maxWidth / DOCK_TABS.size
            val pillX by animateDpAsState(
                targetValue = slotW * selectedIdx,
                animationSpec = if (settings.reduceAnimations) {
                    spring(stiffness = Spring.StiffnessHigh)
                } else {
                    spring(dampingRatio = 0.76f, stiffness = Spring.StiffnessMediumLow)
                },
                label = "dock_pill_roll",
            )

            // Luminous specular glass pill gliding smoothly underneath the active tab ("перекатка")
            val pillShape = RoundedCornerShape(innerRadius)
            val pillSpecular = Brush.verticalGradient(
                colors = if (tk.isLight) {
                    listOf(Color.White.copy(alpha = 0.85f), Color.White.copy(alpha = 0.45f))
                } else {
                    listOf(Color.White.copy(alpha = 0.22f), Color.White.copy(alpha = 0.08f))
                },
            )
            Box(
                modifier = Modifier
                    .offset(x = pillX)
                    .width(slotW)
                    .fillMaxHeight()
                    .clip(pillShape)
                    .background(if (settings.glassEnabled) pillSpecular else Brush.verticalGradient(listOf(tk.fillActive, tk.fillActive)))
                    .border(
                        width = 0.85.dp,
                        color = if (settings.glassEnabled) Color.White.copy(alpha = if (tk.isLight) 0.75f else 0.30f) else tk.borderHover,
                        shape = pillShape,
                    ),
            )

            Row(modifier = Modifier.fillMaxSize()) {
                DOCK_TABS.forEach { item ->
                    val active = item.tab == activeTab
                    val iconScale by animateFloatAsState(
                        targetValue = if (active) 1.09f else 0.96f,
                        animationSpec = spring(dampingRatio = 0.62f, stiffness = Spring.StiffnessMedium),
                        label = "tab_icon_scale_${item.tab}",
                    )
                    Box(
                        modifier = Modifier
                            .weight(1f)
                            .fillMaxHeight()
                            .clip(pillShape)
                            .sonaBounceClickable(pressedScale = 0.92f) {
                                if (!active && settings.hapticsEnabled) {
                                    haptic.performHapticFeedback(HapticFeedbackType.TextHandleMove)
                                }
                                onSelect(item.tab)
                            },
                        contentAlignment = Alignment.Center,
                    ) {
                        Column(
                            horizontalAlignment = Alignment.CenterHorizontally,
                            verticalArrangement = Arrangement.Center,
                        ) {
                            Box {
                                Icon(
                                    imageVector = item.icon,
                                    contentDescription = lang.t(item.labelRu, item.labelEn),
                                    tint = if (active) tk.text else tk.muted,
                                    modifier = Modifier
                                        .size(if (iconOnly) 24.dp else 22.dp)
                                        .graphicsLayer { scaleX = iconScale; scaleY = iconScale },
                                )
                                if (item.tab == MainTab.ROOMS && roomConnected) {
                                    Box(
                                        modifier = Modifier
                                            .align(Alignment.TopEnd)
                                            .size(7.dp)
                                            .clip(CircleShape)
                                            .background(tk.accent),
                                    )
                                }
                            }
                            if (!iconOnly) {
                                Spacer(Modifier.height(2.dp))
                                Text(
                                    text = lang.t(item.labelRu, item.labelEn),
                                    fontSize = 10.sp,
                                    fontWeight = if (active) FontWeight.SemiBold else FontWeight.Normal,
                                    color = if (active) tk.text else tk.muted,
                                    maxLines = 1,
                                )
                            }
                        }
                    }
                }
            }
        }
    }
}
