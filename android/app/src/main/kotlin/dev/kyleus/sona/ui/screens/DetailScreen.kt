package dev.kyleus.sona.ui.screens

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.border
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
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.ArrowBack
import androidx.compose.material.icons.rounded.Close
import androidx.compose.material.icons.rounded.Download
import androidx.compose.material.icons.rounded.DownloadDone
import androidx.compose.material.icons.rounded.PlayArrow
import androidx.compose.material.icons.rounded.Search
import androidx.compose.material.icons.rounded.Shuffle
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.launch
import dev.kyleus.sona.audio.PlaybackUiState
import dev.kyleus.sona.data.PersistedLibrary
import dev.kyleus.sona.model.AppLanguage
import dev.kyleus.sona.model.CollectionDetail
import dev.kyleus.sona.model.DownloadStatus
import dev.kyleus.sona.model.DownloadTaskState
import dev.kyleus.sona.model.Track
import dev.kyleus.sona.model.TrackSourceType
import dev.kyleus.sona.ui.components.AmbientTopWash
import dev.kyleus.sona.ui.components.TrackArtwork
import dev.kyleus.sona.ui.components.TrackRowItem
import dev.kyleus.sona.ui.theme.LocalSonaTokens

@Composable
fun DetailScreen(
    detail: CollectionDetail,
    loading: Boolean,
    playback: PlaybackUiState,
    library: PersistedLibrary,
    downloads: Map<String, DownloadTaskState>,
    lang: AppLanguage,
    bottomPadding: PaddingValues,
    onBack: () -> Unit,
    onPlayTracks: (List<Track>, Int) -> Unit,
    onPlayShuffled: (List<Track>) -> Unit,
    onToggleLike: (Track) -> Unit,
    onToggleDownload: (Track) -> Unit,
    onDownloadAll: (List<Track>) -> Unit,
    onCancelAllDownloads: () -> Unit,
    onPlayNext: (Track) -> Unit,
    onAddToPlaylist: (Track) -> Unit,
) {
    val tk = LocalSonaTokens.current
    val likedIds = remember(library.likedTracks) { library.likedTracks.map { it.id }.toSet() }
    val listState = rememberLazyListState()
    val scope = rememberCoroutineScope()
    val searchFocusRequester = remember { FocusRequester() }
    val keyboard = LocalSoftwareKeyboardController.current

    var searchQuery by remember(detail.id) { mutableStateOf("") }
    val hasQuery = searchQuery.isNotBlank()
    val visibleTracks = remember(detail.tracks, searchQuery) {
        filterCollectionTracks(detail.tracks, searchQuery)
    }

    val downloadableTracks = detail.tracks.filter { it.sourceType == TrackSourceType.YOUTUBE_MUSIC }
    val downloadedCount = downloadableTracks.count { library.downloadedTracks.containsKey(it.id) }
    val activeInCollection = downloadableTracks.count {
        val st = downloads[it.id]?.status
        st == DownloadStatus.QUEUED || st == DownloadStatus.DOWNLOADING
    }
    val allDownloaded = downloadableTracks.isNotEmpty() && downloadedCount == downloadableTracks.size

    Box(modifier = Modifier.fillMaxSize()) {
        if (!tk.glassEnabled) {
            AmbientTopWash(accent = tk.accent)
        }

        LazyColumn(
            state = listState,
            modifier = Modifier
                .fillMaxSize()
                .statusBarsPadding(),
            contentPadding = PaddingValues(
                top = 8.dp,
                bottom = bottomPadding.calculateBottomPadding() + 20.dp,
            ),
        ) {
            item(key = "detail_top") {
                Column(
                    modifier = Modifier
                        .fillMaxWidth()
                        .padding(horizontal = 16.dp),
                    horizontalAlignment = Alignment.CenterHorizontally,
                ) {
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.SpaceBetween,
                    ) {
                        IconButton(onClick = onBack) {
                            Icon(Icons.AutoMirrored.Rounded.ArrowBack, contentDescription = null, tint = tk.text)
                        }
                        if (detail.tracks.isNotEmpty()) {
                            IconButton(
                                onClick = {
                                    scope.launch {
                                        listState.animateScrollToItem(1)
                                        runCatching { searchFocusRequester.requestFocus() }
                                        keyboard?.show()
                                    }
                                },
                            ) {
                                Icon(
                                    Icons.Rounded.Search,
                                    contentDescription = null,
                                    tint = if (hasQuery) tk.accent else tk.muted,
                                )
                            }
                        }
                    }

                    val heroOfflineCover = detail.tracks.firstOrNull()?.let { library.downloadedTracks[it.id]?.coverPath }
                    TrackArtwork(
                        url = detail.thumbnailUrl,
                        size = 186.dp,
                        cornerRadius = if (detail.isArtist) 93.dp else 22.dp,
                        localCoverPath = heroOfflineCover,
                    )
                    Spacer(Modifier.height(16.dp))
                    Text(
                        text = detail.title,
                        fontSize = 22.sp,
                        fontWeight = FontWeight.Bold,
                        color = tk.text,
                        textAlign = TextAlign.Center,
                        maxLines = 2,
                        overflow = TextOverflow.Ellipsis,
                    )
                    if (detail.subtitle.isNotBlank()) {
                        Spacer(Modifier.height(4.dp))
                        Text(
                            text = detail.subtitle,
                            fontSize = 13.sp,
                            color = tk.muted,
                            textAlign = TextAlign.Center,
                        )
                    }

                    Spacer(Modifier.height(16.dp))

                    val actionTracks = if (hasQuery) visibleTracks else detail.tracks
                    Row(
                        horizontalArrangement = Arrangement.spacedBy(10.dp),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Surface(
                            modifier = Modifier
                                .height(44.dp)
                                .clickable(enabled = actionTracks.isNotEmpty()) {
                                    onPlayTracks(actionTracks, 0)
                                },
                            shape = CircleShape,
                            color = tk.accent,
                        ) {
                            Row(
                                modifier = Modifier.padding(horizontal = 22.dp),
                                verticalAlignment = Alignment.CenterVertically,
                                horizontalArrangement = Arrangement.spacedBy(6.dp),
                            ) {
                                Icon(Icons.Rounded.PlayArrow, null, tint = tk.onAccent)
                                Text(
                                    text = lang.t("Слушать", "Play"),
                                    fontSize = 14.sp,
                                    fontWeight = FontWeight.SemiBold,
                                    color = tk.onAccent,
                                )
                            }
                        }

                        Surface(
                            modifier = Modifier
                                .height(44.dp)
                                .clickable(enabled = actionTracks.isNotEmpty()) {
                                    onPlayShuffled(actionTracks)
                                },
                            shape = CircleShape,
                            color = tk.surface,
                            border = BorderStroke(1.dp, tk.border),
                        ) {
                            Row(
                                modifier = Modifier.padding(horizontal = 18.dp),
                                verticalAlignment = Alignment.CenterVertically,
                                horizontalArrangement = Arrangement.spacedBy(6.dp),
                            ) {
                                Icon(Icons.Rounded.Shuffle, null, tint = tk.text, modifier = Modifier.size(18.dp))
                                Text(
                                    text = lang.t("Микс", "Shuffle"),
                                    fontSize = 14.sp,
                                    fontWeight = FontWeight.Medium,
                                    color = tk.text,
                                )
                            }
                        }

                        // Whole-playlist / Liked Songs offline download button!
                        if (downloadableTracks.isNotEmpty() && detail.id != "sona_offline") {
                            Surface(
                                modifier = Modifier
                                    .height(44.dp)
                                    .clickable {
                                        if (activeInCollection > 0) onCancelAllDownloads()
                                        else if (!allDownloaded) onDownloadAll(downloadableTracks)
                                    },
                                shape = CircleShape,
                                color = if (allDownloaded) tk.accent.copy(alpha = 0.18f) else tk.surface,
                                border = BorderStroke(1.dp, if (allDownloaded) tk.accent.copy(alpha = 0.4f) else tk.border),
                            ) {
                                Row(
                                    modifier = Modifier.padding(horizontal = 14.dp),
                                    verticalAlignment = Alignment.CenterVertically,
                                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                                ) {
                                    when {
                                        activeInCollection > 0 -> {
                                            CircularProgressIndicator(
                                                color = tk.accent,
                                                strokeWidth = 2.dp,
                                                modifier = Modifier.size(15.dp),
                                            )
                                            Text(
                                                text = "$downloadedCount/${downloadableTracks.size}",
                                                fontSize = 12.sp,
                                                fontWeight = FontWeight.Medium,
                                                color = tk.text,
                                            )
                                            Icon(Icons.Rounded.Close, null, tint = tk.muted, modifier = Modifier.size(15.dp))
                                        }
                                        allDownloaded -> {
                                            Icon(Icons.Rounded.DownloadDone, null, tint = tk.accent, modifier = Modifier.size(18.dp))
                                        }
                                        else -> {
                                            Icon(Icons.Rounded.Download, null, tint = tk.text, modifier = Modifier.size(18.dp))
                                        }
                                    }
                                }
                            }
                        }
                    }

                    Spacer(Modifier.height(14.dp))
                }
            }

            if (detail.tracks.isNotEmpty()) {
                item(key = "detail_search_bar") {
                    Row(
                        modifier = Modifier
                            .fillMaxWidth()
                            .padding(horizontal = 16.dp)
                            .padding(bottom = 12.dp)
                            .height(44.dp)
                            .clip(RoundedCornerShape(14.dp))
                            .background(tk.surface.copy(alpha = if (tk.glassEnabled) 0.72f else 1f))
                            .border(
                                width = 1.dp,
                                color = if (hasQuery) tk.accent.copy(alpha = 0.55f) else tk.border,
                                shape = RoundedCornerShape(14.dp),
                            )
                            .padding(horizontal = 12.dp),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Icon(
                            Icons.Rounded.Search,
                            contentDescription = null,
                            tint = if (hasQuery) tk.accent else tk.muted,
                            modifier = Modifier.size(19.dp),
                        )
                        Spacer(Modifier.width(9.dp))
                        Box(modifier = Modifier.weight(1f)) {
                            if (searchQuery.isEmpty()) {
                                Text(
                                    text = lang.t("Поиск в плейлисте…", "Find in playlist…"),
                                    fontSize = 14.sp,
                                    color = tk.subtle,
                                    maxLines = 1,
                                    overflow = TextOverflow.Ellipsis,
                                )
                            }
                            BasicTextField(
                                value = searchQuery,
                                onValueChange = { searchQuery = it },
                                singleLine = true,
                                textStyle = TextStyle(
                                    color = tk.text,
                                    fontSize = 14.sp,
                                    fontWeight = FontWeight.Normal,
                                ),
                                cursorBrush = SolidColor(tk.accent),
                                keyboardOptions = KeyboardOptions(imeAction = ImeAction.Search),
                                keyboardActions = KeyboardActions(onSearch = { keyboard?.hide() }),
                                modifier = Modifier
                                    .fillMaxWidth()
                                    .focusRequester(searchFocusRequester),
                            )
                        }
                        if (hasQuery) {
                            Spacer(Modifier.width(8.dp))
                            Text(
                                text = "${visibleTracks.size}/${detail.tracks.size}",
                                fontSize = 11.sp,
                                fontWeight = FontWeight.Medium,
                                color = tk.muted,
                            )
                            Spacer(Modifier.width(4.dp))
                            IconButton(
                                onClick = { searchQuery = "" },
                                modifier = Modifier.size(28.dp),
                            ) {
                                Icon(
                                    Icons.Rounded.Close,
                                    contentDescription = null,
                                    tint = tk.muted,
                                    modifier = Modifier.size(17.dp),
                                )
                            }
                        }
                    }
                }
            }

            if (loading && detail.tracks.isEmpty()) {
                item(key = "loading") {
                    Box(
                        modifier = Modifier
                            .fillMaxWidth()
                            .padding(vertical = 40.dp),
                        contentAlignment = Alignment.Center,
                    ) {
                        CircularProgressIndicator(color = tk.accent, strokeWidth = 2.5.dp)
                    }
                }
            } else if (hasQuery && visibleTracks.isEmpty()) {
                item(key = "empty_search") {
                    Column(
                        modifier = Modifier
                            .fillMaxWidth()
                            .padding(horizontal = 24.dp, vertical = 32.dp),
                        horizontalAlignment = Alignment.CenterHorizontally,
                    ) {
                        Text(
                            text = lang.t(
                                "По запросу «${searchQuery.trim()}» ничего не найдено",
                                "No tracks match \"${searchQuery.trim()}\"",
                            ),
                            fontSize = 14.sp,
                            color = tk.muted,
                            textAlign = TextAlign.Center,
                        )
                        Spacer(Modifier.height(10.dp))
                        Surface(
                            modifier = Modifier.clickable { searchQuery = "" },
                            shape = CircleShape,
                            color = tk.surface,
                            border = BorderStroke(1.dp, tk.border),
                        ) {
                            Text(
                                text = lang.t("Сбросить поиск", "Clear filter"),
                                fontSize = 13.sp,
                                fontWeight = FontWeight.Medium,
                                color = tk.accent,
                                modifier = Modifier.padding(horizontal = 16.dp, vertical = 8.dp),
                            )
                        }
                    }
                }
            } else {
                itemsIndexed(visibleTracks, key = { idx, t -> "dt_${idx}_${t.id}" }) { idx, track ->
                    TrackRowItem(
                        track = track,
                        isCurrent = playback.currentTrack?.id == track.id,
                        isPlaying = playback.isPlaying,
                        isLiked = track.id in likedIds,
                        lang = lang,
                        onClick = {
                            keyboard?.hide()
                            if (hasQuery && visibleTracks.size > 1) {
                                onPlayTracks(visibleTracks, idx)
                            } else {
                                val fullIdx = detail.tracks.indexOfFirst { it.id == track.id }.coerceAtLeast(0)
                                onPlayTracks(detail.tracks, fullIdx)
                            }
                        },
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

internal fun filterCollectionTracks(tracks: List<Track>, rawQuery: String): List<Track> {
    val tokens = rawQuery.trim()
        .lowercase()
        .replace('ё', 'е')
        .split(Regex("""\s+"""))
        .filter { it.isNotEmpty() }
    if (tokens.isEmpty()) return tracks
    return tracks.filter { track ->
        val haystack = buildString {
            append(track.title)
            append(' ')
            append(track.artist)
            track.album?.let {
                append(' ')
                append(it)
            }
        }.lowercase().replace('ё', 'е')
        tokens.all { tok -> haystack.contains(tok) }
    }
}
