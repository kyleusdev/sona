# Sona Real-Time Listening Rooms Server

Cloudflare Workers + Durable Objects (**Hibernation WebSocket API**) backend powering synchronized "Listen Together" rooms for the native Rust **Sona** desktop client.

## Endpoints
- `POST /api/rooms` — Generates a short 6-character room code (e.g. `RYK-492`).
- `GET /ws/:roomCode?name={username}` — Upgrades to a WebSocket routed to the `ListeningRoom` Durable Object instance for that room code.
- `GET /health` — Health check endpoint.

## Quick Start (Local Development)

```bash
cd rooms-server
npm install
npx wrangler dev
```

Your local room server runs at `http://127.0.0.1:8787`. Paste that URL into the **Room Server URL** field inside the desktop app's Rooms panel.

## Typecheck

```bash
cd rooms-server
npx tsc --noEmit
```

## Deploy to Cloudflare Workers

```bash
cd rooms-server
npm install
npx wrangler login
npx wrangler deploy
```

Wrangler prints your deployed worker URL (for example `https://sona-rooms-server.<your-subdomain>.workers.dev`). Enter that URL in the desktop app's Rooms panel to listen together from anywhere.
