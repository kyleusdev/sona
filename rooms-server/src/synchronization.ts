import type {
  ChatEntry,
  RoomMember,
  RoomPlaybackState,
  RoomSettings,
  RoomState,
  RoomTrack,
} from "./protocol";

export interface PersistedRoomData {
  room_code: string;
  room_name: string | null;
  host_id: string | null;
  settings: RoomSettings;
  settings_initialized?: boolean;
  playback: RoomPlaybackState;
  queue: RoomTrack[];
  queue_revision: number;
  chat_history: ChatEntry[];
  created_at_ms: number;
  last_active_ms: number;
}

export function createInitialRoomData(roomCode: string, now = Date.now()): PersistedRoomData {
  return {
    room_code: roomCode,
    room_name: null,
    host_id: null,
    settings: {
      collaborative: true,
      allow_guest_queue: true,
    },
    settings_initialized: false,
    playback: {
      current_track: null,
      is_playing: false,
      position_ms: 0,
      server_timestamp_ms: now,
      revision: 0,
    },
    queue: [],
    queue_revision: 0,
    chat_history: [],
    created_at_ms: now,
    last_active_ms: now,
  };
}

/**
 * Projects the authoritative playback position to `now`, clamping to track duration if known.
 */
export function computeEstimatedPositionMs(playback: RoomPlaybackState, now = Date.now()): number {
  if (!playback.is_playing) {
    return Math.max(0, playback.position_ms);
  }
  const elapsed = Math.max(0, now - playback.server_timestamp_ms);
  const projected = Math.max(0, playback.position_ms + elapsed);
  if (playback.current_track?.duration != null) {
    return Math.min(projected, playback.current_track.duration * 1000);
  }
  return projected;
}

export function bumpRevision(data: PersistedRoomData, now = Date.now()): number {
  data.playback.revision += 1;
  data.playback.server_timestamp_ms = now;
  data.last_active_ms = now;
  return data.playback.revision;
}

export function buildRoomStateSnapshot(
  data: PersistedRoomData,
  members: RoomMember[],
  now = Date.now()
): RoomState {
  return {
    room_code: data.room_code,
    room_name: data.room_name ?? null,
    host_id: data.host_id,
    settings: { ...data.settings },
    playback: {
      current_track: data.playback.current_track,
      is_playing: data.playback.is_playing,
      position_ms: computeEstimatedPositionMs(data.playback, now),
      server_timestamp_ms: now,
      revision: data.playback.revision,
    },
    queue: data.queue,
    queue_revision: data.queue_revision,
    members,
    chat_history: data.chat_history,
  };
}
