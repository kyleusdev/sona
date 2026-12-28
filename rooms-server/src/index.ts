import { PROTOCOL_VERSION } from "./protocol";
import { ListeningRoom, type Env } from "./room";
import { generateRoomCode, isValidRoomCode, normalizeRoomCode } from "./validation";

export { ListeningRoom, type Env };

const CORS_HEADERS: Record<string, string> = {
  "Access-Control-Allow-Origin": "*",
  "Access-Control-Allow-Methods": "GET, POST, OPTIONS",
  "Access-Control-Allow-Headers": "Content-Type",
};

export default {
  async fetch(request: Request, env: Env): Promise<Response> {
    const url = new URL(request.url);

    if (request.method === "OPTIONS") {
      return new Response(null, { status: 204, headers: CORS_HEADERS });
    }

    // Health check & connection pre-warm endpoint
    if (request.method === "GET" && url.pathname === "/health") {
      return Response.json(
        {
          status: "ok",
          service: "sona-rooms-server",
          protocol_version: PROTOCOL_VERSION,
          server_time_ms: Date.now(),
        },
        { headers: CORS_HEADERS }
      );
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
        { status: 201, headers: CORS_HEADERS }
      );
    }

    // GET /api/rooms/:roomCode -> fast HTTP room preview metadata
    if (request.method === "GET" && url.pathname.startsWith("/api/rooms/")) {
      const segments = url.pathname.split("/").filter(Boolean);
      const roomCode = normalizeRoomCode(segments[2] ?? "");
      if (!isValidRoomCode(roomCode)) {
        return Response.json(
          { error: "Invalid room code" },
          { status: 400, headers: CORS_HEADERS }
        );
      }
      const id = env.LISTENING_ROOM.idFromName(roomCode);
      const stub = env.LISTENING_ROOM.get(id);
      const res = await stub.fetch(new Request(`${url.origin}/info`, { method: "GET" }));
      const body = await res.text();
      return new Response(body, {
        status: res.status,
        headers: { ...CORS_HEADERS, "Content-Type": "application/json" },
      });
    }

    // GET /ws/:roomCode?name={username}&client_id={uuid}&room_name=... -> upgrade to WebSocket
    if (request.method === "GET" && url.pathname.startsWith("/ws/")) {
      const segments = url.pathname.split("/").filter(Boolean);
      const roomCode = normalizeRoomCode(segments[1] ?? "");
      if (!isValidRoomCode(roomCode)) {
        return Response.json(
          { error: "Invalid room code" },
          { status: 400, headers: CORS_HEADERS }
        );
      }

      const id = env.LISTENING_ROOM.idFromName(roomCode);
      const stub = env.LISTENING_ROOM.get(id);
      return stub.fetch(request);
    }

    return Response.json({ error: "Not found" }, { status: 404, headers: CORS_HEADERS });
  },
} satisfies ExportedHandler<Env>;
