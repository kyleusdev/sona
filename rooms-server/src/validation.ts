import {
  PROTOCOL_VERSION,
  type ClientCommandType,
  type ClientEnvelope,
  type MemberStatus,
  type RoomSettings,
  type RoomTrack,
} from "./protocol";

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
  "QUEUE_PLAY_NEXT",
  "QUEUE_REMOVE",
  "QUEUE_MOVE",
  "QUEUE_CLEAR",
  "QUEUE_PLAY_NOW",
  "QUEUE_ADVANCE",
  "LISTENING_STATUS",
  "CHAT_SEND",
  "REACTION",
  "REQUEST_HOST",
  "TRANSFER_HOST",
  "UPDATE_SETTINGS",
  "SYNC_REQUEST",
]);

export const MAX_QUEUE_LENGTH = 100;
export const MAX_CHAT_LENGTH = 400;
export const MAX_CHAT_HISTORY = 50;
export const MAX_NAME_LENGTH = 32;
export const MAX_ROOM_NAME_LENGTH = 48;
export const MAX_TITLE_LENGTH = 200;
export const MAX_REACTION_LENGTH = 16;
export const MAX_WS_MESSAGE_BYTES = 65_536;

const ALLOWED_TRACK_URL_HOSTS = [
  "soundcloud.com",
  "youtube.com",
  "youtu.be",
];

function isPrivateOrLocalHost(hostname: string): boolean {
  const host = hostname.toLowerCase().replace(/^\[|\]$/g, "");
  if (
    host === "localhost" ||
    host.endsWith(".localhost") ||
    host.endsWith(".local") ||
    host.endsWith(".internal") ||
    host === "0.0.0.0" ||
    host === "::1" ||
    host === "::"
  ) {
    return true;
  }
  // Reject raw IPv4 or IPv6 literals to prevent SSRF to LAN / metadata endpoints
  if (/^\d{1,3}(\.\d{1,3}){3}$/.test(host) || host.includes(":")) {
    return true;
  }
  return false;
}

export function isSafePublicHttpsUrl(raw: string, maxLen = 1024): boolean {
  if (raw.length === 0 || raw.length > maxLen) return false;
  let parsed: URL;
  try {
    parsed = new URL(raw);
  } catch {
    return false;
  }
  if (parsed.protocol !== "https:") return false;
  if (parsed.username || parsed.password) return false;
  if (!parsed.hostname || !parsed.hostname.includes(".")) return false;
  if (isPrivateOrLocalHost(parsed.hostname)) return false;
  return true;
}

export function sanitizeVideoId(raw: string): string | null {
  const trimmed = raw.trim();
  if (trimmed.length === 0 || trimmed.length > 512) return null;
  // Standard track IDs (YouTube 11-char IDs, test fixture IDs, etc.)
  if (/^[A-Za-z0-9_-]{1,128}$/.test(trimmed)) {
    return trimmed;
  }
  // SoundCloud / YouTube URLs only — reject arbitrary URLs to prevent client-side SSRF via yt-dlp
  if (!isSafePublicHttpsUrl(trimmed, 512)) {
    return null;
  }
  const host = new URL(trimmed).hostname.toLowerCase();
  const allowed = ALLOWED_TRACK_URL_HOSTS.some(
    (domain) => host === domain || host.endsWith(`.${domain}`)
  );
  return allowed ? trimmed : null;
}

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

export function sanitizeRoomName(raw: unknown): string | null {
  if (typeof raw !== "string") return null;
  const trimmed = raw.trim().slice(0, MAX_ROOM_NAME_LENGTH);
  return trimmed.length > 0 ? trimmed : null;
}

export function sanitizeClientId(raw: string | null | undefined): string | null {
  if (!raw) return null;
  const trimmed = raw.trim().slice(0, 64);
  if (trimmed.length < 4 || !/^[A-Za-z0-9_-]+$/.test(trimmed)) {
    return null;
  }
  return trimmed;
}

export function sanitizeAvatarColor(raw: unknown): string | null {
  if (typeof raw !== "string") return null;
  const trimmed = raw.trim();
  if (/^#[0-9a-fA-F]{6}$/.test(trimmed)) {
    return trimmed.toLowerCase();
  }
  return null;
}

export function sanitizeAvatarUrl(raw: unknown): string | null {
  if (typeof raw !== "string") return null;
  const trimmed = raw.trim();
  return isSafePublicHttpsUrl(trimmed, 1024) ? trimmed : null;
}

export function sanitizeMemberStatus(raw: unknown): MemberStatus | null {
  if (raw === "playing" || raw === "buffering" || raw === "paused" || raw === "idle") {
    return raw;
  }
  return null;
}

export function sanitizeRttMs(raw: unknown): number | null {
  if (typeof raw !== "number" || !Number.isFinite(raw)) return null;
  return Math.max(0, Math.min(30_000, Math.round(raw)));
}

export function sanitizeChatText(raw: unknown): string | null {
  if (typeof raw !== "string") return null;
  const trimmed = raw.trim().slice(0, MAX_CHAT_LENGTH);
  return trimmed.length > 0 ? trimmed : null;
}

export function sanitizeReactionEmoji(raw: unknown): string | null {
  if (typeof raw !== "string") return null;
  const trimmed = raw.trim().slice(0, MAX_REACTION_LENGTH);
  return trimmed.length > 0 ? trimmed : null;
}

export function sanitizeBoolParam(raw: string | null): boolean | null {
  if (raw === null) return null;
  const low = raw.trim().toLowerCase();
  if (low === "1" || low === "true") return true;
  if (low === "0" || low === "false") return false;
  return null;
}

export function sanitizeTrack(raw: unknown): RoomTrack | null {
  if (!raw || typeof raw !== "object") return null;
  const t = raw as Record<string, unknown>;
  if (typeof t.video_id !== "string") return null;
  const videoId = sanitizeVideoId(t.video_id);
  if (!videoId) return null;
  if (typeof t.title !== "string" || typeof t.artist !== "string") return null;

  const duration =
    typeof t.duration === "number" && Number.isFinite(t.duration) && t.duration >= 0
      ? Math.round(t.duration)
      : null;

  const coverUrl =
    typeof t.cover_url === "string" && isSafePublicHttpsUrl(t.cover_url.trim(), 1024)
      ? t.cover_url.trim()
      : null;

  const itemId =
    typeof t.item_id === "string" && t.item_id.trim().length > 0
      ? t.item_id.trim().slice(0, 64)
      : undefined;

  const addedById =
    typeof t.added_by_id === "string" && t.added_by_id.trim().length > 0
      ? t.added_by_id.trim().slice(0, 64)
      : undefined;

  const addedByName =
    typeof t.added_by_name === "string" && t.added_by_name.trim().length > 0
      ? t.added_by_name.trim().slice(0, MAX_NAME_LENGTH)
      : undefined;

  return {
    ...(itemId ? { item_id: itemId } : {}),
    video_id: videoId,
    title: t.title.trim().slice(0, MAX_TITLE_LENGTH),
    artist: t.artist.trim().slice(0, MAX_TITLE_LENGTH),
    cover_url: coverUrl,
    duration,
    ...(addedById ? { added_by_id: addedById } : {}),
    ...(addedByName ? { added_by_name: addedByName } : {}),
  };
}

export function sanitizePositionMs(raw: unknown): number | null {
  if (typeof raw !== "number" || !Number.isFinite(raw)) return null;
  return Math.max(0, Math.round(raw));
}

export function sanitizeIndex(raw: unknown): number | null {
  if (typeof raw !== "number" || !Number.isInteger(raw) || raw < 0) return null;
  return raw;
}

export function parseClientEnvelope(
  raw: string
): { ok: true; envelope: ClientEnvelope } | { ok: false; code: string; message: string } {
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
      timestamp:
        typeof obj.timestamp === "number" && Number.isFinite(obj.timestamp)
          ? obj.timestamp
          : Date.now(),
      payload,
    },
  };
}

export function canControlPlayback(
  hostId: string | null,
  memberId: string,
  settings: RoomSettings
): boolean {
  return settings.collaborative || hostId === memberId;
}

export function canModifyQueue(
  hostId: string | null,
  memberId: string,
  settings: RoomSettings
): boolean {
  return settings.collaborative || settings.allow_guest_queue || hostId === memberId;
}
