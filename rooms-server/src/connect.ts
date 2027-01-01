import { DurableObject } from "cloudflare:workers";

import type { RoomTrack } from "./protocol";
import type { Env } from "./room";
import { MAX_WS_MESSAGE_BYTES, sanitizePositionMs, sanitizeTrack } from "./validation";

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
  resume_token: string;
  name: string;
  platform: DevicePlatform;
  volume: number;
  connected_at_ms: number;
  last_seen_ms: number;
  rate_window_start_ms?: number;
  rate_count?: number;
}

const MAX_CONNECT_QUEUE = 60;
const MAX_CONNECT_SOCKETS = 16;
const CONNECT_PRESENCE_TTL_MS = 45_000; // Evict dead sockets after 3 missed 15s pings
const CONNECT_EMPTY_TTL_MS = 24 * 60 * 60 * 1000; // Keep pair state for 24h when idle
const HANDOFF_GRACE_MS = 4_500; // Protect newly transferred device from in-flight old-device updates
const RATE_WINDOW_MS = 10_000;
const MAX_COMMANDS_PER_WINDOW = 80;

const ALLOWED_REMOTE_COMMANDS = new Set<string>([
  "PLAY",
  "PAUSE",
  "TOGGLE",
  "TOGGLE_PLAY",
  "NEXT",
  "PREV",
  "SEEK",
  "SET_VOLUME",
  "SET_SHUFFLE",
  "SET_REPEAT",
  "CYCLE_REPEAT",
  "PLAY_TRACK",
  "ADD_TO_QUEUE",
  "PLAY_NEXT",
]);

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
  return clean.length >= 8 && clean.length <= 24;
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
  private schemaReady = false;
  private emptySinceMs = 0;

  constructor(ctx: DurableObjectState, env: Env) {
    super(ctx, env);
    this.data = {
      pair_key: "",
      active_device_id: null,
      last_transfer_at_ms: 0,
      playback: defaultPlayback(),
    };

    ctx.blockConcurrencyWhile(async () => {
      const tableExists = this.ctx.storage.sql
        .exec<{ name: string }>(
          "SELECT name FROM sqlite_master WHERE type = 'table' AND name = 'connect_state'"
        )
        .toArray().length > 0;

      if (!tableExists) return;
      this.schemaReady = true;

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
    const requestedDeviceId =
      (url.searchParams.get("device_id") ?? "")
        .trim()
        .replace(/[^A-Za-z0-9_-]/g, "")
        .slice(0, 48) || `dev_${crypto.randomUUID().slice(0, 10)}`;
    const providedResumeToken = (url.searchParams.get("resume_token") ?? "").trim().slice(0, 128);
    const name = sanitizeDeviceName(url.searchParams.get("name"), platform);

    // Only supersede an active socket with the same device_id if the caller presents the
    // server-issued resume_token; otherwise allocate a fresh device_id to prevent spoofing.
    let deviceId = requestedDeviceId;
    let resumeToken: string | null = null;
    let superseded = false;
    for (const sock of this.ctx.getWebSockets()) {
      const att = this.readAttachment(sock);
      if (att && att.device_id === requestedDeviceId) {
        if (providedResumeToken.length > 0 && att.resume_token === providedResumeToken) {
          resumeToken = att.resume_token;
          superseded = true;
          try {
            sock.serializeAttachment(null);
            sock.close(1000, "Replaced by reconnected session");
          } catch {
            // Ignore already closing socket.
          }
        } else {
          deviceId = `dev_${crypto.randomUUID().slice(0, 10)}`;
        }
      }
    }

    if (!superseded && this.listDevices().length >= MAX_CONNECT_SOCKETS) {
      return Response.json({ error: "Too many connected devices" }, { status: 429 });
    }

    const pair = new WebSocketPair();
    const [client, server] = Object.values(pair);

    const finalResumeToken = resumeToken ?? crypto.randomUUID();
    const attachment: ConnectSocketAttachment = {
      device_id: deviceId,
      resume_token: finalResumeToken,
      name,
      platform,
      volume: 0.8,
      connected_at_ms: now,
      last_seen_ms: now,
      rate_window_start_ms: now,
      rate_count: 0,
    };
    this.ctx.acceptWebSocket(server);
    server.serializeAttachment(attachment);
    this.emptySinceMs = 0;

    // If persisted active device is no longer connected, clear stale pointer
    if (this.data.active_device_id && !this.findSocketByDeviceId(this.data.active_device_id)) {
      this.data.active_device_id = null;
      this.data.playback.is_playing = false;
    }

    this.persist(now);
    await this.ctx.storage.setAlarm(now + CONNECT_PRESENCE_TTL_MS);

    // Send private snapshot with resume_token + assigned device_id to the joining socket,
    // and broadcast normal CONNECT_STATE to other peers.
    this.sendJson(server, {
      ...this.buildConnectStateObject(now),
      self_device_id: deviceId,
      resume_token: finalResumeToken,
    });
    this.broadcastConnectState(now, server);
    return new Response(null, { status: 101, webSocket: client });
  }

  async webSocketMessage(ws: WebSocket, message: string | ArrayBuffer): Promise<void> {
    if (typeof message !== "string") return;
    if (new TextEncoder().encode(message).byteLength > MAX_WS_MESSAGE_BYTES) {
      this.sendJson(ws, { type: "ERROR", message: "Message too large" });
      return;
    }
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

    const type = typeof msg.type === "string" ? msg.type.toUpperCase() : "";

    if (type === "PING") {
      ws.serializeAttachment(sender);
      this.sendJson(ws, { type: "PONG", server_time_ms: now });
      return;
    }

    const winStart = sender.rate_window_start_ms ?? now;
    const inWindow = now - winStart < RATE_WINDOW_MS;
    const nextCount = inWindow ? (sender.rate_count ?? 0) + 1 : 1;
    sender.rate_window_start_ms = inWindow ? winStart : now;
    sender.rate_count = nextCount;
    ws.serializeAttachment(sender);
    if (nextCount > MAX_COMMANDS_PER_WINDOW) {
      this.sendJson(ws, { type: "ERROR", message: "Rate limit exceeded" });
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
      // 3) This device starts playing with explicit `force_claim`, or outside the handoff grace
      //    window while the other device is not playing.
      const shouldClaim =
        this.data.active_device_id === sender.device_id ||
        !curActiveSock ||
        (isPlaying && (forceClaim || (!inHandoffGrace && !this.data.playback.is_playing)));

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

      // During the handoff grace window, ignore initial buffering `is_playing: false` at pos 0,
      // while still honoring an explicit mid-track pause by the user.
      const reportedPos = sanitizePositionMs(pbRaw.position_ms) ?? 0;
      const effectivePlaying =
        inHandoffGrace &&
        sender.device_id === this.data.active_device_id &&
        this.data.playback.is_playing &&
        reportedPos === 0
          ? isPlaying || now - this.data.last_transfer_at_ms < 2_500
          : isPlaying;

      this.data.playback = {
        track: track ?? (pbRaw.track === null ? null : this.data.playback.track),
        queue,
        queue_index: queueIndex,
        is_playing: effectivePlaying,
        position_ms: reportedPos,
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
      // Include sender if active ownership just switched to it so its UI updates immediately.
      this.broadcastConnectState(now, prevActiveId !== sender.device_id ? undefined : ws);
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

      // Optional fallback playback snapshot carried by sender if hub didn't have a track yet
      let usedFallbackSnapshot = false;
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
          usedFallbackSnapshot = true;
        }
      }

      const estimatedPos = usedFallbackSnapshot
        ? this.data.playback.position_ms
        : this.estimatePositionMs(now);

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
      if (!ALLOWED_REMOTE_COMMANDS.has(command)) {
        this.sendJson(ws, { type: "ERROR", message: "Unsupported remote command" });
        return;
      }
      const rawPayload =
        msg.payload && typeof msg.payload === "object"
          ? (msg.payload as Record<string, unknown>)
          : {};
      const payload = this.sanitizeRemoteCommandPayload(command, rawPayload);
      if (!payload) {
        this.sendJson(ws, { type: "ERROR", message: "Invalid remote command payload" });
        return;
      }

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
        const vol = payload.volume as number;
        const targetAtt = this.readAttachment(targetSock);
        if (targetAtt) {
          targetAtt.volume = vol;
          targetSock.serializeAttachment(targetAtt);
          if (targetAtt.device_id === this.data.active_device_id) {
            this.data.playback.volume = vol;
            this.data.playback.updated_at_ms = now;
          }
        }
        this.persist(now);
        this.broadcastConnectState(now, ws);
      } else if (command === "SEEK") {
        this.data.playback.position_ms = payload.position_ms as number;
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
    const now = Date.now();
    const sockets = this.ctx.getWebSockets();
    if (sockets.length === 0) {
      if (this.emptySinceMs > 0 && this.emptySinceMs + CONNECT_EMPTY_TTL_MS > now) {
        await this.ctx.storage.setAlarm(this.emptySinceMs + CONNECT_EMPTY_TTL_MS);
        return;
      }
      if (this.schemaReady) {
        this.ctx.storage.sql.exec("DELETE FROM connect_state");
      }
      await this.ctx.storage.deleteAll();
      this.schemaReady = false;
      this.emptySinceMs = 0;
      this.data = {
        pair_key: "",
        active_device_id: null,
        last_transfer_at_ms: 0,
        playback: defaultPlayback(now),
      };
      return;
    }

    let nextDeadline = now + CONNECT_PRESENCE_TTL_MS;
    for (const sock of sockets) {
      const att = this.readAttachment(sock);
      if (!att) continue;
      const expires = (att.last_seen_ms ?? 0) + CONNECT_PRESENCE_TTL_MS;
      if (expires <= now) {
        try {
          sock.close(1000, "Presence timeout");
        } catch {
          // Ignore already closed socket.
        }
        await this.handleDisconnect(sock);
      } else {
        nextDeadline = Math.min(nextDeadline, expires);
      }
    }

    if (this.listDevices().length > 0) {
      await this.ctx.storage.setAlarm(nextDeadline);
    }
  }

  private sanitizeRemoteCommandPayload(
    command: string,
    raw: Record<string, unknown>
  ): Record<string, unknown> | null {
    switch (command) {
      case "PLAY":
      case "PAUSE":
      case "TOGGLE":
      case "TOGGLE_PLAY":
      case "NEXT":
      case "PREV":
      case "CYCLE_REPEAT":
        return {};
      case "SEEK": {
        const pos = sanitizePositionMs(raw.position_ms);
        return pos !== null ? { position_ms: pos } : null;
      }
      case "SET_VOLUME": {
        if (typeof raw.volume !== "number" || !Number.isFinite(raw.volume)) return null;
        return { volume: sanitizeVolume(raw.volume) };
      }
      case "SET_SHUFFLE": {
        const val =
          typeof raw.enabled === "boolean"
            ? raw.enabled
            : typeof raw.shuffle === "boolean"
              ? raw.shuffle
              : null;
        return val !== null ? { enabled: val, shuffle: val } : {};
      }
      case "SET_REPEAT":
        return raw.repeat !== undefined ? { repeat: sanitizeRepeat(raw.repeat) } : {};
      case "PLAY_TRACK": {
        const track = sanitizeTrack(raw.track);
        if (!track) return null;
        const out: Record<string, unknown> = { track };
        if (Array.isArray(raw.queue)) {
          out.queue = raw.queue
            .slice(0, MAX_CONNECT_QUEUE)
            .map((item) => sanitizeTrack(item))
            .filter((t): t is RoomTrack => t !== null);
        }
        if (typeof raw.position_ms === "number") {
          const pos = sanitizePositionMs(raw.position_ms);
          if (pos !== null) out.position_ms = pos;
        }
        return out;
      }
      case "ADD_TO_QUEUE":
      case "PLAY_NEXT": {
        const track = sanitizeTrack(raw.track);
        return track ? { track } : null;
      }
      default:
        return null;
    }
  }

  private async handleDisconnect(ws: WebSocket): Promise<void> {
    const leaving = this.readAttachment(ws);
    if (!leaving) return;
    try {
      ws.serializeAttachment(null);
    } catch {
      // Ignore already closed socket.
    }
    const now = Date.now();
    if (this.data.active_device_id === leaving.device_id) {
      this.data.playback.position_ms = this.estimatePositionMs(now);
      this.data.playback.is_playing = false;
      this.data.playback.updated_at_ms = now;
      this.data.active_device_id = null;
      this.persist(now);
    }

    const remaining = this.listDevices(ws);
    if (remaining.length === 0) {
      this.emptySinceMs = now;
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

  private buildConnectStateObject(now: number, excludeFromList?: WebSocket) {
    return {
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
    };
  }

  private broadcastConnectState(
    now: number,
    excludeBroadcast?: WebSocket,
    excludeFromList?: WebSocket
  ): void {
    const payload = JSON.stringify(this.buildConnectStateObject(now, excludeFromList));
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

  private ensureSchema(): void {
    if (this.schemaReady) return;
    this.ctx.storage.sql.exec(`
      CREATE TABLE IF NOT EXISTS connect_state (
        id INTEGER PRIMARY KEY CHECK (id = 1),
        data_json TEXT NOT NULL,
        updated_at_ms INTEGER NOT NULL
      )
    `);
    this.schemaReady = true;
  }

  private persist(now: number): void {
    this.ensureSchema();
    this.ctx.storage.sql.exec(
      "INSERT OR REPLACE INTO connect_state (id, data_json, updated_at_ms) VALUES (1, ?, ?)",
      JSON.stringify(this.data),
      now
    );
  }
}
