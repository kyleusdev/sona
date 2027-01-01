import {
  ConnectHub,
  generatePairKey,
  isValidPairKey,
  normalizePairKey,
} from "./connect";
import { PROTOCOL_VERSION } from "./protocol";
import { ListeningRoom, type Env } from "./room";
import { generateRoomCode, isValidRoomCode, normalizeRoomCode } from "./validation";

export { ConnectHub, ListeningRoom, type Env };

const ALLOWED_BROWSER_ORIGINS = new Set<string>([
  "https://kyleusdev.github.io",
]);

function isAllowedBrowserOrigin(origin: string | null): boolean {
  if (!origin) return true; // Native Windows / Android clients do not send Origin
  if (ALLOWED_BROWSER_ORIGINS.has(origin)) return true;
  try {
    const parsed = new URL(origin);
    return (
      (parsed.protocol === "http:" || parsed.protocol === "https:") &&
      (parsed.hostname === "localhost" || parsed.hostname === "127.0.0.1")
    );
  } catch {
    return false;
  }
}

function corsHeadersFor(request: Request): Record<string, string> {
  const origin = request.headers.get("Origin");
  const base: Record<string, string> = {
    "Access-Control-Allow-Methods": "GET, POST, OPTIONS",
    "Access-Control-Allow-Headers": "Content-Type",
    Vary: "Origin",
  };
  if (origin && isAllowedBrowserOrigin(origin)) {
    base["Access-Control-Allow-Origin"] = origin;
  }
  return base;
}

export default {
  async fetch(request: Request, env: Env): Promise<Response> {
    const url = new URL(request.url);
    const cors = corsHeadersFor(request);

    if (request.method === "OPTIONS") {
      if (!isAllowedBrowserOrigin(request.headers.get("Origin"))) {
        return new Response("Forbidden origin", { status: 403 });
      }
      return new Response(null, { status: 204, headers: cors });
    }

    // Health check & connection pre-warm endpoint
    if (request.method === "GET" && url.pathname === "/health") {
      return Response.json(
        {
          status: "ok",
          service: "sona-rooms-server",
          protocol_version: PROTOCOL_VERSION,
          features: ["rooms", "connect"],
          server_time_ms: Date.now(),
        },
        { headers: cors }
      );
    }

    // POST /api/connect/pair -> generate secure random 8-char Sona Connect pair key (e.g. K7M2-9Q4P)
    if (request.method === "POST" && url.pathname === "/api/connect/pair") {
      const pairKey = generatePairKey();
      return Response.json(
        {
          protocol_version: PROTOCOL_VERSION,
          pair_key: pairKey,
          ws_path: `/ws/connect/${pairKey}`,
          server_time_ms: Date.now(),
        },
        { status: 201, headers: cors }
      );
    }

    // GET /ws/connect/:pairKey?device_id=...&name=...&platform=windows|android -> Sona Connect hub
    if (request.method === "GET" && url.pathname.startsWith("/ws/connect/")) {
      if (!isAllowedBrowserOrigin(request.headers.get("Origin"))) {
        return Response.json({ error: "Forbidden origin" }, { status: 403, headers: cors });
      }
      const segments = url.pathname.split("/").filter(Boolean);
      const pairKey = normalizePairKey(segments[2] ?? "");
      if (!isValidPairKey(pairKey)) {
        return Response.json(
          { error: "Invalid pair key" },
          { status: 400, headers: cors }
        );
      }

      const id = env.CONNECT_HUB.idFromName(pairKey);
      const stub = env.CONNECT_HUB.get(id);
      return stub.fetch(request);
    }

    // POST /api/rooms -> generate secure random 6-char room code (e.g. RYK-492)
    if (request.method === "POST" && url.pathname === "/api/rooms") {
      const roomCode = generateRoomCode();
      return Response.json(
        {
          protocol_version: PROTOCOL_VERSION,
          room_code: roomCode,
          ws_path: `/ws/${roomCode}`,
          server_time_ms: Date.now(),
        },
        { status: 201, headers: cors }
      );
    }

    // GET /api/rooms/:roomCode -> fast HTTP room preview metadata
    if (request.method === "GET" && url.pathname.startsWith("/api/rooms/")) {
      const segments = url.pathname.split("/").filter(Boolean);
      const roomCode = normalizeRoomCode(segments[2] ?? "");
      if (!isValidRoomCode(roomCode)) {
        return Response.json(
          { error: "Invalid room code" },
          { status: 400, headers: cors }
        );
      }
      const id = env.LISTENING_ROOM.idFromName(roomCode);
      const stub = env.LISTENING_ROOM.get(id);
      const res = await stub.fetch(new Request(`${url.origin}/info`, { method: "GET" }));
      const body = await res.text();
      return new Response(body, {
        status: res.status,
        headers: { ...cors, "Content-Type": "application/json" },
      });
    }

    // GET /ws/:roomCode?name={username}&client_id={uuid}&room_name=... -> upgrade to WebSocket
    if (request.method === "GET" && url.pathname.startsWith("/ws/")) {
      if (!isAllowedBrowserOrigin(request.headers.get("Origin"))) {
        return Response.json({ error: "Forbidden origin" }, { status: 403, headers: cors });
      }
      const segments = url.pathname.split("/").filter(Boolean);
      const roomCode = normalizeRoomCode(segments[1] ?? "");
      if (!isValidRoomCode(roomCode)) {
        return Response.json(
          { error: "Invalid room code" },
          { status: 400, headers: cors }
        );
      }

      const id = env.LISTENING_ROOM.idFromName(roomCode);
      const stub = env.LISTENING_ROOM.get(id);
      return stub.fetch(request);
    }

    return Response.json({ error: "Not found" }, { status: 404, headers: cors });
  },
} satisfies ExportedHandler<Env>;
