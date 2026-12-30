package dev.kyleus.sona.ui.screens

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
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Add
import androidx.compose.material.icons.rounded.DownloadDone
import androidx.compose.material.icons.rounded.Favorite
import androidx.compose.material.icons.rounded.FolderOpen
import androidx.compose.material.icons.rounded.History
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.kyleus.sona.audio.PlaybackUiState
import dev.kyleus.sona.data.PersistedLibrary
import dev.kyleus.sona.model.AppLanguage
import dev.kyleus.sona.model.CollectionSummary
import dev.kyleus.sona.model.DownloadStatus
import dev.kyleus.sona.model.DownloadTaskState
import dev.kyleus.sona.model.Track
import dev.kyleus.sona.ui.SonaUiState
import dev.kyleus.sona.ui.components.RollingPillSelector
import dev.kyleus.sona.ui.components.TrackRowItem
import dev.kyleus.sona.ui.theme.LocalSonaTokens

@Composable
fun LibraryScreen(
    ui: SonaUiState,
    playback: PlaybackUiState,
    library: PersistedLibrary,
    downloads: Map<String, DownloadTaskState>,
    isSignedIn: Boolean,
    lang: AppLanguage,
    bottomPadding: PaddingValues,
    onOpenLiked: () -> Unit,
    onOpenHistory: () -> Unit,
    onOpenOffline: () -> Unit,
    onOpenCollection: (CollectionSummary) -> Unit,
    onCreatePlaylist: (String) -> Unit,
    onScanLocal: () -> Unit,
    onPlayTracks: (List<Track>, Int) -> Unit,
    onToggleLike: (Track) -> Unit,
    onPlayNext: (Track) -> Unit,
    onAddToPlaylist: (Track) -> Unit,
    onOpenGoogleLogin: () -> Unit,
) {
    val tk = LocalSonaTokens.current
    var subTab by remember { mutableIntStateOf(0) }
    var createDialogOpen by remember { mutableStateOf(false) }
    var newPlaylistName by remember { mutableStateOf("") }
    val likedIds = library.likedTracks.map { it.id }.toSet()

    if (createDialogOpen) {
        AlertDialog(
            onDismissRequest = { createDialogOpen = false },
            containerColor = tk.surface,
            titleContentColor = tk.text,
            title = { Text(lang.t("Новый плейлист", "New Playlist"), fontWeight = FontWeight.SemiBold) },
            text = {
                OutlinedTextField(
                    value = newPlaylistName,
                    onValueChange = { newPlaylistName = it },
                    placeholder = { Text(lang.t("Название плейлиста", "Playlist name")) },
                    singleLine = true,
                )
            },
            confirmButton = {
                TextButton(
                    onClick = {
                        if (newPlaylistName.isNotBlank()) {
                            onCreatePlaylist(newPlaylistName)
                            newPlaylistName = ""
                            createDialogOpen = false
                        }
                    },
                ) {
                    Text(lang.t("Создать", "Create"), color = tk.accent)
                }
            },
            dismissButton = {
                TextButton(onClick = { createDialogOpen = false }) {
                    Text(lang.t("Отмена", "Cancel"), color = tk.muted)
                }
            },
        )
    }

    LazyColumn(
        modifier = Modifier
            .fillMaxSize()
            .statusBarsPadding(),
        contentPadding = PaddingValues(
            top = 12.dp,
            bottom = bottomPadding.calculateBottomPadding() + 18.dp,
        ),
        verticalArrangement = Arrangement.spacedBy(14.dp),
    ) {
        item(key = "lib_header") {
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(horizontal = 18.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.SpaceBetween,
            ) {
                Text(
                    text = lang.t("Медиатека", "Library"),
                    fontSize = 26.sp,
                    fontWeight = FontWeight.Bold,
                    color = tk.text,
                )
                IconButton(
                    onClick = { createDialogOpen = true },
                    modifier = Modifier
                        .size(38.dp)
                        .clip(CircleShape)
                        .background(tk.surface),
                ) {
                    Icon(Icons.Rounded.Add, contentDescription = null, tint = tk.text)
                }
            }
        }

        // Pinned Liked & History tiles
        item(key = "pinned") {
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(horizontal = 16.dp),
                horizontalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                Surface(
                    modifier = Modifier
                        .weight(1f)
                        .clickable(onClick = onOpenLiked),
                    shape = RoundedCornerShape(18.dp),
                    color = tk.surface,
                    border = BorderStroke(1.dp, tk.border),
                ) {
                    Row(
                        modifier = Modifier.padding(14.dp),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(12.dp),
                    ) {
                        Box(
                            modifier = Modifier
                                .size(40.dp)
                                .clip(RoundedCornerShape(12.dp))
                                .background(tk.accent.copy(alpha = 0.16f)),
                            contentAlignment = Alignment.Center,
                        ) {
                            Icon(Icons.Rounded.Favorite, null, tint = tk.accent, modifier = Modifier.size(20.dp))
                        }
                        Column {
                            Text(lang.t("Избранное", "Liked"), fontSize = 14.sp, fontWeight = FontWeight.SemiBold, color = tk.text)
                            Text("${library.likedTracks.size}", fontSize = 12.sp, color = tk.muted)
                        }
                    }
                }

                Surface(
                    modifier = Modifier
                        .weight(1f)
                        .clickable(onClick = onOpenHistory),
                    shape = RoundedCornerShape(18.dp),
                    color = tk.surface,
                    border = BorderStroke(1.dp, tk.border),
                ) {
                    Row(
                        modifier = Modifier.padding(14.dp),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(12.dp),
                    ) {
                        Box(
                            modifier = Modifier
                                .size(40.dp)
                                .clip(RoundedCornerShape(12.dp))
                                .background(tk.fillActive),
                            contentAlignment = Alignment.Center,
                        ) {
                            Icon(Icons.Rounded.History, null, tint = tk.text, modifier = Modifier.size(20.dp))
                        }
                        Column {
                            Text(lang.t("История", "History"), fontSize = 14.sp, fontWeight = FontWeight.SemiBold, color = tk.text)
                            Text("${library.history.size}", fontSize = 12.sp, color = tk.muted)
                        }
                    }
                }
            }
        }

        // Offline Downloaded Tracks Card (works 100% in Airplane Mode!)
        item(key = "offline_banner") {
            val activeCount = downloads.values.count {
                it.status == DownloadStatus.QUEUED || it.status == DownloadStatus.DOWNLOADING
            }
            val offlineCount = library.downloadedTracks.size
            val offlineMb = ui.offlineBytes / (1024.0 * 1024.0)
            Surface(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(horizontal = 16.dp)
                    .clickable(onClick = onOpenOffline),
                shape = RoundedCornerShape(tk.cardRadius),
                color = tk.surface,
                border = BorderStroke(1.dp, tk.border),
            ) {
                Row(
                    modifier = Modifier.padding(14.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(12.dp),
                ) {
                    Box(
                        modifier = Modifier
                            .size(42.dp)
                            .clip(RoundedCornerShape(12.dp))
                            .background(tk.accent.copy(alpha = 0.16f)),
                        contentAlignment = Alignment.Center,
                    ) {
                        Icon(Icons.Rounded.DownloadDone, null, tint = tk.accent, modifier = Modifier.size(21.dp))
                    }
                    Column(modifier = Modifier.weight(1f)) {
                        Text(
                            text = lang.t("Скачанные (Оффлайн)", "Downloaded (Offline)"),
                            fontSize = 14.sp,
                            fontWeight = FontWeight.SemiBold,
                            color = tk.text,
                        )
                        Text(
                            text = if (activeCount > 0) {
                                lang.t(
                                    "$offlineCount на телефоне · скачивается ещё $activeCount",
                                    "$offlineCount saved · downloading $activeCount more",
                                )
                            } else if (offlineCount > 0) {
                                lang.t(
                                    "$offlineCount треков · %.1f МБ · без интернета".format(offlineMb),
                                    "$offlineCount tracks · %.1f MB · offline ready".format(offlineMb),
                                )
                            } else {
                                lang.t(
                                    "Нажми ⋮ у трека или ↓ в плейлисте, чтобы скачать",
                                    "Tap ⋮ on a track or ↓ in any playlist to save offline",
                                )
                            },
                            fontSize = 12.sp,
                            color = tk.muted,
                        )
                    }
                }
            }
        }

        item(key = "subtabs") {
            RollingPillSelector(
                labels = listOf(
                    lang.t("Плейлисты", "Playlists"),
                    lang.t("Локальные", "Local"),
                ),
                selectedIndex = subTab,
                onSelect = { subTab = it },
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(horizontal = 16.dp),
            )
        }

        if (subTab == 0) {
            if (!isSignedIn) {
                item(key = "signin_banner") {
                    Surface(
                        modifier = Modifier
                            .fillMaxWidth()
                            .padding(horizontal = 16.dp)
                            .clickable(onClick = onOpenGoogleLogin),
                        shape = RoundedCornerShape(16.dp),
                        color = tk.surface,
                        border = BorderStroke(1.dp, tk.border),
                    ) {
                        Column(modifier = Modifier.padding(16.dp)) {
                            Text(
                                text = lang.t("Подключить YouTube Music", "Connect YouTube Music"),
                                fontSize = 14.sp,
                                fontWeight = FontWeight.SemiBold,
                                color = tk.text,
                            )
                            Spacer(Modifier.height(3.dp))
                            Text(
                                text = lang.t(
                                    "Войди в Google, чтобы синхронизировать лайки и плейлисты",
                                    "Sign in with Google to sync liked songs and playlists",
                                ),
                                fontSize = 12.sp,
                                color = tk.muted,
                            )
                        }
                    }
                }
            }

            items(library.playlists, key = { "loc_pl_${it.id}" }) { pl ->
                CollectionRowItem(
                    col = CollectionSummary(
                        id = pl.id,
                        title = pl.name,
                        subtitle = lang.t("${pl.tracks.size} треков · Локальный", "${pl.tracks.size} tracks · Local"),
                        thumbnailUrl = pl.tracks.firstOrNull()?.thumbnailUrl,
                        isLocalPlaylist = true,
                    ),
                    onClick = {
                        onOpenCollection(
                            CollectionSummary(
                                id = pl.id,
                                title = pl.name,
                                subtitle = "${pl.tracks.size}",
                                thumbnailUrl = pl.tracks.firstOrNull()?.thumbnailUrl,
                                isLocalPlaylist = true,
                            ),
                        )
                    },
                )
            }

            items(ui.remotePlaylists, key = { "ytm_pl_${it.id}" }) { pl ->
                CollectionRowItem(col = pl, onClick = { onOpenCollection(pl) })
            }
        } else {
            item(key = "scan_local_btn") {
                Surface(
                    modifier = Modifier
                        .fillMaxWidth()
                        .padding(horizontal = 16.dp)
                        .clickable(onClick = onScanLocal),
                    shape = RoundedCornerShape(16.dp),
                    color = tk.surface,
                    border = BorderStroke(1.dp, tk.border),
                ) {
                    Row(
                        modifier = Modifier.padding(14.dp),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(12.dp),
                    ) {
                        Icon(Icons.Rounded.FolderOpen, null, tint = tk.accent)
                        Column {
                            Text(
                                text = lang.t("Сканировать музыку на телефоне", "Scan device audio files"),
                                fontSize = 14.sp,
                                fontWeight = FontWeight.SemiBold,
                                color = tk.text,
                            )
                            Text(
                                text = lang.t("FLAC, WAV, MP3, M4A, Opus", "FLAC, WAV, MP3, M4A, Opus"),
                                fontSize = 12.sp,
                                color = tk.muted,
                            )
                        }
                    }
                }
            }

            itemsIndexed(ui.localTracks, key = { _, t -> "loc_tr_${t.id}" }) { idx, track ->
                TrackRowItem(
                    track = track,
                    isCurrent = playback.currentTrack?.id == track.id,
                    isPlaying = playback.isPlaying,
                    isLiked = track.id in likedIds,
                    lang = lang,
                    onClick = { onPlayTracks(ui.localTracks, idx) },
                    onToggleLike = { onToggleLike(track) },
                    onPlayNext = { onPlayNext(track) },
                    onAddToPlaylist = { onAddToPlaylist(track) },
                    modifier = Modifier.padding(horizontal = 6.dp),
                )
            }
        }
    }
}
