package dev.kyleus.sona.network

import android.content.Context
import android.net.wifi.WifiManager
import dev.kyleus.sona.model.defaultDeviceName
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import org.json.JSONObject
import java.net.DatagramPacket
import java.net.InetAddress
import java.net.InetSocketAddress
import java.net.MulticastSocket
import java.net.NetworkInterface
import java.net.SocketTimeoutException
import java.security.MessageDigest
import java.util.concurrent.ConcurrentHashMap

data class LanPeer(
    val deviceId: String,
    val name: String,
    val platform: String,
    /**
     * Non-reversible 12-hex SHA-256 fingerprint of the peer's normalized pair key
     * (`sona-lan-v2`). Raw pair keys are never broadcast over UDP.
     */
    val pairHint: String,
    val ip: String,
    val lastSeenMs: Long = System.currentTimeMillis(),
)

/**
 * Privacy-preserving Wi-Fi LAN discovery (`UDP 41877` broadcast + IPv4 multicast `239.255.77.77`)
 * using `sona-lan-v2`: peers advertise only a non-reversible SHA-256 `pair_hint` so already-paired
 * Sona Android and Sona Windows devices can discover and reconnect automatically without ever
 * leaking raw pair keys on shared Wi-Fi networks.
 */
class LanDiscoveryClient(
    private val context: Context,
    private val myDeviceId: String,
    private val deviceNameProvider: () -> String,
    private val pairKeyProvider: () -> String,
    private val onWindowsPeerDiscovered: (LanPeer) -> Unit,
) {
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
    private val peerMap = ConcurrentHashMap<String, LanPeer>()
    private val _peers = MutableStateFlow<List<LanPeer>>(emptyList())
    val peers: StateFlow<List<LanPeer>> = _peers.asStateFlow()

    private var listenerJob: Job? = null
    private var beaconJob: Job? = null
    private var multicastLock: WifiManager.MulticastLock? = null
    @Volatile
    private var socket: MulticastSocket? = null

    fun start() {
        if (listenerJob?.isActive == true) return
        acquireMulticastLock()

        listenerJob = scope.launch {
            var sock: MulticastSocket? = null
            try {
                sock = runCatching {
                    MulticastSocket(null).apply {
                        reuseAddress = true
                        broadcast = true
                        bind(InetSocketAddress(LAN_DISCOVERY_PORT))
                        soTimeout = 1_200
                    }
                }.getOrElse {
                    MulticastSocket().apply {
                        reuseAddress = true
                        broadcast = true
                        soTimeout = 1_200
                    }
                }
                runCatching {
                    sock.joinGroup(InetAddress.getByName(LAN_MULTICAST_IP))
                }
                socket = sock

                // Immediately probe the Wi-Fi subnet so PC replies quickly.
                sendPacket(sock, kind = "probe")

                val buf = ByteArray(1024)
                while (isActive) {
                    val pkt = DatagramPacket(buf, buf.size)
                    try {
                        sock.receive(pkt)
                        val raw = String(pkt.data, pkt.offset, pkt.length, Charsets.UTF_8)
                        val ip = pkt.address?.hostAddress.orEmpty()
                        handleIncomingPacket(raw, ip, sock, pkt.address, pkt.port)
                    } catch (_: SocketTimeoutException) {
                        pruneStalePeers()
                    } catch (_: Exception) {
                        if (!isActive) break
                        delay(500)
                    }
                }
            } finally {
                runCatching {
                    sock?.leaveGroup(InetAddress.getByName(LAN_MULTICAST_IP))
                }
                runCatching { sock?.close() }
                if (socket === sock) socket = null
            }
        }

        beaconJob = scope.launch {
            delay(350)
            while (isActive) {
                socket?.let { sock ->
                    val hasHint = pairKeyHint(pairKeyProvider()).isNotEmpty()
                    sendPacket(sock, kind = if (hasHint) "beacon" else "probe")
                }
                pruneStalePeers()
                delay(BEACON_INTERVAL_MS)
            }
        }
    }

    fun probeNow() {
        scope.launch {
            socket?.let { sendPacket(it, kind = "probe") }
        }
    }

    fun stop() {
        listenerJob?.cancel()
        beaconJob?.cancel()
        listenerJob = null
        beaconJob = null
        runCatching { socket?.close() }
        socket = null
        releaseMulticastLock()
    }

    private fun handleIncomingPacket(
        raw: String,
        ip: String,
        sock: MulticastSocket,
        srcAddr: InetAddress?,
        srcPort: Int,
    ) {
        val peer = parseLanPacket(raw, ip, myDeviceId) ?: return
        if (peer.pairHint.isNotEmpty()) {
            val isNew = !peerMap.containsKey(peer.deviceId)
            if (isNew && peerMap.size >= MAX_LAN_PEERS) {
                pruneStalePeers()
                if (peerMap.size >= MAX_LAN_PEERS) return
            }
            peerMap[peer.deviceId] = peer
            publishPeers()
            if (isNew && peer.platform == "windows") {
                onWindowsPeerDiscovered(peer)
            }
        }

        // If a PC sent a probe and we already have a pair key, reply with our non-reversible hint.
        val kind = runCatching { JSONObject(raw).optString("kind") }.getOrNull()
        val myHint = pairKeyHint(pairKeyProvider())
        if (kind == "probe" && srcAddr != null && myHint.isNotEmpty()) {
            runCatching {
                val bytes = buildPacketBytes(
                    kind = "beacon",
                    deviceId = myDeviceId,
                    name = deviceNameProvider(),
                    pairKey = pairKeyProvider(),
                )
                sock.send(DatagramPacket(bytes, bytes.size, srcAddr, srcPort))
            }
        }
    }

    private fun sendPacket(sock: MulticastSocket, kind: String) {
        val bytes = buildPacketBytes(
            kind = kind,
            deviceId = myDeviceId,
            name = deviceNameProvider(),
            pairKey = pairKeyProvider(),
        )
        val targets = buildSet {
            add("255.255.255.255")
            add(LAN_MULTICAST_IP)
            // Also send to each active Wi-Fi interface's directed subnet broadcast (e.g. 192.168.1.255)
            runCatching {
                val ifaces = NetworkInterface.getNetworkInterfaces()
                while (ifaces != null && ifaces.hasMoreElements()) {
                    val ni = ifaces.nextElement()
                    if (!ni.isUp || ni.isLoopback) continue
                    for (ia in ni.interfaceAddresses) {
                        val bcast = ia.broadcast?.hostAddress
                        if (!bcast.isNullOrBlank()) add(bcast)
                    }
                }
            }
        }
        for (addr in targets) {
            runCatching {
                val dp = DatagramPacket(bytes, bytes.size, InetAddress.getByName(addr), LAN_DISCOVERY_PORT)
                sock.send(dp)
            }
        }
    }

    private fun pruneStalePeers() {
        val cutoff = System.currentTimeMillis() - PEER_EXPIRE_MS
        var changed = false
        val it = peerMap.entries.iterator()
        while (it.hasNext()) {
            if (it.next().value.lastSeenMs < cutoff) {
                it.remove()
                changed = true
            }
        }
        if (changed) publishPeers()
    }

    private fun publishPeers() {
        _peers.value = peerMap.values.sortedBy { it.name.lowercase() }
    }

    private fun acquireMulticastLock() {
        runCatching {
            val wm = context.applicationContext.getSystemService(Context.WIFI_SERVICE) as? WifiManager
            if (wm != null && multicastLock == null) {
                multicastLock = wm.createMulticastLock("sona_lan_connect").apply {
                    setReferenceCounted(false)
                    acquire()
                }
            }
        }
    }

    private fun releaseMulticastLock() {
        runCatching {
            multicastLock?.takeIf { it.isHeld }?.release()
        }
        multicastLock = null
    }

    companion object {
        const val LAN_DISCOVERY_PORT = 41877
        const val LAN_MULTICAST_IP = "239.255.77.77"
        const val LAN_PROTO = "sona-lan-v2"
        private const val BEACON_INTERVAL_MS = 2_800L
        private const val PEER_EXPIRE_MS = 12_000L
        private const val MAX_LAN_PEERS = 32

        /**
         * Computes the exact 12-hex SHA-256 fingerprint used by Sona Desktop (`src/connect/lan.rs`):
         * `SHA-256("sona-lan-v2:" + normalizedPairKey)[0..12]`.
         */
        fun pairKeyHint(pairKey: String): String {
            val clean = ConnectClient.normalizePairKey(pairKey)
            if (clean.replace("-", "").length < 8) return ""
            val digest = MessageDigest.getInstance("SHA-256")
                .digest("sona-lan-v2:$clean".toByteArray(Charsets.UTF_8))
            val sb = StringBuilder(12)
            for (i in 0 until 6) {
                val b = digest[i].toInt() and 0xFF
                sb.append(HEX_CHARS[b ushr 4])
                sb.append(HEX_CHARS[b and 0x0F])
            }
            return sb.toString()
        }

        private const val HEX_CHARS = "0123456789abcdef"

        fun buildPacketBytes(
            kind: String,
            deviceId: String,
            name: String,
            pairKey: String,
        ): ByteArray {
            val obj = JSONObject()
                .put("proto", LAN_PROTO)
                .put("kind", kind)
                .put("device_id", deviceId)
                .put("name", name.trim().ifBlank { defaultDeviceName() })
                .put("platform", "android")
                .put("pair_hint", pairKeyHint(pairKey))
            return obj.toString().toByteArray(Charsets.UTF_8)
        }

        fun parseLanPacket(raw: String, ip: String, ignoreDeviceId: String): LanPeer? {
            val obj = runCatching { JSONObject(raw) }.getOrNull() ?: return null
            if (obj.optString("proto") != LAN_PROTO) return null
            val devId = obj.optString("device_id").trim().take(64)
            if (devId.isEmpty() || devId == ignoreDeviceId) return null
            val hint = obj.optString("pair_hint")
                .trim()
                .lowercase()
                .filter { it in '0'..'9' || it in 'a'..'f' }
                .take(16)
            return LanPeer(
                deviceId = devId,
                name = obj.optString("name").trim().take(48).ifBlank { "Sona Device" },
                platform = obj.optString("platform").trim().lowercase().take(16).ifBlank { "other" },
                pairHint = hint,
                ip = ip,
                lastSeenMs = System.currentTimeMillis(),
            )
        }
    }
}
