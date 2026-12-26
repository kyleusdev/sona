export const PROTOCOL_VERSION = 1 as const;

export interface Envelope<TType extends string = string, TPayload = unknown> {
  version: typeof PROTOCOL_VERSION;
  id: string;
  type: TType;
  timestamp: number;
  payload: TPayload;
}

export interface RoomTrack {
  video_id: string;
  title: string;
  artist: string;
  cover_url: string | null;
  duration: number | null;
}

export interface RoomMember {
  id: string;
  name: string;
  is_host: boolean;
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

export interface RoomState {
  room_code: string;
  host_id: string | null;
  settings: RoomSettings;
  playback: RoomPlaybackState;
  queue: RoomTrack[];
  members: RoomMember[];
}

export interface ChatEntry {
  sender: string;
  sender_id: string;
  text: string;
  ts: number;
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
  | "CHAT_SEND"
  | "REQUEST_HOST"
  | "UPDATE_SETTINGS"
  | "SYNC_REQUEST";

export interface PingPayload {
  client_ts: number;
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
}

export interface QueueAddPayload {
  track: RoomTrack;
}

export interface ChatSendPayload {
  text: string;
}

export interface UpdateSettingsPayload {
  collaborative?: boolean;
  allow_guest_queue?: boolean;
}

export interface JoinRoomPayload {
  name?: string;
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
  | "HOST_CHANGED"
  | "ERROR";

export interface RoomJoinedPayload {
  room_code: string;
  member_id: string;
  is_host: boolean;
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
