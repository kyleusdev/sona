import { PROTOCOL_VERSION, type ClientCommandType, type ClientEnvelope, type RoomSettings, type RoomTrack } from "./protocol";

const ALLOWED_COMMANDS = new Set<ClientCommandType>([
  "CREATE_ROOM",
  "JOIN_ROOM",
  "LEAVE_ROOM",
  "CLOSE_ROOM",
  "PING",
  "PLAY",
  "PAUSE",
  "SEEK",
  "TRACK_CHANGED",
  "QUEUE_CHANGED",
  "QUEUE_ADD",
  "CHAT_SEND",
  "REQUEST_HOST",
  "UPDATE_SETTINGS",
  "SYNC_REQUEST",
]);

export const MAX_QUEUE_LENGTH = 100;
export const MAX_CHAT_LENGTH = 400;
export const MAX_NAME_LENGTH = 32;
export const MAX_TITLE_LENGTH = 200;

export function generateRoomCode(): string {
  const letters = "ABCDEFGHJKLMNPQRSTUVWXYZ";
  const digits = "23456789";
  const bytes = new Uint8Array(6);
  crypto.getRandomValues(bytes);
  const p1 =
    letters[bytes[0] % letters.length] +
    letters[bytes[1] % letters.length] +
    letters[bytes[2] % letters.length];
  const p2 =
    digits[bytes[3] % digits.length] +
    digits[bytes[4] % digits.length] +
    digits[bytes[5] % digits.length];
  return `${p1}-${p2}`;
}

export function normalizeRoomCode(raw: string): string {
  return raw.trim().toUpperCase().replace(/[^A-Z0-9-]/g, "");
}

export function isValidRoomCode(code: string): boolean {
  return code.length >= 3 && code.length <= 16;
}

export function sanitizeDisplayName(raw: string | null | undefined): string {
  const trimmed = (raw ?? "").trim().slice(0, MAX_NAME_LENGTH);
  return trimmed.length > 0 ? trimmed : "Listener";
}

export function sanitizeChatText(raw: unknown): string | null {
  if (typeof raw !== "string") return null;
  const trimmed = raw.trim().slice(0, MAX_CHAT_LENGTH);
  return trimmed.length > 0 ? trimmed : null;
}

export function sanitizeTrack(raw: unknown): RoomTrack | null {
  if (!raw || typeof raw !== "object") return null;
  const t = raw as Record<string, unknown>;
  if (typeof t.video_id !== "string" || t.video_id.trim().length === 0) return null;
  if (typeof t.title !== "string" || typeof t.artist !== "string") return null;

  const duration =
    typeof t.duration === "number" && Number.isFinite(t.duration) && t.duration >= 0
      ? Math.round(t.duration)
      : null;

  const coverUrl =
    typeof t.cover_url === "string" &&
    (t.cover_url.startsWith("https://") || t.cover_url.startsWith("http://"))
      ? t.cover_url.slice(0, 1024)
      : null;

  return {
    video_id: t.video_id.trim().slice(0, 512),
    title: t.title.trim().slice(0, MAX_TITLE_LENGTH),
    artist: t.artist.trim().slice(0, MAX_TITLE_LENGTH),
    cover_url: coverUrl,
    duration,
  };
}

export function sanitizePositionMs(raw: unknown): number | null {
  if (typeof raw !== "number" || !Number.isFinite(raw)) return null;
  return Math.max(0, Math.round(raw));
}

export function parseClientEnvelope(raw: string): { ok: true; envelope: ClientEnvelope } | { ok: false; code: string; message: string } {
  let parsed: unknown;
  try {
    parsed = JSON.parse(raw);
  } catch {
    return { ok: false, code: "INVALID_JSON", message: "Invalid JSON payload." };
  }

  if (!parsed || typeof parsed !== "object") {
    return { ok: false, code: "INVALID_ENVELOPE", message: "Message must be a JSON object." };
  }

  const obj = parsed as Record<string, unknown>;
  if (obj.version !== PROTOCOL_VERSION) {
    return {
      ok: false,
      code: "UNSUPPORTED_VERSION",
      message: `Unsupported protocol version; expected ${PROTOCOL_VERSION}.`,
    };
  }

  if (typeof obj.type !== "string" || !ALLOWED_COMMANDS.has(obj.type as ClientCommandType)) {
    return {
      ok: false,
      code: "UNKNOWN_COMMAND",
      message: `Unsupported command type: ${String(obj.type)}.`,
    };
  }

  const payload =
    obj.payload && typeof obj.payload === "object"
      ? (obj.payload as Record<string, unknown>)
      : {};

  return {
    ok: true,
    envelope: {
      version: PROTOCOL_VERSION,
      id: typeof obj.id === "string" && obj.id.length > 0 ? obj.id : crypto.randomUUID(),
      type: obj.type as ClientCommandType,
      timestamp: typeof obj.timestamp === "number" && Number.isFinite(obj.timestamp) ? obj.timestamp : Date.now(),
      payload,
    },
  };
}

export function canControlPlayback(hostId: string | null, memberId: string, settings: RoomSettings): boolean {
  return settings.collaborative || hostId === memberId;
}

export function canModifyQueue(hostId: string | null, memberId: string, settings: RoomSettings): boolean {
  return settings.collaborative || settings.allow_guest_queue || hostId === memberId;
}
