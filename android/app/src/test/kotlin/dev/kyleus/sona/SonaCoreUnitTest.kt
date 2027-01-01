package dev.kyleus.sona

import dev.kyleus.sona.audio.SmartShuffle
import dev.kyleus.sona.audio.SonaDspAudioProcessor
import dev.kyleus.sona.data.OfflineDownloadManager
import dev.kyleus.sona.model.ReverbPreset
import dev.kyleus.sona.model.SoundSettings
import dev.kyleus.sona.model.ThemePreset
import dev.kyleus.sona.model.Track
import dev.kyleus.sona.model.TrackSourceType
import dev.kyleus.sona.network.ConnectClient
import dev.kyleus.sona.network.LanDiscoveryClient
import dev.kyleus.sona.network.LyricsClient
import dev.kyleus.sona.network.RoomsClient
import dev.kyleus.sona.network.StreamResolver
import dev.kyleus.sona.network.YtmAuthHelper
import dev.kyleus.sona.network.YtmClient
import dev.kyleus.sona.ui.screens.filterCollectionTracks
import dev.kyleus.sona.ui.theme.paletteForPreset
import androidx.annotation.OptIn
import androidx.media3.common.C
import androidx.media3.common.audio.AudioProcessor
import androidx.media3.common.util.UnstableApi
import okhttp3.OkHttpClient
import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import java.nio.ByteBuffer
import java.nio.ByteOrder
import kotlin.math.abs

class SonaCoreUnitTest {

    @Test
    fun streamResolver_extractsVisitorDataToken() {
        val raw = """
            )]}'
            [["foo",123],["Cgt6UXV4WXpBYkNkRWZHaElqS2w%3D%3D",999]]
        """.trimIndent()
        assertEquals("Cgt6UXV4WXpBYkNkRWZHaElqS2w%3D%3D", StreamResolver.extractVisitorData(raw))
        assertNull(StreamResolver.extractVisitorData("""{"empty":true}"""))
    }

    @Test
    fun streamResolver_prefersOpusOverAacAndPremiumOverStandard() {
        val formats = JSONArray().apply {
            // Video stream should be ignored
            put(
                JSONObject()
                    .put("itag", 137)
                    .put("mimeType", "video/mp4; codecs=\"avc1.640028\"")
                    .put("bitrate", 4_000_000)
                    .put("url", "https://example.com/video.mp4"),
            )
            // Ciphered stream without direct url should be ignored
            put(
                JSONObject()
                    .put("itag", 251)
                    .put("mimeType", "audio/webm; codecs=\"opus\"")
                    .put("bitrate", 160_000)
                    .put("signatureCipher", "s=abc"),
            )
            // AAC 128k
            put(
                JSONObject()
                    .put("itag", 140)
                    .put("mimeType", "audio/mp4; codecs=\"mp4a.40.2\"")
                    .put("averageBitrate", 128_000)
                    .put("url", "https://example.com/aac128.m4a"),
            )
            // Opus 160k
            put(
                JSONObject()
                    .put("itag", 251)
                    .put("mimeType", "audio/webm; codecs=\"opus\"")
                    .put("averageBitrate", 160_000)
                    .put("url", "https://example.com/opus160.webm"),
            )
        }

        val bestStandard = StreamResolver.selectBestAudioFormat(formats, StreamResolver.VISIONOS_UA)
        assertNotNull(bestStandard)
        assertEquals(251, bestStandard!!.itag)
        assertEquals("https://example.com/opus160.webm", bestStandard.url)

        // Add Premium 256k AAC (itag 141) — should beat standard 160k Opus
        formats.put(
            JSONObject()
                .put("itag", 141)
                .put("mimeType", "audio/mp4; codecs=\"mp4a.40.2\"")
                .put("averageBitrate", 256_000)
                .put("url", "https://example.com/aac256.m4a"),
        )
        val bestPremium = StreamResolver.selectBestAudioFormat(formats, StreamResolver.VISIONOS_UA)
        assertNotNull(bestPremium)
        assertEquals(141, bestPremium!!.itag)
        assertEquals(256, bestPremium.bitrateKbps)
    }

    @Test
    fun lyricsClient_parsesStandardAndEnhancedLrc() {
        val lrc = """
            [00:12.50]First line here
            [00:16.00][01:02.25]Chorus repeats
            [00:20.00]<00:20.10>Word <00:20.60>by <00:21.20>word
        """.trimIndent()

        val lines = LyricsClient.parseLrc(lrc)
        assertEquals(4, lines.size)
        assertEquals(12_500L, lines[0].startMs)
        assertEquals("First line here", lines[0].text)

        assertEquals(16_000L, lines[1].startMs)
        assertEquals("Chorus repeats", lines[1].text)

        assertEquals(20_000L, lines[2].startMs)
        assertEquals("Word by word", lines[2].text)
        assertEquals(3, lines[2].words.size)
        assertEquals("Word", lines[2].words[0].text)
        assertEquals(20_100L, lines[2].words[0].startMs)
        assertEquals(20_600L, lines[2].words[0].endMs)

        assertEquals(62_250L, lines[3].startMs)
        assertEquals("Chorus repeats", lines[3].text)
    }

    @Test
    fun lyricsClient_sanitizesTrackTitleTags() {
        assertEquals("Midnight City", LyricsClient.sanitizeTitle("Midnight City (Official Video)"))
        assertEquals("Starboy", LyricsClient.sanitizeTitle("Starboy [Official Audio]"))
        assertEquals("Solo", LyricsClient.sanitizeTitle("Solo (feat. Artist)"))
    }

    @Test
    fun ytmAuthHelper_parsesCookiesAndBuildsSapisidHash() {
        val cookies = "SID=abc; __Secure-3PAPISID=secret123/xyz; PREF=hl=ru"
        assertTrue(YtmAuthHelper.hasValidSession(cookies))
        assertFalse(YtmAuthHelper.hasValidSession("SID=abc; PREF=hl=ru"))
        assertEquals("secret123/xyz", YtmAuthHelper.extractCookieValue(cookies, listOf("__Secure-3PAPISID")))

        val auth = YtmAuthHelper.buildSapisidHashHeader(cookies)
        assertNotNull(auth)
        assertTrue(auth!!.startsWith("SAPISIDHASH "))
        val tokenPart = auth.removePrefix("SAPISIDHASH ")
        val pieces = tokenPart.split('_')
        assertEquals(2, pieces.size)
        assertTrue(pieces[0].toLong() > 1_700_000_000L)
        assertEquals(40, pieces[1].length) // SHA-1 hex digest
    }

    @Test
    fun ytmClient_parsesDurations() {
        assertEquals(225L, YtmClient.parseDurationText("3:45"))
        assertEquals(3723L, YtmClient.parseDurationText("1:02:03"))
        assertNull(YtmClient.parseDurationText("invalid"))
        assertNull(YtmClient.parseDurationText(null))
    }

    @Test
    fun dspLimiter_staysLinearBelowKneeAndNeverClipsAboveCeiling() {
        val quiet = SonaDspAudioProcessor.softLimitToPcm16(0.5)
        assertTrue(abs(quiet - 16383) <= 1)

        val overloadPos = SonaDspAudioProcessor.softLimitToPcm16(4.0) // +12 dB overload
        assertTrue(overloadPos in 29_000..32_000)

        val overloadNeg = SonaDspAudioProcessor.softLimitToPcm16(-4.0)
        assertTrue(overloadNeg in -32_000..-29_000)
    }

    @Test
    fun roomsClient_parsesV1ServerEnvelopesAndBuildsClientEnvelopes() {
        val env = RoomsClient.buildClientEnvelope(
            type = "CHAT_SEND",
            payload = JSONObject().put("text", "привет"),
            id = "msg-1",
            timestampMs = 1_700_000_000_000L,
        )
        assertEquals(1, env.getInt("version"))
        assertEquals("CHAT_SEND", env.getString("type"))
        assertEquals("привет", env.getJSONObject("payload").getString("text"))

        var receivedTrack: Track? = null
        var receivedPlaying = false
        var receivedPos = -1L

        val client = RoomsClient(OkHttpClient()) { track, playing, pos ->
            receivedTrack = track
            receivedPlaying = playing
            receivedPos = pos
        }

        val joinedJson = JSONObject()
            .put("version", 1)
            .put("id", "srv-1")
            .put("type", "ROOM_JOINED")
            .put("timestamp", 1_700_000_000_000L)
            .put(
                "payload",
                JSONObject()
                    .put("room_code", "RYK-492")
                    .put("member_id", "m1")
                    .put("is_host", true)
                    .put(
                        "state",
                        JSONObject()
                            .put("room_code", "RYK-492")
                            .put("room_name", "S25U Session")
                            .put("host_id", "m1")
                            .put(
                                "members",
                                JSONArray().put(
                                    JSONObject()
                                        .put("id", "m1")
                                        .put("name", "Sona S25 Ultra")
                                        .put("is_host", true)
                                        .put("status", "playing"),
                                ),
                            )
                            .put(
                                "playback",
                                JSONObject()
                                    .put("is_playing", true)
                                    .put("position_ms", 15_000L)
                                    .put("server_timestamp_ms", 0L)
                                    .put(
                                        "current_track",
                                        JSONObject()
                                            .put("video_id", "dQw4w9WgXcQ")
                                            .put("title", "Test Song")
                                            .put("artist", "Test Artist")
                                            .put("duration", 213),
                                    ),
                            ),
                    ),
            )

        client.handleServerMessage(joinedJson.toString())

        val st = client.state.value
        assertTrue(st.connected)
        assertTrue(st.isHost)
        assertEquals("RYK-492", st.roomCode)
        assertEquals("S25U Session", st.roomName)
        assertEquals(1, st.members.size)

        assertNotNull(receivedTrack)
        assertEquals("dQw4w9WgXcQ", receivedTrack!!.id)
        assertTrue(receivedPlaying)
        assertEquals(15_000L, receivedPos)
    }

    @Test
    fun ytmClient_extractsBothModernAndLegacyContinuationTokens() {
        // Modern YTM continuationItemRenderer inside musicPlaylistShelfRenderer (page 1)
        val page1 = JSONObject().put(
            "contents",
            JSONObject().put(
                "musicPlaylistShelfRenderer",
                JSONObject().put(
                    "contents",
                    JSONArray().put(
                        JSONObject().put(
                            "continuationItemRenderer",
                            JSONObject().put(
                                "continuationEndpoint",
                                JSONObject().put(
                                    "continuationCommand",
                                    JSONObject().put("token", "4qmFsgModernToken123"),
                                ),
                            ),
                        ),
                    ),
                ),
            ),
        )
        val cont1 = YtmClient.extractShelfContinuationToken(page1, isFirstPage = true)
        assertNotNull(cont1)
        assertEquals("4qmFsgModernToken123", cont1!!.token)
        assertTrue(cont1.isCommandToken)

        // Legacy continuationContents -> nextContinuationData (page 2+)
        val page2 = JSONObject().put(
            "continuationContents",
            JSONObject().put(
                "musicPlaylistShelfContinuation",
                JSONObject().put(
                    "continuations",
                    JSONArray().put(
                        JSONObject().put(
                            "nextContinuationData",
                            JSONObject().put("continuation", "4qmFsgLegacyToken999"),
                        ),
                    ),
                ),
            ),
        )
        val cont2 = YtmClient.extractShelfContinuationToken(page2, isFirstPage = false)
        assertNotNull(cont2)
        assertEquals("4qmFsgLegacyToken999", cont2!!.token)
        assertFalse(cont2.isCommandToken)
    }

    @Test
    fun themes_all24BuiltinsAndCustomResolveCleanly() {
        assertEquals(24, ThemePreset.BUILTIN.size)
        for (preset in ThemePreset.entries) {
            val pal = paletteForPreset(preset, customHue = 195f, customIsLight = false)
            assertTrue(pal.background.alpha == 1f)
            assertTrue(pal.accent.alpha == 1f)
        }
    }

    @Test
    fun offlineManager_sanitizesTrackKeysSafely() {
        assertEquals("dQw4w9WgXcQ", OfflineDownloadManager.safeFileKey("dQw4w9WgXcQ"))
        assertEquals("abc_123-XYZ", OfflineDownloadManager.safeFileKey("abc/123-XYZ"))
        assertEquals("track", OfflineDownloadManager.safeFileKey(""))
    }

    @Test
    fun connectClient_parsesStateAndRemoteCommandsAndHandoff() {
        var handoffPausedBy: String? = null
        var remoteCmd: String? = null
        var remoteVol = -1.0

        val client = ConnectClient(
            http = OkHttpClient(),
            onPauseHandoff = { handoffPausedBy = it },
            onActivateHandoff = {},
            onRemoteCommand = { cmd, payload ->
                remoteCmd = cmd
                remoteVol = payload.optDouble("volume", -1.0)
            },
        )

        val stateMsg = JSONObject()
            .put("type", "CONNECT_STATE")
            .put("pair_key", "K7M2-9Q4P")
            .put("active_device_id", "pc_main")
            .put(
                "devices",
                JSONArray().put(
                    JSONObject()
                        .put("device_id", "pc_main")
                        .put("name", "Windows PC")
                        .put("platform", "windows")
                        .put("volume", 0.65),
                ),
            )
            .put(
                "playback",
                JSONObject()
                    .put("is_playing", true)
                    .put("position_ms", 25_000L)
                    .put("volume", 0.65)
                    .put(
                        "track",
                        JSONObject()
                            .put("video_id", "dQw4w9WgXcQ")
                            .put("title", "Song")
                            .put("artist", "Artist"),
                    ),
            )
        client.handleServerMessage(stateMsg.toString())

        val st = client.state.value
        assertTrue(st.connected)
        assertTrue(st.isRemoteActive)
        assertEquals("K7M2-9Q4P", st.pairKey)
        assertEquals("Windows PC", st.activeDevice?.name)
        assertEquals("Song", st.playback.track?.title)

        client.handleServerMessage(
            JSONObject()
                .put("type", "PAUSE_HANDOFF")
                .put("new_active_name", "Windows PC")
                .toString(),
        )
        assertEquals("Windows PC", handoffPausedBy)

        client.handleServerMessage(
            JSONObject()
                .put("type", "REMOTE_COMMAND")
                .put("command", "SET_VOLUME")
                .put("payload", JSONObject().put("volume", 0.4))
                .toString(),
        )
        assertEquals("SET_VOLUME", remoteCmd)
        assertEquals(0.4, remoteVol, 0.001)
    }

    @Test
    fun streamResolver_extractsCgsVisitorDataAndRejectsSurroundCodecs() {
        val rawCgs = """[["yt.sw.adr",null,[[["en","DE","Cgs3TVdrMmEyWG5ZOCiOttXZBjIKCgJERRIE"]]]]]"""
        assertEquals("Cgs3TVdrMmEyWG5ZOCiOttXZBjIKCgJERRIE", StreamResolver.extractVisitorData(rawCgs))

        val formats = JSONArray().apply {
            // 5.1 surround EC-3 at 384k must be rejected in favor of stereo Opus 251
            put(
                JSONObject()
                    .put("itag", 328)
                    .put("mimeType", "audio/mp4; codecs=\"ec-3\"")
                    .put("audioChannels", 6)
                    .put("averageBitrate", 384_000)
                    .put("url", "https://example.com/surround.m4a"),
            )
            put(
                JSONObject()
                    .put("itag", 251)
                    .put("mimeType", "audio/webm; codecs=\"opus\"")
                    .put("audioChannels", 2)
                    .put("averageBitrate", 140_000)
                    .put("contentLength", "2140457")
                    .put("url", "https://example.com/opus.webm"),
            )
        }
        val picked = StreamResolver.selectBestAudioFormat(formats, StreamResolver.VISIONOS_UA)
        assertNotNull(picked)
        assertEquals(251, picked!!.itag)
        assertEquals(2_140_457L, picked.contentLength)
    }

    @Test
    fun lyricsClient_parsesMusixmatchRichsyncWordTimings() {
        val sample = """
            [
              {"ts":13.542,"te":14.264,"l":[{"c":"Yeah","o":0}],"x":"Yeah"},
              {"ts":27.369,"te":28.18,"l":[{"c":"I've","o":0},{"c":" ","o":0.278},{"c":"been","o":0.333},{"c":" ","o":0.477},{"c":"call","o":0.733}],"x":"I've been call"}
            ]
        """.trimIndent()
        val lines = LyricsClient.parseMusixmatchRichsync(sample)
        assertEquals(2, lines.size)
        assertEquals(13_542L, lines[0].startMs)
        assertEquals(14_264L, lines[0].endMs)
        assertTrue(lines[0].hasExplicitEnd)
        assertEquals(3, lines[1].words.size)
        assertEquals("I've ", lines[1].words[0].text)
        assertEquals(27_369L, lines[1].words[0].startMs)
        assertEquals(27_647L, lines[1].words[0].endMs)
        assertEquals("call", lines[1].words[2].text)
        assertEquals(28_180L, lines[1].words[2].endMs)
    }

    @Test
    fun offlineManager_buildsByteRangesAndParsesContentRange() {
        val ranges = OfflineDownloadManager.buildByteRanges(1_200_000L, 512L * 1024L)
        assertEquals(3, ranges.size)
        assertEquals(0L to 524_287L, ranges[0])
        assertEquals(524_288L to 1_048_575L, ranges[1])
        assertEquals(1_048_576L to 1_199_999L, ranges[2])
        assertEquals(3_433_755L, OfflineDownloadManager.parseContentRangeTotal("bytes 0-524287/3433755"))
        assertNull(OfflineDownloadManager.parseContentRangeTotal("bytes 0-524287/*"))
    }

    @Test
    fun lanDiscovery_roundtripsBeaconWithHashedHintAndNeverExposesPairKey() {
        val bytes = LanDiscoveryClient.buildPacketBytes(
            kind = "beacon",
            deviceId = "pc_home_1",
            name = "Home PC",
            pairKey = "K7M2-9Q4P",
        )
        val raw = String(bytes, Charsets.UTF_8)
        // Raw pair_key MUST NOT appear anywhere on the wire!
        assertFalse(raw.contains("K7M2-9Q4P"))
        assertFalse(raw.contains("pair_key"))
        assertTrue(raw.contains("sona-lan-v2"))

        assertNull(LanDiscoveryClient.parseLanPacket(raw, "192.168.1.10", ignoreDeviceId = "pc_home_1"))
        val peer = LanDiscoveryClient.parseLanPacket(raw, "192.168.1.10", ignoreDeviceId = "android_s25u")
        assertNotNull(peer)
        assertEquals("Home PC", peer!!.name)
        assertEquals(LanDiscoveryClient.pairKeyHint("K7M2-9Q4P"), peer.pairHint)
        assertEquals(12, peer.pairHint.length)
        assertEquals("192.168.1.10", peer.ip)

        // Short keys (< 8 alnum chars) produce empty hint
        assertEquals("", LanDiscoveryClient.pairKeyHint("AB12"))
    }

    @OptIn(UnstableApi::class)
    @Test
    fun dspProcessor_handlesMonoAndStereoReverbAndNonFiniteInputSafely() {
        for (channels in listOf(1, 2)) {
            val proc = SonaDspAudioProcessor()
            proc.updateSettings(
                SoundSettings(
                    eqEnabled = true,
                    bands = listOf(3f, 2f, 0f, 0f, 0f, 0f, 0f, 0f, 2f, 3f),
                    preampDb = 1.5f,
                    reverbPreset = ReverbPreset.HALL,
                ),
            )
            val fmt = AudioProcessor.AudioFormat(44_100, channels, C.ENCODING_PCM_16BIT)
            val outFmt = proc.configure(fmt)
            assertEquals(channels, outFmt.channelCount)
            proc.flush()

            val frames = 256
            val input = ByteBuffer.allocate(frames * channels * 2).order(ByteOrder.LITTLE_ENDIAN)
            for (i in 0 until frames * channels) {
                input.putShort(if (i % 16 == 0) 12_000 else 0)
            }
            input.flip()
            proc.queueInput(input)
            val out = proc.output
            assertEquals(frames * channels * 2, out.remaining())
            // Verify non-silent finite PCM output produced for both mono and stereo
            var nonZero = 0
            while (out.hasRemaining()) {
                val s = out.short
                if (s.toInt() != 0) nonZero++
            }
            assertTrue("Expected processed audio samples for $channels ch", nonZero > 0)
        }
        assertEquals(0.toShort(), SonaDspAudioProcessor.softLimitToPcm16(Double.NaN))
        assertEquals(0.toShort(), SonaDspAudioProcessor.softLimitToPcm16(Double.POSITIVE_INFINITY))
    }

    @Test
    fun roomsClient_ignoresStalePlaybackRevisionsAndWrongProtocolVersion() {
        var lastPos = -1L
        val client = RoomsClient(OkHttpClient()) { _, _, pos -> lastPos = pos }

        val newer = JSONObject()
            .put("version", 1)
            .put("type", "PLAYBACK_STATE")
            .put(
                "payload",
                JSONObject()
                    .put("revision", 10)
                    .put("is_playing", false)
                    .put("position_ms", 42_000L)
                    .put(
                        "current_track",
                        JSONObject().put("video_id", "dQw4w9WgXcQ").put("title", "Song").put("artist", "Artist"),
                    ),
            )
        client.handleServerMessage(newer.toString())
        assertEquals(42_000L, lastPos)

        // Older revision must be ignored
        val stale = JSONObject()
            .put("version", 1)
            .put("type", "PLAYBACK_STATE")
            .put(
                "payload",
                JSONObject()
                    .put("revision", 9)
                    .put("is_playing", false)
                    .put("position_ms", 5_000L)
                    .put(
                        "current_track",
                        JSONObject().put("video_id", "dQw4w9WgXcQ").put("title", "Song").put("artist", "Artist"),
                    ),
            )
        client.handleServerMessage(stale.toString())
        assertEquals(42_000L, lastPos)

        // Unsupported protocol version must be ignored
        val wrongVersion = JSONObject()
            .put("version", 99)
            .put("type", "PLAYBACK_STATE")
            .put(
                "payload",
                JSONObject()
                    .put("revision", 999)
                    .put("is_playing", false)
                    .put("position_ms", 99_000L)
                    .put(
                        "current_track",
                        JSONObject().put("video_id", "dQw4w9WgXcQ").put("title", "Song").put("artist", "Artist"),
                    ),
            )
        client.handleServerMessage(wrongVersion.toString())
        assertEquals(42_000L, lastPos)
    }

    @Test
    fun smartShuffle_spreadsAllArtistsEvenlyWithZeroAdjacentRepeats() {
        // Skewed playlist: 3 heavy artists with 20 songs each + 40 diverse single-track artists = 100 tracks
        val tracks = buildList {
            for (a in 1..3) {
                for (i in 1..20) {
                    add(Track(id = "h_${a}_$i", title = "Song $i", artist = "HeavyArtist$a"))
                }
            }
            for (a in 1..40) {
                add(Track(id = "d_$a", title = "Unique $a", artist = "DiverseArtist$a"))
            }
        }
        val anchor = tracks.first()
        val shuffled1 = SmartShuffle.shuffle(tracks, anchorTrack = anchor, rng = kotlin.random.Random(42))
        val shuffled2 = SmartShuffle.shuffle(tracks, anchorTrack = anchor, rng = kotlin.random.Random(99))

        assertEquals(100, shuffled1.size)
        assertEquals(anchor.id, shuffled1.first().id)
        assertEquals(tracks.map { it.id }.toSet(), shuffled1.map { it.id }.toSet())

        // First 12 tracks must have high artist diversity (>= 8 distinct artists, NEVER stuck on 3!)
        val top12Artists = shuffled1.take(12).map { SmartShuffle.normalizePrimaryArtist(it.artist) }.toSet()
        assertTrue("Expected >= 8 distinct artists in top 12, got ${top12Artists.size}", top12Artists.size >= 8)

        // Zero back-to-back same-artist repeats anywhere in the entire 100-track queue!
        for (i in 1 until shuffled1.size) {
            val prev = SmartShuffle.normalizePrimaryArtist(shuffled1[i - 1].artist)
            val curr = SmartShuffle.normalizePrimaryArtist(shuffled1[i].artist)
            assertFalse("Back-to-back artist $curr at index $i", prev == curr)
        }

        // Different seed produces genuinely fresh order
        assertFalse(shuffled1.map { it.id } == shuffled2.map { it.id })
    }

    @Test
    fun lyricsClient_verifyMatchScoreRejectsWrongArtistOrMismatchedTitle() {
        // Same artist + same title -> accepted with strong score
        val exact = LyricsClient.verifyMatchScore(
            allowedArtists = listOf("FORTUNA 812"),
            targetTitle = "lora piana",
            targetDurationSecs = 142L,
            candArtist = "FORTUNA 812",
            candTitle = "lora piana",
            candDurationSecs = 143L,
        )
        assertNotNull(exact)
        assertTrue(exact!! >= 100)

        // Different artist even with matching duration must ALWAYS be rejected
        val wrongArtist = LyricsClient.verifyMatchScore(
            allowedArtists = listOf("2hollis"),
            targetTitle = "poster boy",
            targetDurationSecs = 142L,
            candArtist = "FORTUNA 812",
            candTitle = "poster boy",
            candDurationSecs = 142L,
        )
        assertNull(wrongArtist)

        // Unrelated short substring match in a much longer title must be rejected
        val partialWrongTitle = LyricsClient.verifyMatchScore(
            allowedArtists = listOf("FORTUNA 812"),
            targetTitle = "day",
            targetDurationSecs = 140L,
            candArtist = "FORTUNA 812",
            candTitle = "another day in paradise",
            candDurationSecs = 140L,
        )
        assertNull(partialWrongTitle)
    }

    @Test
    fun detailSearch_matchesMultiTokenTitleArtistAlbumAndYoNormalization() {
        val tracks = listOf(
            Track(id = "1", title = "lora piana", artist = "FORTUNA 812", album = "Single"),
            Track(id = "2", title = "Чёрный лёд", artist = "Монеточка", album = "Раскраски"),
            Track(id = "3", title = "poster boy", artist = "2hollis", album = "boy"),
        )
        assertEquals(3, filterCollectionTracks(tracks, "   ").size)
        assertEquals(listOf("1"), filterCollectionTracks(tracks, "fortuna lora").map { it.id })
        assertEquals(listOf("2"), filterCollectionTracks(tracks, "черный лед").map { it.id })
        assertEquals(listOf("3"), filterCollectionTracks(tracks, "2hollis").map { it.id })
        assertTrue(filterCollectionTracks(tracks, "nonexistent track").isEmpty())
    }
}
