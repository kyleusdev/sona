import { DurableObject } from "cloudflare:workers";

import type { RoomTrack } from "./protocol";
import type { Env } from "./room";
import { sanitizePositionMs, sanitizeTrack } from "./validation";

export type DevicePlatform = "windows" | "android" | "web" | "other";

export interface ConnectDeviceInfo {
  device_id: string;
  name: string;
  platform: DevicePlatform;
  volume: number;
  connected_at_ms: number;
}

export interface ConnectPlaybackSnapshot {
  track: RoomTrack | null;
  queue: RoomTrack[];
  queue_index: number;
  is_playing: boolean;
  position_ms: number;
  duration_ms: number;
  shuffle: boolean;
  repeat: "off" | "all" | "one";
  volume: number;
  updated_at_ms: number;
}

interface PersistedConnectData {
  pair_key: string;
  active_device_id: string | null;
  last_transfer_at_ms: number;
  playback: ConnectPlaybackSnapshot;
}

interface ConnectSocketAttachment {
  device_id: string;
  name: string;
  platform: DevicePlatform;
  volume: number;
  connected_at_ms: number;
  last_seen_ms: number;
}

const MAX_CONNECT_QUEUE = 60;
const CONNECT_EMPTY_TTL_MS = 24 * 60 * 60 * 1000; // Keep pair state for 24h when idle
const HANDOFF_GRACE_MS = 4_500; // Protect newly transferred device from in-flight old-device updates

const PAIR_ALPHABET = "ABCDEFGHJKLMNPQRSTUVWXYZ23456789";

export function generatePairKey(): string {
  const bytes = new Uint8Array(8);
  crypto.getRandomValues(bytes);
  let out = "";
  for (let i = 0; i < 8; i++) {
    if (i === 4) out += "-";
    out += PAIR_ALPHABET[bytes[i]! % PAIR_ALPHABET.length];
  }
  return out;
}

export function normalizePairKey(raw: string): string {
  return raw
    .trim()
    .toUpperCase()
    .replace(/[^A-Z0-9-]/g, "")
    .slice(0, 32);
}

export function isValidPairKey(key: string): boolean {
  const clean = key.replace(/-/g, "");
  return clean.length >= 4 && clean.length <= 24;
}

function defaultPlayback(now = Date.now()): ConnectPlaybackSnapshot {
  return {
    track: null,
    queue: [],
    queue_index: 0,
    is_playing: false,
    position_ms: 0,
    duration_ms: 0,
    shuffle: false,
    repeat: "off",
    volume: 0.8,
    updated_at_ms: now,
  };
}

function sanitizePlatform(raw: string | null): DevicePlatform {
  const lower = (raw ?? "").trim().toLowerCase();
  if (lower === "windows" || lower === "desktop" || lower === "pc") return "windows";
  if (lower === "android" || lower === "phone" || lower === "mobile") return "android";
  if (lower === "web") return "web";
  return "other";
}

function sanitizeDeviceName(raw: string | null, platform: DevicePlatform): string {
  const trimmed = (raw ?? "").trim().replace(/\s+/g, " ").slice(0, 36);
  if (trimmed.length > 0) return trimmed;
  if (platform === "windows") return "Windows PC";
  if (platform === "android") return "Android";
  return "Sona Device";
}

function sanitizeVolume(raw: unknown, fallback = 0.8): number {
  if (typeof raw !== "number" || !Number.isFinite(raw)) return fallback;
  return Math.max(0, Math.min(1, raw));
}

function sanitizeRepeat(raw: unknown): "off" | "all" | "one" {
  return raw === "all" || raw === "one" ? raw : "off";
}

/**
 * Durable Object implementing **Sona Connect** (Spotify Connect-style multi-device
 * remote control & instant playback handoff between Windows Sona and Sona Android).
 */
export class ConnectHub extends DurableObject<Env> {
  private data: PersistedConnectData;

  constructor(ctx: DurableObjectState, env: Env) {
    super(ctx, env);
    this.data = {
      pair_key: "",
      active_device_id: null,
      last_transfer_at_ms: 0,
      playback: defaultPlayback(),
    };

    ctx.blockConcurrencyWhile(async () => {
      this.ctx.storage.sql.exec(`
        CREATE TABLE IF NOT EXISTS connect_state (
          id INTEGER PRIMARY KEY CHECK (id = 1),
          data_json TEXT NOT NULL,
          updated_at_ms INTEGER NOT NULL
        )
      `);

      const row = this.ctx.storage.sql
        .exec<{ data_json: string }>("SELECT data_json FROM connect_state WHERE id = 1")
        .toArray()[0];

      if (row) {
        try {
          const parsed = JSON.parse(row.data_json) as PersistedConnectData;
          if (parsed && typeof parsed === "object") {
            this.data = {
              pair_key: parsed.pair_key ?? "",
              active_device_id: parsed.active_device_id ?? null,
              last_transfer_at_ms: parsed.last_transfer_at_ms ?? 0,
              playback: {
                ...defaultPlayback(),
                ...(parsed.playback ?? {}),
              },
            };
          }
        } catch {
          // Ignore malformed persisted row.
        }
      }
    });
  }

  async fetch(request: Request): Promise<Response> {
    const url = new URL(request.url);
    if (request.headers.get("Upgrade")?.toLowerCase() !== "websocket") {
      return Response.json({ error: "Expected WebSocket upgrade" }, { status: 426 });
    }

    const segments = url.pathname.split("/").filter(Boolean);
    const pairKey = normalizePairKey(segments[2] ?? "");
    if (!isValidPairKey(pairKey)) {
      return Response.json({ error: "Invalid pair key" }, { status: 400 });
    }

    const now = Date.now();
    if (!this.data.pair_key) {
      this.data.pair_key = pairKey;
    }

    const platform = sanitizePlatform(url.searchParams.get("platform"));
    const deviceId =
      (url.searchParams.get("device_id") ?? "")
        .trim()
        .replace(/[^A-Za-z0-9_-]/g, "")
        .slice(0, 48) || `dev_${crypto.randomUUID().slice(0, 10)}`;
    const name = sanitizeDeviceName(url.searchParams.get("name"), platform);

    // Close any stale socket belonging to the exact same device_id (zero-ghost reconnect)
    for (const sock of this.ctx.getWebSockets()) {
      const att = this.readAttachment(sock);
      if (att && att.device_id === deviceId) {
        try {
          sock.serializeAttachment(null);
          sock.close(1000, "Replaced by reconnected session");
        } catch {
          // Ignore already closing socket.
        }
      }
    }

    const pair = new WebSocketPair();
    const [client, server] = Object.values(pair);

    const attachment: ConnectSocketAttachment = {
      device_id: deviceId,
      name,
      platform,
      volume: 0.8,
      connected_at_ms: now,
      last_seen_ms: now,
    };
    this.ctx.acceptWebSocket(server);
    server.serializeAttachment(attachment);

    // If persisted active device is no longer connected, clear stale pointer
    if (this.data.active_device_id && !this.findSocketByDeviceId(this.data.active_device_id)) {
      this.data.active_device_id = null;
      this.data.playback.is_playing = false;
    }

    this.persist(now);
    await this.ctx.storage.deleteAlarm();

    this.broadcastConnectState(now);
    return new Response(null, { status: 101, webSocket: client });
  }

  async webSocketMessage(ws: WebSocket, message: string | ArrayBuffer): Promise<void> {
    if (typeof message !== "string") return;
    const sender = this.readAttachment(ws);
    if (!sender) return;

    let msg: Record<string, unknown>;
    try {
      const parsed = JSON.parse(message);
      if (!parsed || typeof parsed !== "object") return;
      msg = parsed as Record<string, unknown>;
    } catch {
      return;
    }

    const now = Date.now();
    sender.last_seen_ms = now;
    ws.serializeAttachment(sender);

    const type = typeof msg.type === "string" ? msg.type.toUpperCase() : "";

    if (type === "PING") {
      this.sendJson(ws, { type: "PONG", server_time_ms: now });
      return;
    }

    if (type === "STATE_UPDATE") {
      const pbRaw = (msg.playback && typeof msg.playback === "object"
        ? msg.playback
        : msg) as Record<string, unknown>;

      const isPlaying = Boolean(pbRaw.is_playing);
      const vol = sanitizeVolume(pbRaw.volume, sender.volume);
      sender.volume = vol;
      ws.serializeAttachment(sender);

      const curActiveSock = this.data.active_device_id
        ? this.findSocketByDeviceId(this.data.active_device_id)
        : null;
      const inHandoffGrace =
        this.data.last_transfer_at_ms > 0 && now - this.data.last_transfer_at_ms < HANDOFF_GRACE_MS;
      const forceClaim = Boolean(msg.force_claim);

      // Claim active device automatically if:
      // 1) We are already the active device
      // 2) No active device is online
      // 3) Outside the handoff grace window (or explicit force_claim), this device starts playing
      //    while the other device isn't playing (or explicitly started a new track locally).
      const shouldClaim =
        this.data.active_device_id === sender.device_id ||
        !curActiveSock ||
        (!inHandoffGrace && isPlaying && (!this.data.playback.is_playing || forceClaim));

      if (!shouldClaim) {
        return;
      }

      const prevActiveId = this.data.active_device_id;
      this.data.active_device_id = sender.device_id;

      const track = pbRaw.track ? sanitizeTrack(pbRaw.track) : null;
      const queueRaw = Array.isArray(pbRaw.queue) ? pbRaw.queue : null;
      const queue = queueRaw
        ? queueRaw
            .slice(0, MAX_CONNECT_QUEUE)
            .map((item) => sanitizeTrack(item))
            .filter((t): t is RoomTrack => t !== null)
        : this.data.playback.queue;

      const queueIndex =
        typeof pbRaw.queue_index === "number" && Number.isFinite(pbRaw.queue_index)
          ? Math.max(0, Math.floor(pbRaw.queue_index))
          : this.data.playback.queue_index;

      // During the handoff grace window, never let an initial buffering `is_playing: false`
      // from the newly activated device falsely mark the session paused.
      const effectivePlaying =
        inHandoffGrace && sender.device_id === this.data.active_device_id && this.data.playback.is_playing
          ? isPlaying || now - this.data.last_transfer_at_ms < 2_500
          : isPlaying;

      this.data.playback = {
        track: track ?? (pbRaw.track === null ? null : this.data.playback.track),
        queue,
        queue_index: queueIndex,
        is_playing: effectivePlaying,
        position_ms: sanitizePositionMs(pbRaw.position_ms) ?? 0,
        duration_ms: sanitizePositionMs(pbRaw.duration_ms) ?? 0,
        shuffle: typeof pbRaw.shuffle === "boolean" ? pbRaw.shuffle : this.data.playback.shuffle,
        repeat: pbRaw.repeat !== undefined ? sanitizeRepeat(pbRaw.repeat) : this.data.playback.repeat,
        volume: vol,
        updated_at_ms: now,
      };

      // If another device had been active and this device started playing, pause the old one cleanly
      if (effectivePlaying && prevActiveId && prevActiveId !== sender.device_id) {
        const oldSock = this.findSocketByDeviceId(prevActiveId);
        if (oldSock) {
          this.sendJson(oldSock, {
            type: "PAUSE_HANDOFF",
            new_active_device_id: sender.device_id,
            new_active_name: sender.name,
          });
        }
      }

      this.persist(now);
      // Broadcast to other devices (sender already has its own authoritative local state)
      this.broadcastConnectState(now, ws);
      return;
    }

    if (type === "TRANSFER_HERE") {
      const requestedTarget =
        typeof msg.target_device_id === "string" && msg.target_device_id.trim().length > 0
          ? msg.target_device_id.trim()
          : sender.device_id;

      const targetSock = this.findSocketByDeviceId(requestedTarget);
      if (!targetSock) {
        this.sendJson(ws, { type: "ERROR", message: "Target device is offline" });
        return;
      }
      const targetAtt = this.readAttachment(targetSock);
      if (!targetAtt) return;

      const prevActiveId = this.data.active_device_id;
      const estimatedPos = this.estimatePositionMs(now);

      // Optional fallback playback snapshot carried by sender if hub didn't have a track yet
      if (!this.data.playback.track && msg.playback && typeof msg.playback === "object") {
        const pbRaw = msg.playback as Record<string, unknown>;
        const fallbackTrack = pbRaw.track ? sanitizeTrack(pbRaw.track) : null;
        if (fallbackTrack) {
          const fallbackQueue = Array.isArray(pbRaw.queue)
            ? pbRaw.queue
                .slice(0, MAX_CONNECT_QUEUE)
                .map((item) => sanitizeTrack(item))
                .filter((t): t is RoomTrack => t !== null)
            : [fallbackTrack];
          this.data.playback = {
            ...this.data.playback,
            track: fallbackTrack,
            queue: fallbackQueue.length > 0 ? fallbackQueue : [fallbackTrack],
            position_ms: sanitizePositionMs(pbRaw.position_ms) ?? 0,
            duration_ms: sanitizePositionMs(pbRaw.duration_ms) ?? 0,
            is_playing: true,
            updated_at_ms: now,
          };
        }
      }

      const hasTrack = this.data.playback.track !== null;
      const shouldAutoPlay =
        typeof msg.auto_play === "boolean"
          ? msg.auto_play
          : hasTrack; // Switching output device resumes playback cleanly like Spotify Connect!

      this.data.active_device_id = targetAtt.device_id;
      this.data.last_transfer_at_ms = now;
      this.data.playback = {
        ...this.data.playback,
        is_playing: hasTrack ? shouldAutoPlay : false,
        position_ms: estimatedPos,
        volume: targetAtt.volume,
        updated_at_ms: now,
      };

      // Pause previous active device so audio seamlessly switches without echo/overlap
      if (prevActiveId && prevActiveId !== targetAtt.device_id) {
        const prevSock = this.findSocketByDeviceId(prevActiveId);
        if (prevSock) {
          this.sendJson(prevSock, {
            type: "PAUSE_HANDOFF",
            new_active_device_id: targetAtt.device_id,
            new_active_name: targetAtt.name,
          });
        }
      }

      // Broadcast updated active_device_id to ALL clients BEFORE activate so target knows it's active
      this.persist(now);
      this.broadcastConnectState(now);

      // Tell the newly active device to resume exact track/queue/timestamp!
      if (this.data.playback.track) {
        this.sendJson(targetSock, {
          type: "ACTIVATE_HANDOFF",
          playback: this.data.playback,
        });
      }
      return;
    }

    if (type === "COMMAND") {
      const command = typeof msg.command === "string" ? msg.command.trim().toUpperCase() : "";
      if (!command) return;
      const payload =
        msg.payload && typeof msg.payload === "object"
          ? (msg.payload as Record<string, unknown>)
          : {};

      const requestedTarget =
        typeof msg.target_device_id === "string" && msg.target_device_id.trim().length > 0
          ? msg.target_device_id.trim()
          : this.data.active_device_id;

      let targetSock = requestedTarget ? this.findSocketByDeviceId(requestedTarget) : null;
      if (!targetSock) {
        // Fallback to any other connected device if active isn't assigned yet
        targetSock = this.ctx
          .getWebSockets()
          .find((s) => this.readAttachment(s)?.device_id !== sender.device_id) ?? null;
      }
      if (!targetSock) {
        this.sendJson(ws, { type: "ERROR", message: "No active target device connected" });
        return;
      }

      // Update cached playback optimism for smooth remote slider feedback
      if (command === "SET_VOLUME") {
        const vol = sanitizeVolume(payload.volume, this.data.playback.volume);
        const targetAtt = this.readAttachment(targetSock);
        if (targetAtt) {
          targetAtt.volume = vol;
          targetSock.serializeAttachment(targetAtt);
        }
        this.data.playback.volume = vol;
        this.data.playback.updated_at_ms = now;
        this.persist(now);
      } else if (command === "SEEK") {
        this.data.playback.position_ms = sanitizePositionMs(payload.position_ms) ?? this.data.playback.position_ms;
        this.data.playback.updated_at_ms = now;
        this.persist(now);
      }

      this.sendJson(targetSock, {
        type: "REMOTE_COMMAND",
        from_device_id: sender.device_id,
        from_name: sender.name,
        command,
        payload,
      });
      return;
    }
  }

  async webSocketClose(ws: WebSocket): Promise<void> {
    await this.handleDisconnect(ws);
  }

  async webSocketError(ws: WebSocket): Promise<void> {
    await this.handleDisconnect(ws);
  }

  async alarm(): Promise<void> {
    if (this.ctx.getWebSockets().length === 0) {
      this.ctx.storage.sql.exec("DELETE FROM connect_state");
    }
  }

  private async handleDisconnect(ws: WebSocket): Promise<void> {
    const leaving = this.readAttachment(ws);
    try {
      ws.serializeAttachment(null);
    } catch {
      // Ignore already closed socket.
    }
    const now = Date.now();
    if (leaving && this.data.active_device_id === leaving.device_id) {
      this.data.playback.position_ms = this.estimatePositionMs(now);
      this.data.playback.is_playing = false;
      this.data.playback.updated_at_ms = now;
      this.data.active_device_id = null;
      this.persist(now);
    }

    const remaining = this.listDevices(ws);
    if (remaining.length === 0) {
      await this.ctx.storage.setAlarm(now + CONNECT_EMPTY_TTL_MS);
    } else {
      this.broadcastConnectState(now, ws, ws);
    }
  }

  private estimatePositionMs(now: number): number {
    const pb = this.data.playback;
    if (!pb.is_playing || pb.updated_at_ms <= 0) return pb.position_ms;
    const elapsed = Math.max(0, Math.min(now - pb.updated_at_ms, 60 * 60 * 1000));
    const est = pb.position_ms + elapsed;
    return pb.duration_ms > 0 ? Math.min(est, pb.duration_ms) : est;
  }

  private listDevices(exclude?: WebSocket): ConnectDeviceInfo[] {
    const out: ConnectDeviceInfo[] = [];
    for (const sock of this.ctx.getWebSockets()) {
      if (exclude && sock === exclude) continue;
      const att = this.readAttachment(sock);
      if (!att) continue;
      out.push({
        device_id: att.device_id,
        name: att.name,
        platform: att.platform,
        volume: att.volume,
        connected_at_ms: att.connected_at_ms,
      });
    }
    return out;
  }

  private findSocketByDeviceId(deviceId: string): WebSocket | null {
    for (const sock of this.ctx.getWebSockets()) {
      const att = this.readAttachment(sock);
      if (att && att.device_id === deviceId) return sock;
    }
    return null;
  }

  private readAttachment(ws: WebSocket): ConnectSocketAttachment | null {
    try {
      const att = ws.deserializeAttachment() as ConnectSocketAttachment | null;
      return att && typeof att.device_id === "string" ? att : null;
    } catch {
      return null;
    }
  }

  private broadcastConnectState(
    now: number,
    excludeBroadcast?: WebSocket,
    excludeFromList?: WebSocket
  ): void {
    const payload = JSON.stringify({
      type: "CONNECT_STATE",
      pair_key: this.data.pair_key,
      active_device_id: this.data.active_device_id,
      devices: this.listDevices(excludeFromList),
      playback: {
        ...this.data.playback,
        position_ms: this.estimatePositionMs(now),
        updated_at_ms: now,
      },
      server_time_ms: now,
    });
    for (const sock of this.ctx.getWebSockets()) {
      if (excludeBroadcast && sock === excludeBroadcast) continue;
      try {
        sock.send(payload);
      } catch {
        // Ignore stale closing socket.
      }
    }
  }

  private sendJson(ws: WebSocket, obj: unknown): void {
    try {
      ws.send(JSON.stringify(obj));
    } catch {
      // Ignore closed socket.
    }
  }

  private persist(now: number): void {
    this.ctx.storage.sql.exec(
      "INSERT OR REPLACE INTO connect_state (id, data_json, updated_at_ms) VALUES (1, ?, ?)",
      JSON.stringify(this.data),
      now
    );
  }
}
