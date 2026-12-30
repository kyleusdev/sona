package dev.kyleus.sona.ui.screens

import androidx.compose.foundation.BorderStroke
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
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Close
import androidx.compose.material.icons.rounded.Search
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.kyleus.sona.audio.PlaybackUiState
import dev.kyleus.sona.data.PersistedLibrary
import dev.kyleus.sona.model.AppLanguage
import dev.kyleus.sona.model.CollectionSummary
import dev.kyleus.sona.model.DownloadTaskState
import dev.kyleus.sona.model.SearchTab
import dev.kyleus.sona.model.Track
import dev.kyleus.sona.ui.SonaUiState
import dev.kyleus.sona.ui.components.RollingPillSelector
import dev.kyleus.sona.ui.components.TrackArtwork
import dev.kyleus.sona.ui.components.TrackRowItem
import dev.kyleus.sona.ui.theme.LocalSonaTokens

@Composable
fun SearchScreen(
    ui: SonaUiState,
    playback: PlaybackUiState,
    library: PersistedLibrary,
    downloads: Map<String, DownloadTaskState>,
    lang: AppLanguage,
    bottomPadding: PaddingValues,
    onQueryChanged: (String) -> Unit,
    onSubmit: () -> Unit,
    onSelectTab: (SearchTab) -> Unit,
    onPlayTracks: (List<Track>, Int) -> Unit,
    onOpenCollection: (CollectionSummary) -> Unit,
    onToggleLike: (Track) -> Unit,
    onToggleDownload: (Track) -> Unit,
    onPlayNext: (Track) -> Unit,
    onAddToPlaylist: (Track) -> Unit,
) {
    val tk = LocalSonaTokens.current
    val likedIds = library.likedTracks.map { it.id }.toSet()

    Column(
        modifier = Modifier
            .fillMaxSize()
            .statusBarsPadding()
            .padding(top = 12.dp),
    ) {
        Text(
            text = lang.t("Поиск", "Search"),
            fontSize = 26.sp,
            fontWeight = FontWeight.Bold,
            color = tk.text,
            modifier = Modifier.padding(horizontal = 18.dp),
        )
        Spacer(Modifier.height(12.dp))

        // Search pill input
        Surface(
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = 16.dp)
                .height(48.dp),
            shape = RoundedCornerShape(16.dp),
            color = tk.surface,
            border = BorderStroke(1.dp, tk.border),
        ) {
            Row(
                modifier = Modifier
                    .fillMaxSize()
                    .padding(horizontal = 14.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Icon(Icons.Rounded.Search, contentDescription = null, tint = tk.muted, modifier = Modifier.size(20.dp))
                Spacer(Modifier.width(10.dp))
                Box(modifier = Modifier.weight(1f)) {
                    if (ui.searchQuery.isEmpty()) {
                        Text(
                            text = lang.t("Треки, артисты, альбомы…", "Tracks, artists, albums…"),
                            fontSize = 14.sp,
                            color = tk.subtle,
                        )
                    }
                    BasicTextField(
                        value = ui.searchQuery,
                        onValueChange = onQueryChanged,
                        singleLine = true,
                        textStyle = TextStyle(fontSize = 14.sp, color = tk.text),
                        cursorBrush = SolidColor(tk.accent),
                        keyboardOptions = KeyboardOptions(imeAction = ImeAction.Search),
                        keyboardActions = KeyboardActions(onSearch = { onSubmit() }),
                        modifier = Modifier.fillMaxWidth(),
                    )
                }
                if (ui.searchQuery.isNotEmpty()) {
                    IconButton(onClick = { onQueryChanged("") }, modifier = Modifier.size(32.dp)) {
                        Icon(Icons.Rounded.Close, contentDescription = null, tint = tk.muted, modifier = Modifier.size(18.dp))
                    }
                }
            }
        }

        Spacer(Modifier.height(12.dp))

        RollingPillSelector(
            labels = SearchTab.entries.map { lang.t(it.labelRu, it.labelEn) },
            selectedIndex = SearchTab.entries.indexOf(ui.searchTab),
            onSelect = { onSelectTab(SearchTab.entries[it]) },
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = 16.dp),
        )

        Spacer(Modifier.height(10.dp))

        if (ui.searchLoading) {
            Box(modifier = Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
                CircularProgressIndicator(color = tk.accent, strokeWidth = 2.5.dp)
            }
        } else if (ui.searchQuery.isBlank()) {
            Box(modifier = Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
                Text(
                    text = lang.t("Найди любимую музыку в YouTube Music", "Find any song on YouTube Music"),
                    fontSize = 14.sp,
                    color = tk.subtle,
                )
            }
        } else {
            LazyColumn(
                modifier = Modifier.fillMaxSize(),
                contentPadding = PaddingValues(
                    top = 4.dp,
                    bottom = bottomPadding.calculateBottomPadding() + 18.dp,
                ),
            ) {
                when (ui.searchTab) {
                    SearchTab.SONGS -> {
                        val songs = ui.searchResults.songs
                        itemsIndexed(songs, key = { _, t -> "s_${t.id}" }) { idx, track ->
                            TrackRowItem(
                                track = track,
                                isCurrent = playback.currentTrack?.id == track.id,
                                isPlaying = playback.isPlaying,
                                isLiked = track.id in likedIds,
                                lang = lang,
                                onClick = { onPlayTracks(songs, idx) },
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
                    SearchTab.ALBUMS -> {
                        items(ui.searchResults.albums, key = { "al_${it.id}" }) { col ->
                            CollectionRowItem(col = col, onClick = { onOpenCollection(col) })
                        }
                    }
                    SearchTab.ARTISTS -> {
                        items(ui.searchResults.artists, key = { "ar_${it.id}" }) { col ->
                            CollectionRowItem(col = col, onClick = { onOpenCollection(col) })
                        }
                    }
                    SearchTab.PLAYLISTS -> {
                        items(ui.searchResults.playlists, key = { "pl_${it.id}" }) { col ->
                            CollectionRowItem(col = col, onClick = { onOpenCollection(col) })
                        }
                    }
                }
            }
        }
    }
}

@Composable
fun CollectionRowItem(
    col: CollectionSummary,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val tk = LocalSonaTokens.current
    Row(
        modifier = modifier
            .fillMaxWidth()
            .padding(horizontal = 8.dp)
            .clip(RoundedCornerShape(14.dp))
            .clickable(onClick = onClick)
            .padding(horizontal = 10.dp, vertical = 9.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        TrackArtwork(
            url = col.thumbnailUrl,
            size = 52.dp,
            cornerRadius = if (col.isArtist) 26.dp else 12.dp,
        )
        Spacer(Modifier.width(12.dp))
        Column(modifier = Modifier.weight(1f)) {
            Text(
                text = col.title,
                fontSize = 14.sp,
                fontWeight = FontWeight.SemiBold,
                color = tk.text,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            if (col.subtitle.isNotBlank()) {
                Text(
                    text = col.subtitle,
                    fontSize = 12.sp,
                    color = tk.muted,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
        }
    }
}
