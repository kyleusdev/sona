import { DurableObject } from "cloudflare:workers";

import type { ConnectHub } from "./connect";
import {
  createEnvelope,
  type MemberStatus,
  type RoomMember,
  type RoomTrack,
  type ServerEventType,
} from "./protocol";
import {
  buildRoomStateSnapshot,
  bumpRevision,
  computeEstimatedPositionMs,
  createInitialRoomData,
  type PersistedRoomData,
} from "./synchronization";
import {
  canControlPlayback,
  canModifyQueue,
  MAX_CHAT_HISTORY,
  MAX_QUEUE_LENGTH,
  MAX_WS_MESSAGE_BYTES,
  normalizeRoomCode,
  parseClientEnvelope,
  sanitizeAvatarColor,
  sanitizeAvatarUrl,
  sanitizeBoolParam,
  sanitizeChatText,
  sanitizeClientId,
  sanitizeDisplayName,
  sanitizeIndex,
  sanitizeMemberStatus,
  sanitizePositionMs,
  sanitizeReactionEmoji,
  sanitizeRoomName,
  sanitizeRttMs,
  sanitizeTrack,
} from "./validation";

export interface Env {
  LISTENING_ROOM: DurableObjectNamespace<ListeningRoom>;
  CONNECT_HUB: DurableObjectNamespace<ConnectHub>;
}

interface SocketAttachment {
  id: string;
  client_id?: string | null;
  resume_token: string;
  name: string;
  last_seen_ms: number;
  joined_at_ms: number;
  listening_to?: string | null;
  status?: MemberStatus;
  rtt_ms?: number | null;
  avatar_color?: string | null;
  avatar_url?: string | null;
  last_reaction_ms?: number;
  rate_window_start_ms?: number;
  rate_count?: number;
}

const LEGACY_STORAGE_KEY_ROOM = "room:data:v1";
/// Automatically expire and clean up empty rooms after 30 minutes of inactivity.
const EMPTY_ROOM_TTL_MS = 30 * 60 * 1000;
/// Evict stale zombie sockets after ~3.5 missed desktop heartbeats (7s interval + jitter).
const PRESENCE_TTL_MS = 25_000;
/// Mild per-socket cooldown between reactions to prevent spam floods.
const REACTION_COOLDOWN_MS = 450;
/// Maximum concurrent WebSocket clients in a single room.
const MAX_ROOM_SOCKETS = 50;
/// Sliding rate-limit window for non-PING commands per socket.
const RATE_WINDOW_MS = 10_000;
const MAX_COMMANDS_PER_WINDOW = 80;

/**
 * Durable Object managing a single Sona Listening Room via Cloudflare's
 * Hibernation WebSocket API + synchronous SQLite persistence.
 *
 * Every mutation persists atomically via synchronous SQLite (`< 1 ms`, zero async
 * interleaving races) and broadcasts deltas immediately with authoritative server timestamps.
 */
export class ListeningRoom extends DurableObject<Env> {
  private data: PersistedRoomData;
  private schemaReady = false;

  constructor(ctx: DurableObjectState, env: Env) {
    super(ctx, env);
    this.data = createInitialRoomData("");

    ctx.blockConcurrencyWhile(async () => {
      // Do not create SQLite tables in constructor so read-only /info probes on
      // nonexistent room codes never allocate persistent SQLite storage.
      const tableExists = this.ctx.storage.sql
        .exec<{ name: string }>(
          "SELECT name FROM sqlite_master WHERE type = 'table' AND name = 'room_state'"
        )
        .toArray().length > 0;

      if (tableExists) {
        this.schemaReady = true;
        const row = this.ctx.storage.sql
          .exec<{ data_json: string }>("SELECT data_json FROM room_state WHERE id = 1")
          .toArray()[0];

        if (row) {
          try {
            const parsed = JSON.parse(row.data_json) as PersistedRoomData;
            this.hydratePersistedData(parsed);
            return;
          } catch {
            // Fall through to legacy KV / fresh initialization if corrupted.
          }
        }
      }

      // Seamless one-time migration from legacy KV storage if an existing room wakes up.
      const legacy = await this.ctx.storage.get<PersistedRoomData>(LEGACY_STORAGE_KEY_ROOM);
      if (legacy) {
        this.hydratePersistedData(legacy);
        this.persistSync();
        await this.ctx.storage.delete(LEGACY_STORAGE_KEY_ROOM);
      }
    });
  }

  private hydratePersistedData(saved: PersistedRoomData): void {
    this.data = saved;
    this.data.room_name ??= null;
    this.data.queue_revision ??= 0;
    this.data.chat_history ??= [];
    for (const item of this.data.queue) {
      if (!item.item_id) {
        item.item_id = crypto.randomUUID();
      }
    }
  }

  async fetch(request: Request): Promise<Response> {
    const url = new URL(request.url);

    // Lightweight HTTP room preview / metadata endpoint: GET /info
    if (request.method === "GET" && url.pathname.endsWith("/info")) {
      const now = Date.now();
      const members = this.listMembers();
      const exists = this.data.room_code.length > 0 && (members.length > 0 || this.data.playback.current_track !== null);
      return Response.json({
        exists,
        room_code: this.data.room_code || null,
        room_name: this.data.room_name,
        member_count: members.length,
        current_track: this.data.playback.current_track,
        is_playing: this.data.playback.is_playing,
        server_time_ms: now,
      });
    }

    const upgradeHeader = request.headers.get("Upgrade");
    if (!upgradeHeader || upgradeHeader.toLowerCase() !== "websocket") {
      return new Response("Expected WebSocket upgrade", { status: 426 });
    }

    const now = Date.now();
    const segments = url.pathname.split("/").filter(Boolean);
    const roomCode = normalizeRoomCode(segments[1] ?? "ROOM");
    const displayName = sanitizeDisplayName(url.searchParams.get("name"));
    const clientId = sanitizeClientId(url.searchParams.get("client_id"));
    const providedResumeToken = (url.searchParams.get("resume_token") ?? "").trim().slice(0, 128);
    const requestedRoomName = sanitizeRoomName(url.searchParams.get("room_name"));
    const requestedCollab = sanitizeBoolParam(url.searchParams.get("collaborative"));
    const requestedGuestQueue = sanitizeBoolParam(url.searchParams.get("allow_guest_queue"));
    const avatarColor = sanitizeAvatarColor(url.searchParams.get("avatar_color"));
    const avatarUrl = sanitizeAvatarUrl(url.searchParams.get("avatar_url"));

    if (!this.data.room_code) {
      this.data.room_code = roomCode;
    }

    // Seamless zero-ghost reconnect: only supersede an existing active socket with matching
    // `client_id` when the caller proves ownership via its server-issued `resume_token`.
    let existingMemberId: string | null = null;
    let existingJoinedAt: number | null = null;
    let existingResumeToken: string | null = null;
    let supersededSocket = false;
    let clientIdConflict = false;
    if (clientId) {
      for (const sock of this.ctx.getWebSockets()) {
        const att = this.getAttachment(sock);
        if (att && att.client_id === clientId) {
          if (providedResumeToken.length > 0 && att.resume_token === providedResumeToken) {
            existingMemberId = att.id;
            existingJoinedAt = att.joined_at_ms;
            existingResumeToken = att.resume_token;
            supersededSocket = true;
            sock.serializeAttachment(null);
            try {
              sock.close(1000, "Superseded by reconnect");
            } catch {
              // Already closed.
            }
          } else {
            clientIdConflict = true;
          }
        }
      }
    }

    if (!supersededSocket && this.listMembers().length >= MAX_ROOM_SOCKETS) {
      return Response.json({ error: "Room is full" }, { status: 429 });
    }

    const pair = new WebSocketPair();
    const [client, server] = Object.values(pair);

    const memberId = existingMemberId ?? crypto.randomUUID();
    const resumeToken = existingResumeToken ?? crypto.randomUUID();
    const attachment: SocketAttachment = {
      id: memberId,
      client_id: clientIdConflict ? null : clientId,
      resume_token: resumeToken,
      name: displayName,
      last_seen_ms: now,
      joined_at_ms: existingJoinedAt ?? now,
      status: this.data.playback.current_track ? "buffering" : "idle",
      listening_to: null,
      rtt_ms: null,
      avatar_color: avatarColor,
      avatar_url: avatarUrl,
      rate_window_start_ms: now,
      rate_count: 0,
    };

    this.ctx.acceptWebSocket(server);
    server.serializeAttachment(attachment);

    const existingOtherCount = this.listMembers(server).length;
    const isFirstJoin = existingOtherCount === 0;

    // Assign host if room has no connected host (or preserve host on authenticated reconnect).
    const previousHost = this.data.host_id;
    if (!this.data.host_id || !this.hasConnectedMember(this.data.host_id)) {
      this.data.host_id = memberId;
    }

    // Apply initial creator room name & guest permissions once on initial room creation,
    // never overwriting later UPDATE_SETTINGS changes on solo host reconnect.
    if (isFirstJoin && !supersededSocket && !this.data.settings_initialized && this.data.host_id === memberId) {
      if (requestedRoomName !== null && !this.data.room_name) {
        this.data.room_name = requestedRoomName;
      }
      if (requestedCollab !== null) {
        this.data.settings.collaborative = requestedCollab;
      }
      if (requestedGuestQueue !== null) {
        this.data.settings.allow_guest_queue = requestedGuestQueue;
      }
      this.data.settings_initialized = true;
    }

    this.data.last_active_ms = now;
    this.persistSync();

    if (isFirstJoin) {
      await this.ctx.storage.setAlarm(now + PRESENCE_TTL_MS);
    }

    const members = this.listMembers();
    const state = buildRoomStateSnapshot(this.data, members, now);
    const joinedMember: RoomMember = this.attachmentToMember(attachment);

    // Send complete authoritative room snapshot + private resume_token in a single frame!
    this.send(
      server,
      "ROOM_JOINED",
      {
        room_code: this.data.room_code,
        member_id: memberId,
        resume_token: resumeToken,
        is_host: joinedMember.is_host,
        server_time_ms: now,
        state,
      },
      now
    );

    if (!supersededSocket) {
      this.broadcast("PARTICIPANT_JOINED", { member: joinedMember }, server, now);
    }
    this.broadcast("PARTICIPANT_LIST", { members }, server, now);

    if (previousHost !== this.data.host_id) {
      this.broadcast(
        "HOST_CHANGED",
        {
          host_id: this.data.host_id,
          host_name: joinedMember.name,
        },
        undefined,
        now
      );
    }

    return new Response(null, { status: 101, webSocket: client });
  }

  async webSocketMessage(ws: WebSocket, message: string | ArrayBuffer): Promise<void> {
    const byteLen =
      typeof message === "string"
        ? new TextEncoder().encode(message).byteLength
        : message.byteLength;
    if (byteLen > MAX_WS_MESSAGE_BYTES) {
      this.sendError(ws, "PAYLOAD_TOO_LARGE", "WebSocket message exceeds maximum allowed size.");
      return;
    }

    const raw = typeof message === "string" ? message : new TextDecoder().decode(message);
    const parsed = parseClientEnvelope(raw);
    if (!parsed.ok) {
      this.sendError(ws, parsed.code, parsed.message);
      return;
    }

    const sender = this.getAttachment(ws);
    if (!sender) {
      this.sendError(ws, "UNIDENTIFIED_SESSION", "Unidentified room session.");
      return;
    }

    const { type, payload } = parsed.envelope;
    const now = Date.now();

    // Refresh presence timestamp on EVERY client command (not only PING) so active users never expire.
    let updatedSender: SocketAttachment = { ...sender, last_seen_ms: now };

    if (type !== "PING") {
      const winStart = sender.rate_window_start_ms ?? now;
      const inWindow = now - winStart < RATE_WINDOW_MS;
      const nextCount = inWindow ? (sender.rate_count ?? 0) + 1 : 1;
      updatedSender = {
        ...updatedSender,
        rate_window_start_ms: inWindow ? winStart : now,
        rate_count: nextCount,
      };
      if (nextCount > MAX_COMMANDS_PER_WINDOW) {
        ws.serializeAttachment(updatedSender);
        this.sendError(ws, "RATE_LIMITED", "Too many commands; please slow down.");
        return;
      }
    }

    switch (type) {
      case "PING": {
        const reportedRtt = sanitizeRttMs(payload.last_rtt_ms);
        const rttChanged = reportedRtt !== null && reportedRtt !== sender.rtt_ms;
        if (reportedRtt !== null) {
          updatedSender = { ...updatedSender, rtt_ms: reportedRtt };
        }
        ws.serializeAttachment(updatedSender);
        const clientTs =
          typeof payload.client_ts === "number" && Number.isFinite(payload.client_ts)
            ? payload.client_ts
            : now;
        this.send(ws, "PONG", { client_ts: clientTs, server_ts: now }, now);
        if (rttChanged) {
          this.broadcast("PARTICIPANT_LIST", { members: this.listMembers() }, undefined, now);
        }
        return;
      }

      case "SYNC_REQUEST": {
        ws.serializeAttachment(updatedSender);
        const state = buildRoomStateSnapshot(this.data, this.listMembers(), now);
        this.send(ws, "ROOM_STATE", { state }, now);
        return;
      }

      case "JOIN_ROOM": {
        const nextName = sanitizeDisplayName(
          typeof payload.name === "string" ? payload.name : sender.name
        );
        const nextColor =
          payload.avatar_color !== undefined
            ? sanitizeAvatarColor(payload.avatar_color)
            : sender.avatar_color;
        const nextUrl =
          payload.avatar_url !== undefined
            ? sanitizeAvatarUrl(payload.avatar_url)
            : sender.avatar_url;
        ws.serializeAttachment({
          ...updatedSender,
          name: nextName,
          avatar_color: nextColor,
          avatar_url: nextUrl,
        });
        this.broadcast("PARTICIPANT_LIST", { members: this.listMembers() }, undefined, now);
        return;
      }

      case "LEAVE_ROOM": {
        await this.handleDisconnect(ws);
        return;
      }

      case "LISTENING_STATUS": {
        const currentVid = this.data.playback.current_track?.video_id ?? null;
        const listening_to =
          typeof payload.video_id === "string" && currentVid && payload.video_id === currentVid
            ? payload.video_id
            : null;
        const explicitStatus = sanitizeMemberStatus(payload.status);
        const status: MemberStatus =
          explicitStatus ?? (listening_to ? "playing" : currentVid ? "paused" : "idle");

        const changed = listening_to !== sender.listening_to || status !== sender.status;
        ws.serializeAttachment({ ...updatedSender, listening_to, status });
        if (changed) {
          this.broadcast("PARTICIPANT_LIST", { members: this.listMembers() }, undefined, now);
        }
        return;
      }

      case "CLOSE_ROOM": {
        if (this.data.host_id !== sender.id) {
          ws.serializeAttachment(updatedSender);
          this.sendError(ws, "FORBIDDEN", "Only the room host can close the room.");
          return;
        }
        this.broadcast("ROOM_CLOSED", { reason: "Room was closed by the host." }, undefined, now);
        for (const sock of this.ctx.getWebSockets()) {
          sock.serializeAttachment(null);
          try {
            sock.close(1000, "Room closed by host");
          } catch {
            // Ignore already-closed sockets.
          }
        }
        if (this.schemaReady) {
          this.ctx.storage.sql.exec("DELETE FROM room_state");
        }
        await this.ctx.storage.deleteAll();
        this.schemaReady = false;
        this.data = createInitialRoomData("");
        return;
      }

      case "CHAT_SEND": {
        ws.serializeAttachment(updatedSender);
        const text = sanitizeChatText(payload.text);
        if (!text) return;
        const entry = { sender: sender.name, sender_id: sender.id, text, ts: now };
        this.data.chat_history.push(entry);
        if (this.data.chat_history.length > MAX_CHAT_HISTORY) {
          this.data.chat_history.splice(0, this.data.chat_history.length - MAX_CHAT_HISTORY);
        }
        this.data.last_active_ms = now;
        this.persistSync();
        this.broadcast("CHAT_MESSAGE", entry, undefined, now);
        return;
      }

      case "REACTION": {
        const emoji = sanitizeReactionEmoji(payload.emoji);
        if (!emoji) {
          ws.serializeAttachment(updatedSender);
          return;
        }
        if (sender.last_reaction_ms && now - sender.last_reaction_ms < REACTION_COOLDOWN_MS) {
          ws.serializeAttachment(updatedSender);
          return;
        }
        ws.serializeAttachment({ ...updatedSender, last_reaction_ms: now });
        this.broadcast(
          "REACTION",
          {
            id: crypto.randomUUID(),
            sender_id: sender.id,
            sender_name: sender.name,
            emoji,
            ts: now,
          },
          undefined,
          now
        );
        return;
      }

      case "REQUEST_HOST": {
        ws.serializeAttachment(updatedSender);
        if (!this.data.host_id || !this.hasConnectedMember(this.data.host_id)) {
          this.data.host_id = sender.id;
          this.data.last_active_ms = now;
          this.persistSync();
          this.broadcast(
            "HOST_CHANGED",
            { host_id: sender.id, host_name: sender.name },
            undefined,
            now
          );
          this.broadcast("PARTICIPANT_LIST", { members: this.listMembers() }, undefined, now);
        } else if (this.data.host_id !== sender.id) {
          this.sendError(ws, "HOST_EXISTS", "The room already has an active host.");
        }
        return;
      }

      case "TRANSFER_HOST": {
        ws.serializeAttachment(updatedSender);
        if (this.data.host_id !== sender.id) {
          this.sendError(ws, "FORBIDDEN", "Only the room host can transfer host privileges.");
          return;
        }
        const targetId =
          typeof payload.target_member_id === "string" ? payload.target_member_id.trim() : "";
        const target = this.listMembers().find((m) => m.id === targetId);
        if (!target) {
          this.sendError(ws, "NOT_FOUND", "Target participant is not connected.");
          return;
        }
        this.data.host_id = target.id;
        this.data.last_active_ms = now;
        this.persistSync();
        this.broadcast(
          "HOST_CHANGED",
          { host_id: target.id, host_name: target.name },
          undefined,
          now
        );
        this.broadcast("PARTICIPANT_LIST", { members: this.listMembers() }, undefined, now);
        return;
      }

      case "UPDATE_SETTINGS": {
        ws.serializeAttachment(updatedSender);
        if (this.data.host_id !== sender.id) {
          this.sendError(ws, "FORBIDDEN", "Only the room host can change room settings.");
          return;
        }
        if (typeof payload.collaborative === "boolean") {
          this.data.settings.collaborative = payload.collaborative;
        }
        if (typeof payload.allow_guest_queue === "boolean") {
          this.data.settings.allow_guest_queue = payload.allow_guest_queue;
        }
        if (typeof payload.room_name === "string") {
          this.data.room_name = sanitizeRoomName(payload.room_name);
        } else if (payload.clear_room_name === true) {
          this.data.room_name = null;
        }
        this.data.settings_initialized = true;
        this.data.last_active_ms = now;
        this.persistSync();
        this.broadcastState(now);
        return;
      }

      case "PLAY": {
        ws.serializeAttachment(updatedSender);
        if (!canControlPlayback(this.data.host_id, sender.id, this.data.settings)) {
          this.sendError(ws, "FORBIDDEN", "Playback controls are locked to the room host.");
          return;
        }
        const pos =
          sanitizePositionMs(payload.position_ms) ??
          computeEstimatedPositionMs(this.data.playback, now);
        this.data.playback.is_playing = true;
        this.data.playback.position_ms = pos;
        bumpRevision(this.data, now);
        this.persistSync();
        this.broadcast("PLAYBACK_STATE", { playback: this.data.playback }, undefined, now);
        return;
      }

      case "PAUSE": {
        ws.serializeAttachment(updatedSender);
        if (!canControlPlayback(this.data.host_id, sender.id, this.data.settings)) {
          this.sendError(ws, "FORBIDDEN", "Playback controls are locked to the room host.");
          return;
        }
        const pos =
          sanitizePositionMs(payload.position_ms) ??
          computeEstimatedPositionMs(this.data.playback, now);
        this.data.playback.is_playing = false;
        this.data.playback.position_ms = pos;
        bumpRevision(this.data, now);
        this.persistSync();
        this.broadcast("PLAYBACK_STATE", { playback: this.data.playback }, undefined, now);
        return;
      }

      case "SEEK": {
        ws.serializeAttachment(updatedSender);
        if (!canControlPlayback(this.data.host_id, sender.id, this.data.settings)) {
          this.sendError(ws, "FORBIDDEN", "Playback controls are locked to the room host.");
          return;
        }
        const pos = sanitizePositionMs(payload.position_ms);
        if (pos === null) {
          this.sendError(ws, "INVALID_PAYLOAD", "Invalid seek position_ms.");
          return;
        }
        this.data.playback.position_ms = pos;
        bumpRevision(this.data, now);
        this.persistSync();
        this.broadcast("PLAYBACK_SYNC", { playback: this.data.playback }, undefined, now);
        return;
      }

      case "TRACK_CHANGED": {
        ws.serializeAttachment(updatedSender);
        if (!canControlPlayback(this.data.host_id, sender.id, this.data.settings)) {
          this.sendError(ws, "FORBIDDEN", "Playback controls are locked to the room host.");
          return;
        }
        const track = sanitizeTrack(payload.track);
        if (!track) {
          this.sendError(ws, "INVALID_PAYLOAD", "Invalid track payload.");
          return;
        }
        this.applyTrackSwitch(
          track,
          sanitizePositionMs(payload.position_ms) ?? 0,
          typeof payload.is_playing === "boolean" ? payload.is_playing : true,
          now
        );
        this.persistSync();
        this.broadcast("PLAYBACK_STATE", { playback: this.data.playback }, undefined, now);
        this.broadcast("PARTICIPANT_LIST", { members: this.listMembers() }, undefined, now);
        return;
      }

      case "QUEUE_ADVANCE": {
        ws.serializeAttachment(updatedSender);
        if (!canControlPlayback(this.data.host_id, sender.id, this.data.settings)) {
          this.sendError(ws, "FORBIDDEN", "Playback controls are locked to the room host.");
          return;
        }
        if (payload.revision !== this.data.playback.revision || !this.data.queue.length) {
          this.send(
            ws,
            "ROOM_STATE",
            { state: buildRoomStateSnapshot(this.data, this.listMembers(), now) },
            now
          );
          return;
        }
        // Accept advance if queue_revision matches OR head item_id/video_id still matches
        // (so a guest appending to the tail of the queue never blocks natural track advance!).
        const expectedHeadId =
          typeof payload.expected_item_id === "string" ? payload.expected_item_id : null;
        const head = this.data.queue[0];
        const headMatches =
          payload.queue_revision === this.data.queue_revision ||
          (expectedHeadId !== null &&
            (head.item_id === expectedHeadId || head.video_id === expectedHeadId));
        if (!headMatches) {
          this.send(
            ws,
            "ROOM_STATE",
            { state: buildRoomStateSnapshot(this.data, this.listMembers(), now) },
            now
          );
          return;
        }
        const nextTrack = this.data.queue.shift()!;
        this.applyTrackSwitch(nextTrack, 0, true, now);
        this.data.queue_revision++;
        this.persistSync();
        this.broadcast("PLAYBACK_STATE", { playback: this.data.playback }, undefined, now);
        this.broadcastQueue(now);
        this.broadcast("PARTICIPANT_LIST", { members: this.listMembers() }, undefined, now);
        return;
      }

      case "QUEUE_PLAY_NOW": {
        ws.serializeAttachment(updatedSender);
        if (!canControlPlayback(this.data.host_id, sender.id, this.data.settings)) {
          this.sendError(ws, "FORBIDDEN", "Playback controls are locked to the room host.");
          return;
        }
        const idx = this.resolveQueueIndex(payload.item_id, payload.index);
        if (idx === null) {
          this.send(ws, "QUEUE_UPDATE", {
            queue: this.data.queue,
            queue_revision: this.data.queue_revision,
          });
          return;
        }
        const [selected] = this.data.queue.splice(idx, 1);
        this.applyTrackSwitch(selected, 0, true, now);
        this.data.queue_revision++;
        this.persistSync();
        this.broadcast("PLAYBACK_STATE", { playback: this.data.playback }, undefined, now);
        this.broadcastQueue(now);
        this.broadcast("PARTICIPANT_LIST", { members: this.listMembers() }, undefined, now);
        return;
      }

      case "QUEUE_ADD": {
        ws.serializeAttachment(updatedSender);
        if (!canModifyQueue(this.data.host_id, sender.id, this.data.settings)) {
          this.sendError(ws, "FORBIDDEN", "Queue modification is restricted by the host.");
          return;
        }
        const track = sanitizeTrack(payload.track);
        if (!track) {
          this.sendError(ws, "INVALID_PAYLOAD", "Invalid track payload.");
          return;
        }
        if (this.data.queue.length >= MAX_QUEUE_LENGTH) {
          this.sendError(ws, "QUEUE_FULL", `Room queue limit reached (${MAX_QUEUE_LENGTH} tracks).`);
          return;
        }
        this.data.queue.push(this.stampQueueItem(track, sender));
        this.data.queue_revision++;
        this.data.last_active_ms = now;
        this.persistSync();
        this.broadcastQueue(now);
        return;
      }

      case "QUEUE_PLAY_NEXT": {
        ws.serializeAttachment(updatedSender);
        if (!canModifyQueue(this.data.host_id, sender.id, this.data.settings)) {
          this.sendError(ws, "FORBIDDEN", "Queue modification is restricted by the host.");
          return;
        }
        const track = sanitizeTrack(payload.track);
        if (!track) {
          this.sendError(ws, "INVALID_PAYLOAD", "Invalid track payload.");
          return;
        }
        if (this.data.queue.length >= MAX_QUEUE_LENGTH) {
          this.sendError(ws, "QUEUE_FULL", `Room queue limit reached (${MAX_QUEUE_LENGTH} tracks).`);
          return;
        }
        this.data.queue.unshift(this.stampQueueItem(track, sender));
        this.data.queue_revision++;
        this.data.last_active_ms = now;
        this.persistSync();
        this.broadcastQueue(now);
        return;
      }

      case "QUEUE_REMOVE": {
        ws.serializeAttachment(updatedSender);
        if (!canModifyQueue(this.data.host_id, sender.id, this.data.settings)) {
          this.sendError(ws, "FORBIDDEN", "Queue modification is restricted by the host.");
          return;
        }
        const idx = this.resolveQueueIndex(payload.item_id, payload.index);
        if (idx === null) {
          // Item was already removed concurrently — converge quietly without error toast!
          this.send(ws, "QUEUE_UPDATE", {
            queue: this.data.queue,
            queue_revision: this.data.queue_revision,
          });
          return;
        }
        this.data.queue.splice(idx, 1);
        this.data.queue_revision++;
        this.data.last_active_ms = now;
        this.persistSync();
        this.broadcastQueue(now);
        return;
      }

      case "QUEUE_MOVE": {
        ws.serializeAttachment(updatedSender);
        if (!canModifyQueue(this.data.host_id, sender.id, this.data.settings)) {
          this.sendError(ws, "FORBIDDEN", "Queue modification is restricted by the host.");
          return;
        }
        const fromIdx = this.resolveQueueIndex(payload.item_id, payload.from);
        const rawTo = sanitizeIndex(payload.to);
        if (fromIdx === null || rawTo === null || this.data.queue.length === 0) {
          this.send(ws, "QUEUE_UPDATE", {
            queue: this.data.queue,
            queue_revision: this.data.queue_revision,
          });
          return;
        }
        const toIdx = Math.min(rawTo, this.data.queue.length - 1);
        if (fromIdx === toIdx) return;
        const [item] = this.data.queue.splice(fromIdx, 1);
        this.data.queue.splice(toIdx, 0, item);
        this.data.queue_revision++;
        this.data.last_active_ms = now;
        this.persistSync();
        this.broadcastQueue(now);
        return;
      }

      case "QUEUE_CLEAR": {
        ws.serializeAttachment(updatedSender);
        if (!canModifyQueue(this.data.host_id, sender.id, this.data.settings)) {
          this.sendError(ws, "FORBIDDEN", "Queue modification is restricted by the host.");
          return;
        }
        if (this.data.queue.length === 0) return;
        this.data.queue = [];
        this.data.queue_revision++;
        this.data.last_active_ms = now;
        this.persistSync();
        this.broadcastQueue(now);
        return;
      }

      case "QUEUE_CHANGED": {
        ws.serializeAttachment(updatedSender);
        if (!canModifyQueue(this.data.host_id, sender.id, this.data.settings)) {
          this.sendError(ws, "FORBIDDEN", "Queue modification is restricted by the host.");
          return;
        }
        if (
          payload.base_revision !== undefined &&
          payload.base_revision !== this.data.queue_revision
        ) {
          this.sendError(ws, "QUEUE_CONFLICT", "Queue has changed. Please retry.");
          this.send(ws, "QUEUE_UPDATE", {
            queue: this.data.queue,
            queue_revision: this.data.queue_revision,
          });
          return;
        }
        if (!Array.isArray(payload.queue) || payload.queue.length > MAX_QUEUE_LENGTH) {
          this.sendError(ws, "INVALID_PAYLOAD", "Invalid queue.");
          return;
        }
        const sanitized = payload.queue.map(sanitizeTrack);
        if (!sanitized.every((t): t is RoomTrack => t !== null)) {
          this.sendError(ws, "INVALID_PAYLOAD", "Invalid track in queue.");
          return;
        }
        const existingById = new Map<string, RoomTrack>();
        for (const item of this.data.queue) {
          if (item.item_id) existingById.set(item.item_id, item);
        }
        const seenIds = new Set<string>();
        this.data.queue = sanitized.map((t) => {
          if (t.item_id && !seenIds.has(t.item_id)) {
            const existing = existingById.get(t.item_id);
            if (existing) {
              seenIds.add(t.item_id);
              return {
                ...t,
                item_id: existing.item_id,
                added_by_id: existing.added_by_id,
                added_by_name: existing.added_by_name,
              };
            }
          }
          return this.stampQueueItem(t, sender);
        });
        this.data.queue_revision++;
        this.data.last_active_ms = now;
        this.persistSync();
        this.broadcastQueue(now);
        return;
      }

      case "CREATE_ROOM": {
        ws.serializeAttachment(updatedSender);
        this.send(ws, "ROOM_CREATED", { room_code: this.data.room_code }, now);
        return;
      }
    }
  }

  async webSocketClose(ws: WebSocket): Promise<void> {
    await this.handleDisconnect(ws);
  }

  async webSocketError(ws: WebSocket): Promise<void> {
    await this.handleDisconnect(ws);
  }

  /**
   * Durable Object alarm:
   * - Evicts zombie sockets that missed heartbeats past `PRESENCE_TTL_MS`.
   * - Cleans up storage for rooms that have been empty past `EMPTY_ROOM_TTL_MS`.
   */
  async alarm(): Promise<void> {
    const now = Date.now();
    if (!this.listMembers().length) {
      if (this.data.last_active_ms + EMPTY_ROOM_TTL_MS > now) {
        await this.ctx.storage.setAlarm(this.data.last_active_ms + EMPTY_ROOM_TTL_MS);
        return;
      }
      if (this.schemaReady) {
        this.ctx.storage.sql.exec("DELETE FROM room_state");
      }
      await this.ctx.storage.deleteAll();
      this.schemaReady = false;
      this.data = createInitialRoomData("");
      console.log(JSON.stringify({ event: "room_expired_cleanup" }));
      return;
    }

    let deadline = now + PRESENCE_TTL_MS;
    for (const ws of this.ctx.getWebSockets()) {
      const member = this.getAttachment(ws);
      if (!member) continue;
      const expires = (member.last_seen_ms ?? 0) + PRESENCE_TTL_MS;
      if (expires <= now) {
        await this.handleDisconnect(ws);
      } else {
        deadline = Math.min(deadline, expires);
      }
    }
    if (this.listMembers().length) {
      await this.ctx.storage.setAlarm(deadline);
    }
  }

  private stampQueueItem(track: RoomTrack, sender: SocketAttachment): RoomTrack {
    return {
      ...track,
      item_id: crypto.randomUUID(),
      added_by_id: sender.id,
      added_by_name: sender.name,
    };
  }

  private resolveQueueIndex(itemIdRaw: unknown, indexRaw: unknown): number | null {
    if (typeof itemIdRaw === "string" && itemIdRaw.trim().length > 0) {
      const needle = itemIdRaw.trim();
      const found = this.data.queue.findIndex((t) => t.item_id === needle);
      if (found >= 0) return found;
      // If caller passed a specific item_id that no longer exists, don't mistakenly remove wrong index!
      return null;
    }
    const idx = sanitizeIndex(indexRaw);
    if (idx !== null && idx < this.data.queue.length) {
      return idx;
    }
    return null;
  }

  private applyTrackSwitch(
    track: RoomTrack,
    positionMs: number,
    isPlaying: boolean,
    now: number
  ): void {
    const prevVid = this.data.playback.current_track?.video_id ?? null;
    this.data.playback.current_track = track;
    this.data.playback.is_playing = isPlaying;
    this.data.playback.position_ms = positionMs;
    bumpRevision(this.data, now);

    // Clear stale `listening_to` flags on track switch so participants show buffering until confirmed.
    if (prevVid !== track.video_id) {
      for (const sock of this.ctx.getWebSockets()) {
        const att = this.getAttachment(sock);
        if (!att) continue;
        if (att.listening_to !== track.video_id) {
          sock.serializeAttachment({
            ...att,
            listening_to: null,
            status: isPlaying ? "buffering" : "paused",
          });
        }
      }
    }
  }

  private async handleDisconnect(ws: WebSocket): Promise<void> {
    const leaving = this.getAttachment(ws);
    if (!leaving) return;
    ws.serializeAttachment(null);
    try {
      ws.close(1000, "Leaving room");
    } catch {
      // Already closed.
    }

    const now = Date.now();
    const remaining = this.listMembers(ws);
    let hostChanged = false;

    if (this.data.host_id === leaving.id) {
      this.data.host_id = remaining.length > 0 ? remaining[0].id : null;
      hostChanged = true;
    }

    if (remaining.length === 0) {
      // Pause playback when empty and schedule automatic cleanup alarm.
      this.data.playback.position_ms = computeEstimatedPositionMs(this.data.playback, now);
      this.data.playback.is_playing = false;
      bumpRevision(this.data, now);
      this.persistSync();
      await this.ctx.storage.setAlarm(now + EMPTY_ROOM_TTL_MS);
    } else {
      this.data.last_active_ms = now;
      this.persistSync();
    }

    this.broadcast("PARTICIPANT_LEFT", { member_id: leaving.id, name: leaving.name }, ws, now);
    this.broadcast("PARTICIPANT_LIST", { members: remaining }, ws, now);
    if (hostChanged) {
      const nextHost = remaining.find((m) => m.id === this.data.host_id);
      this.broadcast(
        "HOST_CHANGED",
        {
          host_id: this.data.host_id,
          host_name: nextHost?.name ?? null,
        },
        ws,
        now
      );
    }
  }

  private getAttachment(ws: WebSocket): SocketAttachment | null {
    const raw = ws.deserializeAttachment() as SocketAttachment | null;
    if (raw && typeof raw.id === "string" && typeof raw.name === "string") {
      return raw;
    }
    return null;
  }

  private hasConnectedMember(memberId: string): boolean {
    return this.ctx.getWebSockets().some((sock) => this.getAttachment(sock)?.id === memberId);
  }

  private attachmentToMember(att: SocketAttachment): RoomMember {
    return {
      id: att.id,
      name: att.name,
      is_host: att.id === this.data.host_id,
      listening_to: att.listening_to ?? null,
      status: att.status ?? "idle",
      rtt_ms: att.rtt_ms ?? null,
      avatar_color: att.avatar_color ?? null,
      avatar_url: att.avatar_url ?? null,
      joined_at_ms: att.joined_at_ms,
    };
  }

  private listMembers(exclude?: WebSocket): RoomMember[] {
    const members: RoomMember[] = [];
    for (const sock of this.ctx.getWebSockets()) {
      if (exclude && sock === exclude) continue;
      const att = this.getAttachment(sock);
      if (!att) continue;
      members.push(this.attachmentToMember(att));
    }
    return members;
  }

  private broadcastQueue(now = Date.now()): void {
    this.broadcast(
      "QUEUE_UPDATE",
      { queue: this.data.queue, queue_revision: this.data.queue_revision },
      undefined,
      now
    );
  }

  private broadcastState(now = Date.now(), exclude?: WebSocket): void {
    const state = buildRoomStateSnapshot(this.data, this.listMembers(exclude), now);
    this.broadcast("ROOM_STATE", { state }, exclude, now);
  }

  private send<T extends ServerEventType>(
    ws: WebSocket,
    type: T,
    payload: unknown,
    now = Date.now()
  ): void {
    try {
      ws.send(JSON.stringify(createEnvelope(type, payload, now)));
    } catch {
      // Ignore send errors on closing sockets.
    }
  }

  private sendError(ws: WebSocket, code: string, message: string): void {
    this.send(ws, "ERROR", { code, message });
  }

  private broadcast<T extends ServerEventType>(
    type: T,
    payload: unknown,
    exclude?: WebSocket,
    now = Date.now()
  ): void {
    const serialized = JSON.stringify(createEnvelope(type, payload, now));
    for (const sock of this.ctx.getWebSockets()) {
      if (exclude && sock === exclude) continue;
      try {
        sock.send(serialized);
      } catch {
        // Stale socket; close handler will clean it up.
      }
    }
  }

  private ensureSchema(): void {
    if (this.schemaReady) return;
    this.ctx.storage.sql.exec(`
      CREATE TABLE IF NOT EXISTS room_state (
        id INTEGER PRIMARY KEY CHECK (id = 1),
        data_json TEXT NOT NULL,
        updated_at_ms INTEGER NOT NULL
      )
    `);
    this.schemaReady = true;
  }

  /**
   * Synchronous SQLite persistence: strictly atomic, sub-millisecond, and eliminates any async
   * interleaving window between state mutation and WebSocket broadcast.
   */
  private persistSync(): void {
    this.ensureSchema();
    this.ctx.storage.sql.exec(
      "INSERT OR REPLACE INTO room_state (id, data_json, updated_at_ms) VALUES (1, ?, ?)",
      JSON.stringify(this.data),
      Date.now()
    );
  }
}
