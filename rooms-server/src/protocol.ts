export const PROTOCOL_VERSION = 1 as const;

export interface Envelope<TType extends string = string, TPayload = unknown> {
  version: typeof PROTOCOL_VERSION;
  id: string;
  type: TType;
  timestamp: number;
  payload: TPayload;
}

export interface RoomTrack {
  item_id?: string;
  video_id: string;
  title: string;
  artist: string;
  cover_url: string | null;
  duration: number | null;
  added_by_id?: string | null;
  added_by_name?: string | null;
}

export type MemberStatus = "playing" | "buffering" | "paused" | "idle";

export interface RoomMember {
  id: string;
  name: string;
  is_host: boolean;
  listening_to?: string | null;
  status?: MemberStatus;
  rtt_ms?: number | null;
  avatar_color?: string | null;
  avatar_url?: string | null;
  joined_at_ms?: number;
}

export interface RoomSettings {
  collaborative: boolean;
  allow_guest_queue: boolean;
}

export interface RoomPlaybackState {
  current_track: RoomTrack | null;
  is_playing: boolean;
  position_ms: number;
  server_timestamp_ms: number;
  revision: number;
}

export interface ChatEntry {
  sender: string;
  sender_id: string;
  text: string;
  ts: number;
}

export interface RoomReaction {
  id: string;
  sender_id: string;
  sender_name: string;
  emoji: string;
  ts: number;
}

export interface RoomState {
  room_code: string;
  room_name?: string | null;
  host_id: string | null;
  settings: RoomSettings;
  playback: RoomPlaybackState;
  queue: RoomTrack[];
  queue_revision: number;
  members: RoomMember[];
  chat_history?: ChatEntry[];
}

// ============================================================================
// Client -> Server Command Types (v1)
// ============================================================================

export type ClientCommandType =
  | "CREATE_ROOM"
  | "JOIN_ROOM"
  | "LEAVE_ROOM"
  | "CLOSE_ROOM"
  | "PING"
  | "PLAY"
  | "PAUSE"
  | "SEEK"
  | "TRACK_CHANGED"
  | "QUEUE_CHANGED"
  | "QUEUE_ADD"
  | "QUEUE_PLAY_NEXT"
  | "QUEUE_REMOVE"
  | "QUEUE_MOVE"
  | "QUEUE_CLEAR"
  | "QUEUE_PLAY_NOW"
  | "QUEUE_ADVANCE"
  | "LISTENING_STATUS"
  | "CHAT_SEND"
  | "REACTION"
  | "REQUEST_HOST"
  | "TRANSFER_HOST"
  | "UPDATE_SETTINGS"
  | "SYNC_REQUEST";

export interface PingPayload {
  client_ts: number;
  last_rtt_ms?: number;
}

export interface PlayPausePayload {
  position_ms?: number;
}

export interface SeekPayload {
  position_ms: number;
}

export interface TrackChangedPayload {
  track: RoomTrack;
  position_ms?: number;
  is_playing?: boolean;
}

export interface QueueChangedPayload {
  queue: RoomTrack[];
  base_revision?: number;
}

export interface QueueAddPayload {
  track: RoomTrack;
}

export interface QueueRemovePayload {
  item_id?: string;
  index?: number;
}

export interface QueueMovePayload {
  item_id?: string;
  from?: number;
  to: number;
}

export interface QueuePlayNowPayload {
  item_id?: string;
  index?: number;
}

export interface ChatSendPayload {
  text: string;
}

export interface ReactionPayload {
  emoji: string;
}

export interface UpdateSettingsPayload {
  collaborative?: boolean;
  allow_guest_queue?: boolean;
  room_name?: string | null;
}

export interface TransferHostPayload {
  target_member_id: string;
}

export interface JoinRoomPayload {
  name?: string;
  avatar_color?: string | null;
  avatar_url?: string | null;
}

export type ClientEnvelope = Envelope<ClientCommandType, Record<string, unknown>>;

// ============================================================================
// Server -> Client Event Types (v1)
// ============================================================================

export type ServerEventType =
  | "ROOM_CREATED"
  | "ROOM_JOINED"
  | "ROOM_STATE"
  | "ROOM_CLOSED"
  | "PARTICIPANT_JOINED"
  | "PARTICIPANT_LEFT"
  | "PARTICIPANT_LIST"
  | "PONG"
  | "PLAYBACK_STATE"
  | "PLAYBACK_SYNC"
  | "QUEUE_UPDATE"
  | "CHAT_MESSAGE"
  | "REACTION"
  | "HOST_CHANGED"
  | "ERROR";

export interface RoomJoinedPayload {
  room_code: string;
  member_id: string;
  is_host: boolean;
  server_time_ms: number;
  state: RoomState;
}

export interface PongPayload {
  client_ts: number;
  server_ts: number;
}

export interface ErrorPayload {
  code: string;
  message: string;
}

export interface HostChangedPayload {
  host_id: string | null;
  host_name: string | null;
}

export interface RoomClosedPayload {
  reason: string;
}

export function createEnvelope<TType extends ServerEventType, TPayload>(
  type: TType,
  payload: TPayload,
  now = Date.now(),
  id = crypto.randomUUID()
): Envelope<TType, TPayload> {
  return {
    version: PROTOCOL_VERSION,
    id,
    type,
    timestamp: now,
    payload,
  };
}
