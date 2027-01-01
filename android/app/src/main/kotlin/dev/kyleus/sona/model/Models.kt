package dev.kyleus.sona.model

import android.os.Build
import kotlinx.serialization.Serializable

fun defaultDeviceName(): String {
    val model = runCatching { Build.MODEL }.getOrNull()?.trim().orEmpty()
    return if (model.isNotEmpty() && !model.equals("unknown", ignoreCase = true)) {
        model.take(32)
    } else {
        "Sona Android"
    }
}

@Serializable
enum class AppLanguage {
    RU, EN;

    fun t(ru: String, en: String): String = if (this == RU) ru else en
}

/**
 * Full 24 built-in themes matching Sona Desktop 1:1 (`src/app/theme/presets.rs`) + Custom theme.
 */
@Serializable
enum class ThemePreset(
    val labelRu: String,
    val labelEn: String,
    val isLight: Boolean = false,
) {
    // Row 1 — Core dark & rich tinted darks
    OBSIDIAN("Тёмная", "Obsidian"),
    GRAPHITE("Графит", "Graphite"),
    AMBER_DARK("Оранжевая", "Amber"),
    GOLD_DARK("Жёлтая", "Gold"),
    AMETHYST("Фиолетовая", "Amethyst"),
    MIDNIGHT("Синяя", "Midnight"),
    EMERALD("Зелёная", "Emerald"),
    CRIMSON("Красная", "Crimson"),

    // Row 2 — Saturated atmosphere darks
    TEAL_DARK("Бирюзовая", "Teal"),
    ROSE_DARK("Розовая", "Rose"),
    MAGENTA_DARK("Пурпурная", "Magenta"),
    CYAN_DARK("Голубая", "Cyan"),
    CARBON("Янтарная", "Carbon"),
    LIME_DARK("Лаймовая", "Lime"),
    INDIGO_DARK("Индиго", "Indigo"),
    SUNSET_DARK("Закат", "Sunset"),

    // Row 3 — Clean light themes (LIGHT kept as alias for backwards compatibility)
    LIGHT("Светлая", "Light", isLight = true),
    LIGHT_SKY("Небо", "Sky Light", isLight = true),
    LIGHT_SAGE("Шалфей", "Sage Light", isLight = true),
    LIGHT_LAVENDER("Лаванда", "Lavender", isLight = true),
    LIGHT_ROSE("Пудра", "Blush", isLight = true),
    LIGHT_SAND("Песок", "Sand", isLight = true),
    LIGHT_ICE("Лёд", "Ice", isLight = true),
    LIGHT_PEACH("Персик", "Peach", isLight = true),

    // User-customized base theme
    CUSTOM("Своя", "Custom");

    companion object {
        val BUILTIN: List<ThemePreset> = entries.filter { it != CUSTOM }
    }
}

@Serializable
enum class AccentPreset(val labelRu: String, val labelEn: String) {
    THEME_DEFAULT("Из темы", "Theme"),
    MONOCHROME("Монохром", "Monochrome"),
    DYNAMIC_COVER("Обложка", "Cover Art"),
    VIOLET("Сирень", "Violet"),
    SKY("Небо", "Sky"),
    EMERALD("Изумруд", "Emerald"),
    AMBER("Янтарь", "Amber"),
    ROSE("Коралл", "Coral"),
    CRIMSON("Рубин", "Crimson"),
    CUSTOM_HUE("Свой цвет", "Custom");

    fun label(lang: AppLanguage): String = if (lang == AppLanguage.RU) labelRu else labelEn
}

@Serializable
enum class BackgroundMode(val labelRu: String, val labelEn: String) {
    SOLID("Цвет темы", "Theme"),
    COVER_COLORS("Цвета обложки", "Cover"),
    MEDIA("Фото / Видео", "Photo / Video");

    fun label(lang: AppLanguage): String = if (lang == AppLanguage.RU) labelRu else labelEn
}

@Serializable
enum class CornerStyle(val labelRu: String, val labelEn: String) {
    NONE("Нет", "None"),
    SHARP("Маленькое", "Small"),
    ROUNDED("Среднее", "Medium"),
    PILL("Большое", "Large");

    fun label(lang: AppLanguage): String = if (lang == AppLanguage.RU) labelRu else labelEn
}

@Serializable
enum class SeekBarStyle(val labelRu: String, val labelEn: String) {
    CLASSIC("Линия", "Line"),
    WAVEFORM("Волна трека", "Waveform"),
    CAPSULE("Капсула", "Capsule"),
    WAVY("Волна", "Wave"),
    EQUALIZER("Штрихи", "Bars"),
    SEGMENTED("Сегменты", "Segments");

    fun label(lang: AppLanguage): String = if (lang == AppLanguage.RU) labelRu else labelEn
}

@Serializable
enum class HeroWaveStyle(val labelRu: String, val labelEn: String) {
    DOT_BLOB("Точки", "Dot Blob"),
    LINES("Линии", "Lines"),
    AURORA("Аврора", "Aurora"),
    SPECTRUM("Спектр", "Spectrum"),
    MINIMAL("Скрыта", "Minimal");

    fun label(lang: AppLanguage): String = if (lang == AppLanguage.RU) labelRu else labelEn
}

@Serializable
enum class ParticleMode(val labelRu: String, val labelEn: String) {
    OFF("Выкл", "Off"),
    RAIN("Дождь", "Rain"),
    SNOW("Снег", "Snow"),
    DUST("Пыль", "Dust");

    fun label(lang: AppLanguage): String = if (lang == AppLanguage.RU) labelRu else labelEn
}

@Serializable
enum class VisualizerStyle(val labelRu: String, val labelEn: String) {
    BARS("Столбики", "Bars"),
    WAVE("Волна", "Wave"),
    OFF("Выкл", "Off");

    fun label(lang: AppLanguage): String = if (lang == AppLanguage.RU) labelRu else labelEn
}

@Serializable
enum class PlayerTitleAlign(val labelRu: String, val labelEn: String) {
    LEFT("Слева", "Left"),
    CENTER("По центру", "Center"),
    RIGHT("Справа", "Right");

    fun label(lang: AppLanguage): String = if (lang == AppLanguage.RU) labelRu else labelEn
}

@Serializable
enum class PlayerDockStyle(val labelRu: String, val labelEn: String) {
    FLOATING("Плавающая", "Floating"),
    EDGE_TO_EDGE("Во всю ширину", "Edge-to-Edge");

    fun label(lang: AppLanguage): String = if (lang == AppLanguage.RU) labelRu else labelEn
}

@Serializable
enum class PlayerBackdropMode(val labelRu: String, val labelEn: String) {
    BLURRED_COVER("Блюр обложки", "Cover Blur"),
    APP_BACKDROP("Фон / Видео", "App / Video"),
    AMOLED_DARK("AMOLED чёрный", "Pure AMOLED");

    fun label(lang: AppLanguage): String = if (lang == AppLanguage.RU) labelRu else labelEn
}

@Serializable
enum class CoverShape(val labelRu: String, val labelEn: String) {
    ROUNDED("Скруглённая", "Rounded"),
    SQUARE("Квадрат", "Square"),
    CIRCLE("Круг", "Circle"),
    VINYL("Винил", "Vinyl"),
}

@Serializable
enum class TrackSourceType {
    YOUTUBE_MUSIC,
    LOCAL_FILE,
}

@Serializable
data class Track(
    val id: String,
    val title: String,
    val artist: String,
    val artistId: String? = null,
    val album: String? = null,
    val albumId: String? = null,
    val durationSecs: Long? = null,
    val thumbnailUrl: String? = null,
    val sourceType: TrackSourceType = TrackSourceType.YOUTUBE_MUSIC,
    val localUri: String? = null,
    val isExplicit: Boolean = false,
) {
    fun formatDuration(): String {
        val total = durationSecs ?: return "--:--"
        val m = total / 60
        val s = total % 60
        return "%d:%02d".format(m, s)
    }

    fun highResThumbnail(): String? {
        val url = thumbnailUrl ?: return null
        return url
            .replace(Regex("=w\\d+-h\\d+[^&\\s]*"), "=w600-h600-l90-rj")
            .replace("hqdefault.jpg", "maxresdefault.jpg")
    }
}

@Serializable
data class CollectionSummary(
    val id: String,
    val title: String,
    val subtitle: String = "",
    val thumbnailUrl: String? = null,
    val isAlbum: Boolean = false,
    val isArtist: Boolean = false,
    val isLocalPlaylist: Boolean = false,
)

@Serializable
data class CollectionDetail(
    val id: String,
    val title: String,
    val subtitle: String = "",
    val description: String? = null,
    val thumbnailUrl: String? = null,
    val tracks: List<Track> = emptyList(),
    val isAlbum: Boolean = false,
    val isArtist: Boolean = false,
    val isLocalPlaylist: Boolean = false,
)

@Serializable
data class LocalPlaylist(
    val id: String,
    val name: String,
    val tracks: List<Track> = emptyList(),
    val createdAtMs: Long = System.currentTimeMillis(),
)

@Serializable
data class CustomEqPreset(
    val id: String,
    val name: String,
    val bands: List<Float>,
    val preampDb: Float = 0f,
)

data class HomeSection(
    val title: String,
    val tracks: List<Track> = emptyList(),
    val collections: List<CollectionSummary> = emptyList(),
)

data class SearchResults(
    val query: String = "",
    val songs: List<Track> = emptyList(),
    val albums: List<CollectionSummary> = emptyList(),
    val artists: List<CollectionSummary> = emptyList(),
    val playlists: List<CollectionSummary> = emptyList(),
)

enum class SearchTab(val labelRu: String, val labelEn: String) {
    SONGS("Треки", "Songs"),
    ALBUMS("Альбомы", "Albums"),
    ARTISTS("Артисты", "Artists"),
    PLAYLISTS("Плейлисты", "Playlists"),
}

enum class WaveMood(
    val labelRu: String,
    val labelEn: String,
    val queryHintRu: String,
    val queryHintEn: String,
    val discoveryBias: Float,
) {
    STANDARD("Стандарт", "Standard", "", "", 0.35f),
    CHILL("Чилл", "Chill", "chill lo-fi ambient", "chill lo-fi relaxing", 0.45f),
    JOY("Радость", "Happy", "веселая позитивная музыка", "feel good upbeat pop", 0.45f),
    SLEEP("Сон", "Sleep", "спокойная музыка для сна", "ambient sleep calm", 0.50f),
    HYPE("Хайп", "Hype", "кач фонк хип-хоп тренировка", "hype trap phonk workout", 0.45f),
    NIGHT("Ночь", "Night", "ночной драйв синтвейв", "night drive synthwave darkwave", 0.50f),
    MELANCHOLY("Меланхолия", "Melancholy", "грустная инди меланхолия", "sad indie melancholy", 0.45f),
    RAGE("Ярость", "Rage", "агрессивный рэп метал рок", "rage metal aggressive trap", 0.45f),
    FOCUS("Фокус", "Focus", "инструментальная музыка фокус", "focus deep work instrumental", 0.50f),
    SUMMER("Лето", "Summer", "летний вайб хаус поп", "summer vibes house pop", 0.45f),
    NICHE("Ниша", "Niche", "андеграунд альтернатива", "underground experimental indie", 0.85f),
    ICEBERG("Айсберг", "Iceberg", "редкий андеграунд новинки", "obscure deep cuts rare", 0.92f);

    fun label(lang: AppLanguage): String = if (lang == AppLanguage.RU) labelRu else labelEn
}

enum class WaveLanguage(val labelRu: String, val labelEn: String) {
    ANY("Любой", "Any"),
    RUSSIAN("Русский", "Russian"),
    ENGLISH("English", "English");

    fun label(lang: AppLanguage): String = if (lang == AppLanguage.RU) labelRu else labelEn
}

@Serializable
enum class RepeatMode {
    OFF, ALL, ONE;

    fun next(): RepeatMode = when (this) {
        OFF -> ALL
        ALL -> ONE
        ONE -> OFF
    }
}

@Serializable
enum class EqPreset(
    val labelRu: String,
    val labelEn: String,
    val bands: List<Float>,
    val preampDb: Float = 0f,
) {
    FLAT("Нейтральный", "Flat", listOf(0f, 0f, 0f, 0f, 0f, 0f, 0f, 0f, 0f, 0f), 0f),
    CLUB("Клуб", "Club", listOf(2f, 4f, 2f, 0f, 0f, 2f, 2f, 2f, 2f, 1f), -1f),
    BASS("Басы", "Bass", listOf(6f, 5f, 3.5f, 1.5f, 0f, 0f, 0f, 0.5f, 1f, 1f), -2.5f),
    VOCAL("Вокал", "Vocal", listOf(-2f, -1f, 0f, 2f, 4f, 4f, 3f, 1f, 0f, -1f), -1f),
    TREBLE("Высокие", "Air", listOf(0f, 0f, 0f, 0f, 0f, 1f, 2.5f, 4f, 5f, 5.5f), -1.5f),
    CUSTOM("Свой", "Custom", listOf(0f, 0f, 0f, 0f, 0f, 0f, 0f, 0f, 0f, 0f), 0f);

    fun label(lang: AppLanguage): String = if (lang == AppLanguage.RU) labelRu else labelEn

    companion object {
        val BUILTIN = listOf(FLAT, CLUB, BASS, VOCAL, TREBLE)
        val FREQ_LABELS = listOf("31", "62", "125", "250", "500", "1k", "2k", "4k", "8k", "16k")
        val FREQ_HZ = doubleArrayOf(31.25, 62.5, 125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0, 16000.0)
    }
}

@Serializable
enum class SpatialMode(val labelRu: String, val labelEn: String) {
    OFF("Выкл", "Off"),
    AUDIO_8D("8D", "8D"),
    AUDIO_16D("16D", "16D");

    fun label(lang: AppLanguage): String = if (lang == AppLanguage.RU) labelRu else labelEn
}

@Serializable
enum class ReverbPreset(val labelRu: String, val labelEn: String) {
    OFF("Нет", "Off"),
    ROOM("Комната", "Room"),
    HALL("Зал", "Hall"),
    ATMOSPHERE("Атмосфера", "Atmosphere");

    fun label(lang: AppLanguage): String = if (lang == AppLanguage.RU) labelRu else labelEn
}

@Serializable
data class SoundSettings(
    val eqEnabled: Boolean = false,
    val preset: EqPreset = EqPreset.FLAT,
    val bands: List<Float> = EqPreset.FLAT.bands,
    val preampDb: Float = 0f,
    val speed: Float = 1.0f,
    val spatialMode: SpatialMode = SpatialMode.OFF,
    val reverbPreset: ReverbPreset = ReverbPreset.OFF,
)

@Serializable
data class AppSettings(
    val language: AppLanguage = AppLanguage.RU,
    // Appearance & Theme Studio
    val theme: ThemePreset = ThemePreset.OBSIDIAN,
    val customThemeHue: Float = 240f,
    val customThemeIsLight: Boolean = false,
    val coverAdaptiveTheme: Boolean = false,
    val accentPreset: AccentPreset = AccentPreset.DYNAMIC_COVER,
    val customAccentHue: Float = 265f,
    val dynamicCoverAccent: Boolean = true,
    val cornerStyle: CornerStyle = CornerStyle.ROUNDED,
    val heroWaveStyle: HeroWaveStyle = HeroWaveStyle.DOT_BLOB,
    // Backdrop, Video Wallpaper, Glassmorphism & Particles
    val backgroundMode: BackgroundMode = BackgroundMode.SOLID,
    val backgroundMediaPath: String? = null,
    val backgroundIsVideo: Boolean = false,
    val backgroundDim: Float = 0.48f,
    val backgroundBlur: Float = 10f,
    val glassEnabled: Boolean = true,
    val glassOpacity: Float = 0.28f,
    val glassBlur: Float = 16f,
    val liquidGlassLens: Float = 0.78f,
    val particleMode: ParticleMode = ParticleMode.OFF,
    val particleDensity: Float = 0.55f,
    // Player & Dock Studio
    val coverShape: CoverShape = CoverShape.ROUNDED,
    val playerTitleAlign: PlayerTitleAlign = PlayerTitleAlign.LEFT,
    val playerBackdropMode: PlayerBackdropMode = PlayerBackdropMode.BLURRED_COVER,
    val seekBarStyle: SeekBarStyle = SeekBarStyle.CLASSIC,
    val visualizerStyle: VisualizerStyle = VisualizerStyle.BARS,
    val dockStyle: PlayerDockStyle = PlayerDockStyle.FLOATING,
    val dockCompactIcons: Boolean = false,
    val miniPlayerCompact: Boolean = false,
    val miniPlayerOpacity: Float = 0.97f,
    // Synced Lyrics Studio
    val lyricsCentered: Boolean = true,
    val lyricsActivePill: Boolean = false,
    val lyricsBlurInactive: Boolean = true,
    val lyricsFontScale: Float = 1.0f,
    val lyricsWordHighlight: Boolean = true,
    val lyricsUserOffsetMs: Long = 0L,
    // General & Audio
    val hapticsEnabled: Boolean = true,
    val reduceAnimations: Boolean = false,
    val audioCacheMaxMb: Int = 1024,
    val roomServerUrl: String = DEFAULT_ROOMS_SERVER_URL,
    val roomDisplayName: String = defaultDeviceName(),
    val connectPairKey: String = "",
    val connectDeviceName: String = defaultDeviceName(),
    val connectDeviceId: String = "",
    val connectAutoConnect: Boolean = true,
) {
    companion object {
        const val DEFAULT_ROOMS_SERVER_URL = "https://sona-rooms-server.pupsik-153287919.workers.dev"
    }
}

@Serializable
data class DownloadedTrackEntry(
    val track: Track,
    val audioPath: String,
    val coverPath: String? = null,
    val sizeBytes: Long = 0L,
    val formatLabel: String = "OPUS",
    val downloadedAtMs: Long = System.currentTimeMillis(),
)

enum class DownloadStatus {
    QUEUED,
    DOWNLOADING,
    FAILED,
}

data class DownloadTaskState(
    val trackId: String,
    val status: DownloadStatus,
    val progress: Float = 0f,
    val error: String? = null,
)

@Serializable
data class LyricWord(
    val text: String,
    val startMs: Long,
    val endMs: Long,
)

@Serializable
data class LyricLine(
    val startMs: Long,
    val endMs: Long,
    val text: String,
    val words: List<LyricWord> = emptyList(),
    val hasExplicitEnd: Boolean = false,
)

@Serializable
data class LyricsDocument(
    val trackId: String,
    val lines: List<LyricLine>,
    val synced: Boolean,
    val source: String,
    val lrcOffsetMs: Long = 0L,
) {
    val hasWordSync: Boolean
        get() = synced && lines.any { it.words.isNotEmpty() }
}

data class RoomMemberUi(
    val id: String,
    val name: String,
    val isHost: Boolean,
    val status: String = "idle",
)

data class RoomChatUi(
    val sender: String,
    val text: String,
    val timestampMs: Long,
)

data class RoomSessionState(
    val connected: Boolean = false,
    val connecting: Boolean = false,
    val roomCode: String = "",
    val roomName: String = "",
    val isHost: Boolean = false,
    val myMemberId: String = "",
    val members: List<RoomMemberUi> = emptyList(),
    val chat: List<RoomChatUi> = emptyList(),
    val error: String? = null,
)

data class ConnectDeviceUi(
    val deviceId: String,
    val name: String,
    val platform: String,
    val volume: Float = 0.8f,
)

data class ConnectPlaybackUi(
    val track: Track? = null,
    val queue: List<Track> = emptyList(),
    val queueIndex: Int = 0,
    val isPlaying: Boolean = false,
    val positionMs: Long = 0L,
    val durationMs: Long = 0L,
    val shuffle: Boolean = false,
    val repeat: RepeatMode = RepeatMode.OFF,
    val volume: Float = 0.8f,
    val updatedAtMs: Long = 0L,
)

data class ConnectSessionState(
    val connected: Boolean = false,
    val connecting: Boolean = false,
    val pairKey: String = "",
    val myDeviceId: String = "",
    val activeDeviceId: String? = null,
    val devices: List<ConnectDeviceUi> = emptyList(),
    val playback: ConnectPlaybackUi = ConnectPlaybackUi(),
    val error: String? = null,
) {
    val activeDevice: ConnectDeviceUi?
        get() = devices.find { it.deviceId == activeDeviceId }

    val isRemoteActive: Boolean
        get() = connected && activeDeviceId != null && activeDeviceId != myDeviceId
}
