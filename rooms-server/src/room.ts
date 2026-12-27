import { DurableObject } from "cloudflare:workers";

import {
  createEnvelope,
  type RoomMember,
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
  MAX_QUEUE_LENGTH,
  normalizeRoomCode,
  parseClientEnvelope,
  sanitizeChatText,
  sanitizeDisplayName,
  sanitizePositionMs,
  sanitizeTrack,
} from "./validation";

export interface Env {
  LISTENING_ROOM: DurableObjectNamespace<ListeningRoom>;
}

interface SocketAttachment {
  id: string;
  name: string;
}

const STORAGE_KEY_ROOM = "room:data:v1";
/// Automatically expire and clean up empty rooms after 30 minutes of inactivity.
const EMPTY_ROOM_TTL_MS = 30 * 60 * 1000;

/**
 * Durable Object managing a single Sona Listening Room via Cloudflare's
 * Hibernation WebSocket API. Authoritative state is persisted on every mutation
 * and empty rooms are cleaned up automatically via Durable Object alarms.
 */
export class ListeningRoom extends DurableObject<Env> {
  private data: PersistedRoomData;

  constructor(ctx: DurableObjectState, env: Env) {
    super(ctx, env);
    this.data = createInitialRoomData("");

    ctx.blockConcurrencyWhile(async () => {
      const saved = await this.ctx.storage.get<PersistedRoomData>(STORAGE_KEY_ROOM);
      if (saved) {
        this.data = saved;
      }
    });
  }

  async fetch(request: Request): Promise<Response> {
    const url = new URL(request.url);
    const upgradeHeader = request.headers.get("Upgrade");
    if (!upgradeHeader || upgradeHeader.toLowerCase() !== "websocket") {
      return new Response("Expected WebSocket upgrade", { status: 426 });
    }

    const segments = url.pathname.split("/").filter(Boolean);
    const roomCode = normalizeRoomCode(segments[1] ?? "ROOM");
    const displayName = sanitizeDisplayName(url.searchParams.get("name"));

    if (!this.data.room_code) {
      this.data.room_code = roomCode;
    }

    const pair = new WebSocketPair();
    const [client, server] = Object.values(pair);

    const memberId = crypto.randomUUID();
    const attachment: SocketAttachment = { id: memberId, name: displayName };

    this.ctx.acceptWebSocket(server);
    server.serializeAttachment(attachment);

    // Cancel any pending empty-room cleanup alarm now that a listener is connected.
    await this.ctx.storage.deleteAlarm();

    // Assign host if room has no connected host.
    const previousHost = this.data.host_id;
    if (!this.data.host_id || !this.hasConnectedMember(this.data.host_id)) {
      this.data.host_id = memberId;
    }
    this.data.last_active_ms = Date.now();
    await this.persist();

    const members = this.listMembers();
    const state = buildRoomStateSnapshot(this.data, members);
    const joinedMember: RoomMember = {
      id: memberId,
      name: displayName,
      is_host: this.data.host_id === memberId,
    };

    this.send(server, "ROOM_JOINED", {
      room_code: this.data.room_code,
      member_id: memberId,
      is_host: joinedMember.is_host,
      state,
    });

    this.broadcast("PARTICIPANT_JOINED", { member: joinedMember }, server);
    this.broadcast("PARTICIPANT_LIST", { members });

    if (previousHost !== this.data.host_id) {
      this.broadcast("HOST_CHANGED", {
        host_id: this.data.host_id,
        host_name: joinedMember.name,
      });
    }

    return new Response(null, { status: 101, webSocket: client });
  }

  async webSocketMessage(ws: WebSocket, message: string | ArrayBuffer): Promise<void> {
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

    switch (type) {
      case "PING": {
        const clientTs =
          typeof payload.client_ts === "number" && Number.isFinite(payload.client_ts)
            ? payload.client_ts
            : now;
        this.send(ws, "PONG", { client_ts: clientTs, server_ts: now }, now);
        return;
      }

      case "SYNC_REQUEST": {
        const state = buildRoomStateSnapshot(this.data, this.listMembers(), now);
        this.send(ws, "ROOM_STATE", { state }, now);
        this.send(ws, "PLAYBACK_SYNC", { playback: state.playback }, now);
        return;
      }

      case "JOIN_ROOM": {
        const nextName = sanitizeDisplayName(
          typeof payload.name === "string" ? payload.name : sender.name
        );
        ws.serializeAttachment({ id: sender.id, name: nextName } satisfies SocketAttachment);
        this.broadcast("PARTICIPANT_LIST", { members: this.listMembers() }, undefined, now);
        return;
      }

      case "LEAVE_ROOM": {
        await this.handleDisconnect(ws);
        return;
      }

      case "CLOSE_ROOM": {
        if (this.data.host_id !== sender.id) {
          this.sendError(ws, "FORBIDDEN", "Only the room host can close the room.");
          return;
        }
        this.broadcast("ROOM_CLOSED", { reason: "Room was closed by the host." }, undefined, now);
        for (const sock of this.ctx.getWebSockets()) {
          try {
            sock.close(1000, "Room closed by host");
          } catch {
            // Ignore already-closed sockets.
          }
        }
        await this.ctx.storage.deleteAll();
        this.data = createInitialRoomData("");
        return;
      }

      case "CHAT_SEND": {
        const text = sanitizeChatText(payload.text);
        if (!text) return;
        this.broadcast(
          "CHAT_MESSAGE",
          { sender: sender.name, sender_id: sender.id, text, ts: now },
          undefined,
          now
        );
        return;
      }

      case "REQUEST_HOST": {
        if (!this.data.host_id || !this.hasConnectedMember(this.data.host_id)) {
          this.data.host_id = sender.id;
          this.data.last_active_ms = now;
          await this.persist();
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

      case "UPDATE_SETTINGS": {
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
        this.data.last_active_ms = now;
        await this.persist();
        this.broadcastState(now);
        return;
      }

      case "PLAY": {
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
        // Broadcast first so listeners start resolving immediately; persist afterwards.
        this.broadcast("PLAYBACK_STATE", { playback: this.data.playback }, undefined, now);
        this.broadcastState(now);
        await this.persist();
        return;
      }

      case "PAUSE": {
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
        // Broadcast first so listeners start resolving immediately; persist afterwards.
        this.broadcast("PLAYBACK_STATE", { playback: this.data.playback }, undefined, now);
        this.broadcastState(now);
        await this.persist();
        return;
      }

      case "SEEK": {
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
        await this.persist();
        this.broadcast("PLAYBACK_SYNC", { playback: this.data.playback }, undefined, now);
        this.broadcastState(now);
        return;
      }

      case "TRACK_CHANGED": {
        if (!canControlPlayback(this.data.host_id, sender.id, this.data.settings)) {
          this.sendError(ws, "FORBIDDEN", "Playback controls are locked to the room host.");
          return;
        }
        const track = sanitizeTrack(payload.track);
        if (!track) {
          this.sendError(ws, "INVALID_PAYLOAD", "Invalid track payload.");
          return;
        }
        this.data.playback.current_track = track;
        this.data.playback.is_playing =
          typeof payload.is_playing === "boolean" ? payload.is_playing : true;
        this.data.playback.position_ms = sanitizePositionMs(payload.position_ms) ?? 0;
        bumpRevision(this.data, now);
        // Broadcast first so listeners start resolving immediately; persist afterwards.
        this.broadcast("PLAYBACK_STATE", { playback: this.data.playback }, undefined, now);
        this.broadcastState(now);
        await this.persist();
        return;
      }

      case "QUEUE_ADD": {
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
        this.data.queue.push(track);
        this.data.last_active_ms = now;
        await this.persist();
        this.broadcast("QUEUE_UPDATE", { queue: this.data.queue }, undefined, now);
        return;
      }

      case "QUEUE_CHANGED": {
        if (!canModifyQueue(this.data.host_id, sender.id, this.data.settings)) {
          this.sendError(ws, "FORBIDDEN", "Queue modification is restricted by the host.");
          return;
        }
        const rawQueue = Array.isArray(payload.queue) ? payload.queue : [];
        const sanitized = rawQueue
          .map(sanitizeTrack)
          .filter((t): t is NonNullable<typeof t> => t !== null)
          .slice(0, MAX_QUEUE_LENGTH);
        this.data.queue = sanitized;
        this.data.last_active_ms = now;
        await this.persist();
        this.broadcast("QUEUE_UPDATE", { queue: this.data.queue }, undefined, now);
        return;
      }

      case "CREATE_ROOM": {
        // Room creation is performed via POST /api/rooms; acknowledge current state if sent on WS.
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
   * Durable Object alarm: cleans up storage for rooms that have been empty past `EMPTY_ROOM_TTL_MS`.
   */
  async alarm(): Promise<void> {
    if (this.ctx.getWebSockets().length === 0) {
      await this.ctx.storage.deleteAll();
      this.data = createInitialRoomData("");
      console.log(JSON.stringify({ event: "room_expired_cleanup" }));
    }
  }

  private async handleDisconnect(ws: WebSocket): Promise<void> {
    const leaving = this.getAttachment(ws);
    try {
      ws.close(1000, "Leaving room");
    } catch {
      // Already closed.
    }
    if (!leaving) return;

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
      await this.ctx.storage.setAlarm(now + EMPTY_ROOM_TTL_MS);
    }

    await this.persist();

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
    this.broadcastState(now, ws);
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

  private listMembers(exclude?: WebSocket): RoomMember[] {
    const members: RoomMember[] = [];
    for (const sock of this.ctx.getWebSockets()) {
      if (exclude && sock === exclude) continue;
      const att = this.getAttachment(sock);
      if (!att) continue;
      members.push({
        id: att.id,
        name: att.name,
        is_host: att.id === this.data.host_id,
      });
    }
    return members;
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

  private async persist(): Promise<void> {
    await this.ctx.storage.put(STORAGE_KEY_ROOM, this.data);
  }
}
