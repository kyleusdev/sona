package dev.kyleus.sona.ui.screens

import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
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
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.Send
import androidx.compose.material.icons.automirrored.rounded.VolumeUp
import androidx.compose.material.icons.rounded.Computer
import androidx.compose.material.icons.rounded.ContentCopy
import androidx.compose.material.icons.rounded.Groups
import androidx.compose.material.icons.rounded.Pause
import androidx.compose.material.icons.rounded.PlayArrow
import androidx.compose.material.icons.rounded.Refresh
import androidx.compose.material.icons.rounded.SkipNext
import androidx.compose.material.icons.rounded.SkipPrevious
import androidx.compose.material.icons.rounded.Smartphone
import androidx.compose.material.icons.rounded.Wifi
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Slider
import androidx.compose.material3.SliderDefaults
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.kyleus.sona.model.AppLanguage
import dev.kyleus.sona.model.ConnectSessionState
import dev.kyleus.sona.model.RoomSessionState
import dev.kyleus.sona.network.LanDiscoveryClient
import dev.kyleus.sona.network.LanPeer
import dev.kyleus.sona.ui.components.RollingPillSelector
import dev.kyleus.sona.ui.components.SmallChoiceChip
import dev.kyleus.sona.ui.components.TrackArtwork
import dev.kyleus.sona.ui.theme.LocalSonaTokens

/**
 * Unified **Sona Connect** (Spotify Connect-style PC ⇄ S25 Ultra control & handoff)
 * and **Listen Together Rooms** screen with smooth spring tab switching.
 */
@Composable
fun RoomsScreen(
    room: RoomSessionState,
    connect: ConnectSessionState,
    lanPeers: List<LanPeer>,
    displayName: String,
    connectPairKeySaved: String,
    connectDeviceName: String,
    lang: AppLanguage,
    bottomPadding: PaddingValues,
    onDisplayNameChange: (String) -> Unit,
    onCreateRoom: (String) -> Unit,
    onJoinRoom: (String) -> Unit,
    onLeaveRoom: () -> Unit,
    onSendChat: (String) -> Unit,
    onCopiedCode: () -> Unit,
    onConnectDeviceNameChange: (String) -> Unit,
    onGenerateConnectKey: () -> Unit,
    onConnectWithKey: (String) -> Unit,
    onProbeLan: () -> Unit,
    onDisconnectConnect: () -> Unit,
    onTransferConnectTo: (String) -> Unit,
    onConnectRemoteCommand: (String) -> Unit,
    onConnectRemoteVolume: (Float) -> Unit,
) {
    val tk = LocalSonaTokens.current
    val context = LocalContext.current
    var modeTab by rememberSaveable { mutableIntStateOf(0) } // 0 = Sona Connect, 1 = Комнаты
    var showManualKey by rememberSaveable { mutableStateOf(false) }
    var roomNameInput by remember { mutableStateOf("") }
    var joinCodeInput by remember { mutableStateOf("") }
    var chatInput by remember { mutableStateOf("") }
    var pairKeyInput by remember(connectPairKeySaved) { mutableStateOf(connectPairKeySaved) }

    LazyColumn(
        modifier = Modifier
            .fillMaxSize()
            .statusBarsPadding(),
        contentPadding = PaddingValues(
            start = 18.dp,
            end = 18.dp,
            top = 12.dp,
            bottom = bottomPadding.calculateBottomPadding() + 24.dp,
        ),
        verticalArrangement = Arrangement.spacedBy(16.dp),
    ) {
        item(key = "rooms_connect_header") {
            Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                Text(
                    text = if (modeTab == 0) "Sona Connect" else lang.t("Слушать вместе", "Listen Together"),
                    fontSize = 26.sp,
                    fontWeight = FontWeight.Bold,
                    color = tk.text,
                )
                RollingPillSelector(
                    labels = listOf(
                        "Sona Connect",
                        lang.t("Комнаты", "Rooms"),
                    ),
                    selectedIndex = modeTab,
                    onSelect = { modeTab = it },
                )
            }
        }

        if (modeTab == 0) {
            // ------------------------------------------------------------------
            // SONA CONNECT (PC ⇄ Galaxy S25 Ultra Remote Control & Audio Handoff)
            // ------------------------------------------------------------------
            if (!connect.connected && !connect.connecting) {
                // 1. Zero-code Wi-Fi Auto-Discovery Card (primary experience!)
                item(key = "connect_wifi_radar") {
                    Surface(
                        shape = RoundedCornerShape(tk.cardRadius),
                        color = tk.surface,
                        border = BorderStroke(1.dp, tk.border),
                    ) {
                        Column(
                            modifier = Modifier
                                .fillMaxWidth()
                                .padding(16.dp),
                            verticalArrangement = Arrangement.spacedBy(12.dp),
                        ) {
                            Row(
                                modifier = Modifier.fillMaxWidth(),
                                verticalAlignment = Alignment.CenterVertically,
                                horizontalArrangement = Arrangement.SpaceBetween,
                            ) {
                                Row(
                                    verticalAlignment = Alignment.CenterVertically,
                                    horizontalArrangement = Arrangement.spacedBy(10.dp),
                                ) {
                                    Icon(Icons.Rounded.Wifi, null, tint = tk.accent, modifier = Modifier.size(22.dp))
                                    Column {
                                        Text(
                                            text = lang.t("Поиск по Wi-Fi", "Wi-Fi Discovery"),
                                            fontSize = 15.sp,
                                            fontWeight = FontWeight.Bold,
                                            color = tk.text,
                                        )
                                        Text(
                                            text = lang.t(
                                                "Без кодов — просто открой Sona на ПК в той же сети",
                                                "No code needed — just open Sona on PC on the same Wi-Fi",
                                            ),
                                            fontSize = 12.sp,
                                            color = tk.muted,
                                        )
                                    }
                                }
                                IconButton(onClick = onProbeLan) {
                                    Icon(Icons.Rounded.Refresh, null, tint = tk.muted)
                                }
                            }

                            if (lanPeers.isEmpty()) {
                                Row(
                                    modifier = Modifier
                                        .fillMaxWidth()
                                        .clip(RoundedCornerShape(12.dp))
                                        .background(tk.raised)
                                        .padding(12.dp),
                                    verticalAlignment = Alignment.CenterVertically,
                                    horizontalArrangement = Arrangement.spacedBy(10.dp),
                                ) {
                                    CircularProgressIndicator(
                                        color = tk.accent,
                                        strokeWidth = 2.dp,
                                        modifier = Modifier.size(16.dp),
                                    )
                                    Text(
                                        text = lang.t(
                                            "Ищем компьютер в вашей Wi-Fi сети…",
                                            "Scanning your Wi-Fi network for Sona PC…",
                                        ),
                                        fontSize = 12.sp,
                                        color = tk.muted,
                                    )
                                }
                            } else {
                                val savedHint = remember(connectPairKeySaved) {
                                    LanDiscoveryClient.pairKeyHint(connectPairKeySaved)
                                }
                                lanPeers.forEach { peer ->
                                    val matchesSaved = savedHint.isNotEmpty() && peer.pairHint == savedHint
                                    val handlePeerClick: () -> Unit = {
                                        if (matchesSaved) {
                                            onConnectWithKey(connectPairKeySaved)
                                        } else {
                                            showManualKey = true
                                        }
                                    }
                                    Surface(
                                        shape = RoundedCornerShape(14.dp),
                                        color = tk.raised,
                                        border = BorderStroke(
                                            1.dp,
                                            if (matchesSaved) tk.accent.copy(alpha = 0.55f) else tk.border,
                                        ),
                                        modifier = Modifier
                                            .fillMaxWidth()
                                            .clickable(onClick = handlePeerClick),
                                    ) {
                                        Row(
                                            modifier = Modifier.padding(12.dp),
                                            verticalAlignment = Alignment.CenterVertically,
                                            horizontalArrangement = Arrangement.spacedBy(12.dp),
                                        ) {
                                            Icon(
                                                imageVector = if (peer.platform == "windows") Icons.Rounded.Computer else Icons.Rounded.Smartphone,
                                                contentDescription = null,
                                                tint = if (matchesSaved) tk.accent else tk.muted,
                                                modifier = Modifier.size(22.dp),
                                            )
                                            Column(modifier = Modifier.weight(1f)) {
                                                Text(peer.name, fontSize = 14.sp, fontWeight = FontWeight.SemiBold, color = tk.text)
                                                Text(
                                                    text = if (matchesSaved) {
                                                        lang.t("Wi-Fi · ${peer.ip} · сохранённый ключ", "Wi-Fi · ${peer.ip} · paired key")
                                                    } else {
                                                        lang.t("Wi-Fi · ${peer.ip} · введите ключ с ПК", "Wi-Fi · ${peer.ip} · enter pair key from PC")
                                                    },
                                                    fontSize = 11.sp,
                                                    color = tk.muted,
                                                )
                                            }
                                            SmallChoiceChip(
                                                label = if (matchesSaved) {
                                                    lang.t("Подключить", "Connect")
                                                } else {
                                                    lang.t("Ключ", "Pair key")
                                                },
                                                selected = matchesSaved,
                                                onClick = handlePeerClick,
                                            )
                                        }
                                    }
                                }
                            }

                            // Optional manual pair-key toggle (hidden by default so no code clutter!)
                            Text(
                                text = if (showManualKey) {
                                    lang.t("Скрыть ввод ключа вручную", "Hide manual key")
                                } else {
                                    lang.t("Или подключить вручную по ключу (вне Wi-Fi) ▾", "Or connect with pair key (outside Wi-Fi) ▾")
                                },
                                fontSize = 12.sp,
                                fontWeight = FontWeight.Medium,
                                color = tk.muted,
                                modifier = Modifier
                                    .clickable { showManualKey = !showManualKey }
                                    .padding(vertical = 2.dp),
                            )

                            AnimatedVisibility(
                                visible = showManualKey,
                                enter = expandVertically() + fadeIn(),
                                exit = shrinkVertically() + fadeOut(),
                            ) {
                                Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                                    OutlinedTextField(
                                        value = connectDeviceName,
                                        onValueChange = onConnectDeviceNameChange,
                                        label = { Text(lang.t("Имя телефона", "Phone name")) },
                                        singleLine = true,
                                        modifier = Modifier.fillMaxWidth(),
                                    )
                                    OutlinedTextField(
                                        value = pairKeyInput,
                                        onValueChange = { pairKeyInput = it.uppercase().take(16) },
                                        label = { Text(lang.t("Ключ привязки", "Pair key")) },
                                        placeholder = { Text("K7M2-9Q4P") },
                                        singleLine = true,
                                        modifier = Modifier.fillMaxWidth(),
                                    )
                                    Button(
                                        onClick = { onConnectWithKey(pairKeyInput) },
                                        enabled = pairKeyInput.replace("-", "").trim().length >= 8,
                                        colors = ButtonDefaults.buttonColors(containerColor = tk.accent, contentColor = tk.onAccent),
                                        shape = RoundedCornerShape(14.dp),
                                        modifier = Modifier.fillMaxWidth().height(44.dp),
                                    ) {
                                        Text(lang.t("Подключить по ключу", "Connect with key"), fontWeight = FontWeight.SemiBold)
                                    }
                                    Button(
                                        onClick = onGenerateConnectKey,
                                        colors = ButtonDefaults.buttonColors(containerColor = tk.raised, contentColor = tk.text),
                                        shape = RoundedCornerShape(14.dp),
                                        modifier = Modifier.fillMaxWidth().height(42.dp),
                                    ) {
                                        Text(lang.t("Создать новый ключ", "Generate new key"), fontWeight = FontWeight.Medium)
                                    }
                                }
                            }
                        }
                    }
                }
            } else if (connect.connecting && connect.devices.isEmpty()) {
                item(key = "connect_loading") {
                    Box(
                        modifier = Modifier.fillMaxWidth().padding(vertical = 44.dp),
                        contentAlignment = Alignment.Center,
                    ) {
                        CircularProgressIndicator(color = tk.accent)
                    }
                }
            } else {
                // Connected Sona Connect Dashboard
                item(key = "connect_key_card") {
                    Surface(
                        shape = RoundedCornerShape(tk.cardRadius),
                        color = tk.surface,
                        border = BorderStroke(1.dp, tk.border),
                    ) {
                        Row(
                            modifier = Modifier.fillMaxWidth().padding(14.dp),
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.SpaceBetween,
                        ) {
                            Column {
                                Text(lang.t("Ключ Sona Connect · сохранён", "Pair Key · saved"), fontSize = 11.sp, color = tk.accent)
                                Text(connect.pairKey, fontSize = 17.sp, fontWeight = FontWeight.Bold, color = tk.text)
                            }
                            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                                Surface(
                                    modifier = Modifier.clickable {
                                        val cm = context.getSystemService(Context.CLIPBOARD_SERVICE) as ClipboardManager
                                        cm.setPrimaryClip(ClipData.newPlainText("Sona Connect", connect.pairKey))
                                        onCopiedCode()
                                    },
                                    shape = CircleShape,
                                    color = tk.raised,
                                    border = BorderStroke(0.75.dp, tk.border),
                                ) {
                                    Row(
                                        modifier = Modifier.padding(horizontal = 12.dp, vertical = 7.dp),
                                        verticalAlignment = Alignment.CenterVertically,
                                        horizontalArrangement = Arrangement.spacedBy(5.dp),
                                    ) {
                                        Icon(Icons.Rounded.ContentCopy, null, tint = tk.text, modifier = Modifier.size(14.dp))
                                        Text(lang.t("Копировать", "Copy"), fontSize = 12.sp, color = tk.text)
                                    }
                                }
                                SmallChoiceChip(
                                    label = lang.t("Откл.", "Leave"),
                                    selected = false,
                                    onClick = onDisconnectConnect,
                                )
                            }
                        }
                    }
                }

                // Remote Controller Card when playing on Windows PC!
                if (connect.isRemoteActive) {
                    item(key = "connect_remote_panel") {
                        val activeDev = connect.activeDevice
                        val pb = connect.playback
                        var localVol by remember(pb.volume) { mutableFloatStateOf(pb.volume) }

                        Surface(
                            shape = RoundedCornerShape(tk.cardRadius),
                            color = tk.surface,
                            border = BorderStroke(1.2.dp, tk.accent.copy(alpha = 0.55f)),
                        ) {
                            Column(
                                modifier = Modifier.fillMaxWidth().padding(16.dp),
                                verticalArrangement = Arrangement.spacedBy(12.dp),
                            ) {
                                Row(
                                    modifier = Modifier.fillMaxWidth(),
                                    verticalAlignment = Alignment.CenterVertically,
                                    horizontalArrangement = Arrangement.SpaceBetween,
                                ) {
                                    Text(
                                        text = lang.t(
                                            "Пульт: ${activeDev?.name ?: "ПК"}",
                                            "Controlling: ${activeDev?.name ?: "PC"}",
                                        ),
                                        fontSize = 12.sp,
                                        fontWeight = FontWeight.SemiBold,
                                        color = tk.accent,
                                    )
                                    SmallChoiceChip(
                                        label = lang.t("Звук сюда", "Play here"),
                                        selected = true,
                                        onClick = { onTransferConnectTo(connect.myDeviceId) },
                                    )
                                }

                                Row(
                                    verticalAlignment = Alignment.CenterVertically,
                                    horizontalArrangement = Arrangement.spacedBy(12.dp),
                                ) {
                                    TrackArtwork(
                                        url = pb.track?.thumbnailUrl,
                                        size = 54.dp,
                                        cornerRadius = tk.coverRadius,
                                    )
                                    Column(modifier = Modifier.weight(1f)) {
                                        Text(
                                            text = pb.track?.title ?: lang.t("Ничего не играет", "Idle"),
                                            fontSize = 15.sp,
                                            fontWeight = FontWeight.Bold,
                                            color = tk.text,
                                            maxLines = 1,
                                            overflow = TextOverflow.Ellipsis,
                                        )
                                        Text(
                                            text = pb.track?.artist.orEmpty(),
                                            fontSize = 12.sp,
                                            color = tk.muted,
                                            maxLines = 1,
                                            overflow = TextOverflow.Ellipsis,
                                        )
                                    }
                                }

                                Row(
                                    modifier = Modifier.fillMaxWidth(),
                                    horizontalArrangement = Arrangement.SpaceEvenly,
                                    verticalAlignment = Alignment.CenterVertically,
                                ) {
                                    IconButton(onClick = { onConnectRemoteCommand("PREV") }) {
                                        Icon(Icons.Rounded.SkipPrevious, null, tint = tk.text, modifier = Modifier.size(30.dp))
                                    }
                                    Box(
                                        modifier = Modifier
                                            .size(54.dp)
                                            .clip(CircleShape)
                                            .background(tk.accent)
                                            .clickable { onConnectRemoteCommand("TOGGLE") },
                                        contentAlignment = Alignment.Center,
                                    ) {
                                        Icon(
                                            imageVector = if (pb.isPlaying) Icons.Rounded.Pause else Icons.Rounded.PlayArrow,
                                            contentDescription = null,
                                            tint = tk.onAccent,
                                            modifier = Modifier.size(30.dp),
                                        )
                                    }
                                    IconButton(onClick = { onConnectRemoteCommand("NEXT") }) {
                                        Icon(Icons.Rounded.SkipNext, null, tint = tk.text, modifier = Modifier.size(30.dp))
                                    }
                                }

                                Row(
                                    modifier = Modifier.fillMaxWidth(),
                                    verticalAlignment = Alignment.CenterVertically,
                                    horizontalArrangement = Arrangement.spacedBy(10.dp),
                                ) {
                                    Icon(Icons.AutoMirrored.Rounded.VolumeUp, null, tint = tk.muted, modifier = Modifier.size(20.dp))
                                    Slider(
                                        value = localVol,
                                        onValueChange = {
                                            localVol = it
                                            onConnectRemoteVolume(it)
                                        },
                                        valueRange = 0f..1f,
                                        modifier = Modifier.weight(1f),
                                        colors = SliderDefaults.colors(
                                            thumbColor = tk.accent,
                                            activeTrackColor = tk.accent,
                                            inactiveTrackColor = tk.raised,
                                        ),
                                    )
                                    Text("${(localVol * 100).toInt()}%", fontSize = 11.sp, color = tk.muted)
                                }
                            }
                        }
                    }
                }

                // Connected Devices List
                item(key = "connect_devices_title") {
                    Text(
                        text = lang.t("Устройства онлайн (${connect.devices.size})", "Online Devices (${connect.devices.size})"),
                        fontSize = 14.sp,
                        fontWeight = FontWeight.SemiBold,
                        color = tk.muted,
                    )
                }

                items(connect.devices, key = { "cdev_${it.deviceId}" }) { dev ->
                    val isMe = dev.deviceId == connect.myDeviceId
                    val isActive = dev.deviceId == connect.activeDeviceId
                    Surface(
                        shape = RoundedCornerShape(tk.cardRadius),
                        color = tk.surface,
                        border = BorderStroke(
                            width = if (isActive) 1.4.dp else 1.dp,
                            color = if (isActive) tk.accent else tk.border,
                        ),
                        modifier = Modifier
                            .fillMaxWidth()
                            .clickable(enabled = !isActive) { onTransferConnectTo(dev.deviceId) },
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
                                    .background(if (isActive) tk.accent.copy(alpha = 0.18f) else tk.raised),
                                contentAlignment = Alignment.Center,
                            ) {
                                Icon(
                                    imageVector = if (dev.platform == "windows") Icons.Rounded.Computer else Icons.Rounded.Smartphone,
                                    contentDescription = null,
                                    tint = if (isActive) tk.accent else tk.text,
                                    modifier = Modifier.size(22.dp),
                                )
                            }
                            Column(modifier = Modifier.weight(1f)) {
                                Text(
                                    text = if (isMe) "${dev.name} (${lang.t("этот телефон", "this phone")})" else dev.name,
                                    fontSize = 14.sp,
                                    fontWeight = FontWeight.SemiBold,
                                    color = if (isActive) tk.accent else tk.text,
                                    maxLines = 1,
                                    overflow = TextOverflow.Ellipsis,
                                )
                                Text(
                                    text = when {
                                        isActive && connect.playback.isPlaying -> lang.t("Играет сейчас", "Playing now")
                                        isActive -> lang.t("Активно (пауза)", "Active (paused)")
                                        else -> lang.t("Нажми, чтобы переключить звук", "Tap to switch playback here")
                                    },
                                    fontSize = 12.sp,
                                    color = tk.muted,
                                )
                            }
                            if (isActive) {
                                SmallChoiceChip(lang.t("Активно", "Active"), selected = true, onClick = {})
                            } else {
                                SmallChoiceChip(
                                    label = if (isMe) lang.t("Сюда", "Here") else lang.t("Выбрать", "Switch"),
                                    selected = false,
                                    onClick = { onTransferConnectTo(dev.deviceId) },
                                )
                            }
                        }
                    }
                }

                val currentHint = LanDiscoveryClient.pairKeyHint(connect.pairKey)
                val extraLanPeers = lanPeers.filter {
                    it.pairHint.isNotEmpty() && it.pairHint != currentHint
                }
                if (extraLanPeers.isNotEmpty()) {
                    item(key = "connect_extra_lan_title") {
                        Text(
                            text = lang.t("Другие устройства Sona в Wi-Fi", "Other Sona devices on Wi-Fi"),
                            fontSize = 13.sp,
                            fontWeight = FontWeight.SemiBold,
                            color = tk.muted,
                        )
                    }
                    items(extraLanPeers, key = { "lan_extra_${it.deviceId}" }) { peer ->
                        Surface(
                            shape = RoundedCornerShape(tk.cardRadius),
                            color = tk.surface,
                            border = BorderStroke(1.dp, tk.border),
                            modifier = Modifier.fillMaxWidth(),
                        ) {
                            Row(
                                modifier = Modifier.padding(14.dp),
                                verticalAlignment = Alignment.CenterVertically,
                                horizontalArrangement = Arrangement.spacedBy(12.dp),
                            ) {
                                Icon(
                                    imageVector = if (peer.platform == "windows") Icons.Rounded.Computer else Icons.Rounded.Smartphone,
                                    contentDescription = null,
                                    tint = tk.muted,
                                    modifier = Modifier.size(22.dp),
                                )
                                Column(modifier = Modifier.weight(1f)) {
                                    Text(peer.name, fontSize = 14.sp, fontWeight = FontWeight.SemiBold, color = tk.text)
                                    Text(
                                        text = lang.t("Wi-Fi · ${peer.ip} · другой ключ привязки", "Wi-Fi · ${peer.ip} · different pair key"),
                                        fontSize = 11.sp,
                                        color = tk.muted,
                                    )
                                }
                            }
                        }
                    }
                }

                if (connect.devices.size <= 1) {
                    item(key = "connect_hint") {
                        Row(
                            modifier = Modifier.fillMaxWidth(),
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.SpaceBetween,
                        ) {
                            Text(
                                text = lang.t(
                                    "Введи этот ключ в Sona на ПК один раз — дальше они будут связываться автоматически",
                                    "Enter this pair key in Sona on PC once — afterwards they reconnect automatically",
                                ),
                                fontSize = 12.sp,
                                color = tk.muted,
                                modifier = Modifier.weight(1f),
                            )
                            IconButton(onClick = onProbeLan) {
                                Icon(Icons.Rounded.Refresh, null, tint = tk.accent)
                            }
                        }
                    }
                }
            }

            connect.error?.let { err ->
                item(key = "connect_err") {
                    Text(err, fontSize = 12.sp, color = tk.danger)
                }
            }
        } else {
            // ------------------------------------------------------------------
            // LISTEN TOGETHER ROOMS
            // ------------------------------------------------------------------
            if (!room.connected && !room.connecting) {
                item(key = "rooms_join_create") {
                    Surface(
                        shape = RoundedCornerShape(tk.cardRadius),
                        color = tk.surface,
                        border = BorderStroke(1.dp, tk.border),
                    ) {
                        Column(
                            modifier = Modifier
                                .fillMaxWidth()
                                .padding(16.dp),
                            verticalArrangement = Arrangement.spacedBy(12.dp),
                        ) {
                            OutlinedTextField(
                                value = displayName,
                                onValueChange = onDisplayNameChange,
                                label = { Text(lang.t("Твоё имя", "Your name")) },
                                singleLine = true,
                                modifier = Modifier.fillMaxWidth(),
                            )

                            OutlinedTextField(
                                value = joinCodeInput,
                                onValueChange = { joinCodeInput = it.uppercase().take(10) },
                                label = { Text(lang.t("Код комнаты", "Room code")) },
                                placeholder = { Text("ABC-123") },
                                singleLine = true,
                                modifier = Modifier.fillMaxWidth(),
                            )

                            Button(
                                onClick = { onJoinRoom(joinCodeInput) },
                                enabled = joinCodeInput.trim().length >= 3,
                                colors = ButtonDefaults.buttonColors(containerColor = tk.accent, contentColor = tk.onAccent),
                                shape = RoundedCornerShape(14.dp),
                                modifier = Modifier.fillMaxWidth().height(46.dp),
                            ) {
                                Text(lang.t("Войти в комнату", "Join Room"), fontWeight = FontWeight.SemiBold)
                            }
                        }
                    }
                }

                item(key = "rooms_create_card") {
                    Surface(
                        shape = RoundedCornerShape(tk.cardRadius),
                        color = tk.surface,
                        border = BorderStroke(1.dp, tk.border),
                    ) {
                        Column(
                            modifier = Modifier
                                .fillMaxWidth()
                                .padding(16.dp),
                            verticalArrangement = Arrangement.spacedBy(12.dp),
                        ) {
                            Text(
                                text = lang.t("Создать новую комнату", "Create a new room"),
                                fontSize = 15.sp,
                                fontWeight = FontWeight.SemiBold,
                                color = tk.text,
                            )
                            OutlinedTextField(
                                value = roomNameInput,
                                onValueChange = { roomNameInput = it.take(36) },
                                label = { Text(lang.t("Название комнаты (необязательно)", "Room name (optional)")) },
                                singleLine = true,
                                modifier = Modifier.fillMaxWidth(),
                            )
                            Button(
                                onClick = { onCreateRoom(roomNameInput) },
                                colors = ButtonDefaults.buttonColors(containerColor = tk.raised, contentColor = tk.text),
                                shape = RoundedCornerShape(14.dp),
                                modifier = Modifier.fillMaxWidth().height(46.dp),
                            ) {
                                Text(lang.t("Создать комнату", "Create Room"), fontWeight = FontWeight.SemiBold)
                            }
                        }
                    }
                }
            } else if (room.connecting) {
                item(key = "rooms_connecting") {
                    Box(modifier = Modifier.fillMaxWidth().padding(vertical = 48.dp), contentAlignment = Alignment.Center) {
                        CircularProgressIndicator(color = tk.accent)
                    }
                }
            } else {
                item(key = "room_active") {
                    Surface(
                        shape = RoundedCornerShape(tk.cardRadius),
                        color = tk.surface,
                        border = BorderStroke(1.dp, tk.border),
                    ) {
                        Column(
                            modifier = Modifier.fillMaxWidth().padding(16.dp),
                            verticalArrangement = Arrangement.spacedBy(12.dp),
                        ) {
                            Row(
                                modifier = Modifier.fillMaxWidth(),
                                verticalAlignment = Alignment.CenterVertically,
                                horizontalArrangement = Arrangement.SpaceBetween,
                            ) {
                                Column {
                                    Text(
                                        text = room.roomName.ifBlank { lang.t("Комната", "Room") },
                                        fontSize = 18.sp,
                                        fontWeight = FontWeight.Bold,
                                        color = tk.text,
                                    )
                                    Text(
                                        text = lang.t(
                                            "Участников: ${room.members.size}",
                                            "${room.members.size} listening",
                                        ),
                                        fontSize = 12.sp,
                                        color = tk.muted,
                                    )
                                }
                                Surface(
                                    modifier = Modifier.clickable {
                                        val cm = context.getSystemService(Context.CLIPBOARD_SERVICE) as ClipboardManager
                                        cm.setPrimaryClip(ClipData.newPlainText("Sona Room", room.roomCode))
                                        onCopiedCode()
                                    },
                                    shape = CircleShape,
                                    color = tk.fillActive,
                                    border = BorderStroke(0.75.dp, tk.borderHover),
                                ) {
                                    Row(
                                        modifier = Modifier.padding(horizontal = 12.dp, vertical = 7.dp),
                                        verticalAlignment = Alignment.CenterVertically,
                                        horizontalArrangement = Arrangement.spacedBy(6.dp),
                                    ) {
                                        Text(room.roomCode, fontWeight = FontWeight.Bold, fontSize = 13.sp, color = tk.text)
                                        Icon(Icons.Rounded.ContentCopy, null, tint = tk.muted, modifier = Modifier.size(14.dp))
                                    }
                                }
                            }

                            Row(
                                modifier = Modifier.fillMaxWidth(),
                                horizontalArrangement = Arrangement.spacedBy(8.dp),
                            ) {
                                room.members.take(6).forEach { member ->
                                    Surface(
                                        shape = CircleShape,
                                        color = tk.raised,
                                        border = BorderStroke(0.75.dp, tk.border),
                                    ) {
                                        Row(
                                            modifier = Modifier.padding(horizontal = 10.dp, vertical = 5.dp),
                                            verticalAlignment = Alignment.CenterVertically,
                                            horizontalArrangement = Arrangement.spacedBy(5.dp),
                                        ) {
                                            Icon(Icons.Rounded.Groups, null, tint = if (member.isHost) tk.accent else tk.muted, modifier = Modifier.size(14.dp))
                                            Text(member.name, fontSize = 12.sp, color = tk.text)
                                        }
                                    }
                                }
                            }

                            Button(
                                onClick = onLeaveRoom,
                                colors = ButtonDefaults.buttonColors(
                                    containerColor = tk.danger.copy(alpha = 0.16f),
                                    contentColor = tk.danger,
                                ),
                                shape = RoundedCornerShape(12.dp),
                                modifier = Modifier.fillMaxWidth(),
                            ) {
                                Text(lang.t("Покинуть комнату", "Leave Room"), fontWeight = FontWeight.SemiBold)
                            }
                        }
                    }
                }

                items(room.chat.takeLast(25)) { msg ->
                    Surface(
                        shape = RoundedCornerShape(14.dp),
                        color = tk.surface,
                        border = BorderStroke(0.75.dp, tk.border),
                        modifier = Modifier.fillMaxWidth(),
                    ) {
                        Column(modifier = Modifier.padding(horizontal = 12.dp, vertical = 8.dp)) {
                            Text(msg.sender, fontSize = 11.sp, fontWeight = FontWeight.SemiBold, color = tk.accent)
                            Text(msg.text, fontSize = 13.sp, color = tk.text)
                        }
                    }
                }

                item(key = "chat_input") {
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        OutlinedTextField(
                            value = chatInput,
                            onValueChange = { chatInput = it },
                            placeholder = { Text(lang.t("Написать в чат…", "Message room…")) },
                            singleLine = true,
                            modifier = Modifier.weight(1f),
                        )
                        IconButton(
                            onClick = {
                                if (chatInput.isNotBlank()) {
                                    onSendChat(chatInput)
                                    chatInput = ""
                                }
                            },
                            modifier = Modifier
                                .size(48.dp)
                                .clip(CircleShape)
                                .background(tk.accent),
                        ) {
                            Icon(Icons.AutoMirrored.Rounded.Send, null, tint = tk.onAccent)
                        }
                    }
                }
            }

            room.error?.let { err ->
                item(key = "room_err") {
                    Text(err, fontSize = 12.sp, color = tk.danger)
                }
            }
        }
    }
}
