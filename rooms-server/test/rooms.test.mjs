import assert from 'node:assert/strict';
import { once } from 'node:events';
import { setTimeout as delay } from 'node:timers/promises';
import test from 'node:test';
import { unstable_dev } from 'wrangler';

test('workerd: full listening rooms lifecycle, concurrency, zero-ghost reconnect, reactions, sync and presence', { timeout: 90000 }, async t => {
  const worker = await unstable_dev('src/index.ts', {
    persist: false,
    local: true,
    logLevel: 'error',
    experimental: { disableExperimentalWarning: true, watch: false },
  });
  const sockets = [];
  t.after(async () => {
    for (const ws of sockets) {
      try { ws.close(); } catch {}
    }
    await worker.stop();
  });

  const join = async (room, name, params = {}) => {
    const qs = new URLSearchParams({ name, ...params });
    const ws = new WebSocket(`ws://${worker.address}:${worker.port}/ws/${room}?${qs.toString()}`);
    sockets.push(ws);
    const inbox = [];
    const events = new EventTarget();
    ws.onmessage = ({ data }) => {
      inbox.push(JSON.parse(data));
      events.dispatchEvent(new Event('received'));
    };
    const read = async (type, accept = () => true, label = type, timeoutMs = 6000) => {
      const signal = AbortSignal.timeout(timeoutMs);
      for (;;) {
        const idx = inbox.findIndex(e => e.type === type && accept(e.payload));
        if (idx >= 0) return inbox.splice(idx, 1)[0].payload;
        try {
          await once(events, 'received', { signal });
        } catch (err) {
          throw new Error(`Timed out waiting for ${label} (inbox=${inbox.map(e => e.type).join(',')})`, { cause: err });
        }
      }
    };
    const snapshot = await read('ROOM_JOINED');
    return {
      ws,
      read,
      inbox,
      snapshot,
      send(type, payload = {}) {
        ws.send(JSON.stringify({ version: 1, type, payload }));
      },
    };
  };

  // 1. Create room with custom room_name & initial permissions applied on first join
  const code = (await (await worker.fetch('/api/rooms', { method: 'POST' })).json()).room_code;
  const hostClientId = 'host_client_stable_01';
  const host = await join(code, 'Host', {
    client_id: hostClientId,
    room_name: 'Ночной Synthwave',
    collaborative: 'true',
    allow_guest_queue: 'true',
    avatar_color: '#a855f7',
  });
  assert.equal(host.snapshot.state.room_name, 'Ночной Synthwave');
  assert.equal(host.snapshot.is_host, true);
  assert.ok(typeof host.snapshot.server_time_ms === 'number');
  assert.equal(host.snapshot.state.members[0].avatar_color, '#a855f7');

  const track = id => ({
    video_id: id,
    title: `Fixture ${id}`,
    artist: 'Fixture Artist',
    duration: 200,
    cover_url: 'https://example.com/cover.jpg',
  });

  // Start playback and post a chat message BEFORE late joiners enter
  host.send('TRACK_CHANGED', { track: track('first'), position_ms: 42000, is_playing: true });
  await host.read('PLAYBACK_STATE');
  host.send('CHAT_SEND', { text: 'Welcome to the room!' });
  await host.read('CHAT_MESSAGE');

  // Verify HTTP room info endpoint reflects active room immediately
  const infoRes = await worker.fetch(`/api/rooms/${code}`);
  assert.equal(infoRes.status, 200);
  const info = await infoRes.json();
  assert.equal(info.exists, true);
  assert.equal(info.room_name, 'Ночной Synthwave');
  assert.equal(info.member_count, 1);

  // 2. Simultaneous connection of 4 guests into already-playing room + join latency check
  const start = performance.now();
  const [a, b, c, d] = await Promise.all([
    join(code, 'Alice', { client_id: 'alice_01' }),
    join(code, 'Bob', { client_id: 'bob_01' }),
    join(code, 'Clara', { client_id: 'clara_01' }),
    join(code, 'Dan', { client_id: 'dan_01' }),
  ]);
  const multiJoinMs = performance.now() - start;
  t.diagnostic(`4 concurrent upgrades + full snapshots (SQLite DO): ${multiJoinMs.toFixed(1)} ms`);

  // Late joiners instantly get room_name, active track, projected position, all members & chat history!
  assert.equal(a.snapshot.state.room_name, 'Ночной Synthwave');
  assert.ok(a.snapshot.state.playback.position_ms >= 42000);
  assert.equal(a.snapshot.state.chat_history.length, 1);
  assert.equal(a.snapshot.state.chat_history[0].text, 'Welcome to the room!');
  const fullList = await host.read('PARTICIPANT_LIST', p => p.members.length === 5);
  assert.equal(fullList.members.length, 5);

  // 3. Rich presence status updates (buffering -> playing + RTT reporting)
  a.send('LISTENING_STATUS', { video_id: 'first', status: 'playing' });
  await host.read('PARTICIPANT_LIST', p =>
    p.members.some(m => m.name === 'Alice' && m.listening_to === 'first' && m.status === 'playing')
  );
  a.send('PING', { client_ts: Date.now(), last_rtt_ms: 28 });
  await a.read('PONG');
  await host.read('PARTICIPANT_LIST', p => p.members.some(m => m.name === 'Alice' && m.rtt_ms === 28));

  // 4. Live reactions broadcast immediately WITHOUT polluting chat history
  b.send('REACTION', { emoji: '🔥' });
  const reaction = await host.read('REACTION');
  assert.equal(reaction.emoji, '🔥');
  assert.equal(reaction.sender_name, 'Bob');
  host.send('SYNC_REQUEST');
  const afterReactionState = await host.read('ROOM_STATE');
  assert.equal(afterReactionState.state.chat_history.length, 1);

  // 5. Concurrent conflict-free queue edits by multiple users (QUEUE_ADD + QUEUE_PLAY_NEXT + QUEUE_REMOVE + QUEUE_MOVE)
  a.send('QUEUE_ADD', { track: track('q1') });
  b.send('QUEUE_ADD', { track: track('q2') });
  c.send('QUEUE_ADD', { track: track('q3') });
  const q3 = await host.read('QUEUE_UPDATE', p => p.queue.length === 3);
  assert.ok(q3.queue.every(item => typeof item.item_id === 'string' && item.item_id.length > 0));
  assert.ok(q3.queue.some(item => item.added_by_name === 'Alice'));

  // Concurrent operations: Alice removes first item by item_id while Bob adds q4 & Clara moves last item to index 0!
  const firstItemId = q3.queue[0].item_id;
  const firstVideoId = q3.queue[0].video_id;
  const lastItemId = q3.queue[2].item_id;
  const lastVideoId = q3.queue[2].video_id;
  a.send('QUEUE_REMOVE', { item_id: firstItemId });
  b.send('QUEUE_ADD', { track: track('q4') });
  c.send('QUEUE_MOVE', { item_id: lastItemId, to: 0 });
  const converged = await host.read(
    'QUEUE_UPDATE',
    p => p.queue_revision === q3.queue_revision + 3,
    'converged queue +3'
  );
  assert.equal(converged.queue.length, 3);
  assert.equal(converged.queue[0].video_id, lastVideoId);
  assert.ok(!converged.queue.some(t => t.video_id === firstVideoId));
  assert.ok(converged.queue.some(t => t.video_id === 'q4'));

  // Legacy QUEUE_CHANGED base_revision conflict guard still works as expected
  b.send('QUEUE_CHANGED', { queue: [], base_revision: q3.queue_revision });
  assert.equal((await b.read('ERROR')).code, 'QUEUE_CONFLICT');

  // 6. Atomic QUEUE_PLAY_NOW jumps straight to item and broadcasts PLAYBACK_STATE + QUEUE_UPDATE
  const q4ItemId = converged.queue.find(t => t.video_id === 'q4').item_id;
  host.send('QUEUE_PLAY_NOW', { item_id: q4ItemId });
  let pb = (await a.read('PLAYBACK_STATE', p => p.playback.current_track?.video_id === 'q4', 'QUEUE_PLAY_NOW playback')).playback;
  assert.equal(pb.current_track.video_id, 'q4');
  const qAfterJump = await a.read(
    'QUEUE_UPDATE',
    p => p.queue_revision === converged.queue_revision + 1 && !p.queue.some(t => t.video_id === 'q4'),
    'QUEUE_PLAY_NOW queue'
  );
  assert.equal(qAfterJump.queue.length, 2);

  // 7. Atomic QUEUE_ADVANCE succeeds even if another user appended to queue tail (via expected_item_id)
  const expectedHeadId = qAfterJump.queue[0].item_id;
  const expectedHeadVid = qAfterJump.queue[0].video_id;
  d.send('QUEUE_ADD', { track: track('q5') });
  await host.read('QUEUE_UPDATE', p => p.queue_revision === qAfterJump.queue_revision + 1, 'q5 added');
  host.send('QUEUE_ADVANCE', {
    revision: pb.revision,
    queue_revision: qAfterJump.queue_revision, // stale rev, but head item_id still matches!
    expected_item_id: expectedHeadId,
  });
  pb = (await a.read('PLAYBACK_STATE', p => p.playback.current_track?.video_id === expectedHeadVid, 'QUEUE_ADVANCE playback')).playback;
  assert.equal(pb.current_track.video_id, expectedHeadVid);

  // 8. Seek & playback synchronization under simulated 350ms network latency
  host.send('SEEK', { position_ms: 15000 });
  pb = (await a.read('PLAYBACK_SYNC')).playback;
  await delay(350);
  assert.ok(pb.position_ms + (Date.now() - pb.server_timestamp_ms) >= 15300);

  a.send('PAUSE', { position_ms: 17777 });
  await host.read('PLAYBACK_STATE', p => !p.playback.is_playing);

  // 9. Zero-ghost reconnect with stable `client_id` + `resume_token` preserves Host ownership & creates ZERO duplicates!
  // First verify an attacker knowing `client_id` WITHOUT `resume_token` cannot hijack Host or kick Host.
  const spoofAttempt = await join(code, 'Spoofer', { client_id: hostClientId });
  assert.notEqual(spoofAttempt.snapshot.member_id, host.snapshot.member_id);
  assert.equal(spoofAttempt.snapshot.is_host, false);
  spoofAttempt.ws.close();
  await host.read('PARTICIPANT_LIST', p => p.members.length === 5);

  const hostReconnected = await join(code, 'Host', {
    client_id: hostClientId,
    resume_token: host.snapshot.resume_token,
  });
  assert.equal(hostReconnected.snapshot.member_id, host.snapshot.member_id);
  assert.equal(hostReconnected.snapshot.is_host, true);
  assert.equal(hostReconnected.snapshot.state.members.length, 5);
  assert.equal(hostReconnected.snapshot.state.playback.position_ms, 17777);

  // 9b. UPDATE_SETTINGS with room_name: null (legacy Windows serialization) must NOT wipe room_name
  hostReconnected.send('UPDATE_SETTINGS', { collaborative: false, allow_guest_queue: true, room_name: null });
  const afterSettings = await hostReconnected.read('ROOM_STATE', p => p.state.settings.collaborative === false);
  assert.equal(afterSettings.state.room_name, 'Ночной Synthwave');
  await b.read('ROOM_STATE', p => p.state.settings.collaborative === false);
  // Re-enable collaborative for remaining steps
  hostReconnected.send('UPDATE_SETTINGS', { collaborative: true });
  await hostReconnected.read('ROOM_STATE', p => p.state.settings.collaborative === true);
  await b.read('ROOM_STATE', p => p.state.settings.collaborative === true);

  // 9c. Reject SSRF/arbitrary URLs in video_id
  hostReconnected.send('QUEUE_ADD', {
    track: { video_id: 'http://127.0.0.1:8080/internal', title: 'Bad', artist: 'X', duration: 10 },
  });
  assert.equal((await hostReconnected.read('ERROR')).code, 'INVALID_PAYLOAD');

  // 9d. CLOSE_ROOM followed by immediate rejoin on same room code must recreate SQLite table cleanly
  const tempCode = (await (await worker.fetch('/api/rooms', { method: 'POST' })).json()).room_code;
  const tempHost = await join(tempCode, 'TempHost', { room_name: 'Temp Room' });
  tempHost.send('CLOSE_ROOM');
  await tempHost.read('ROOM_CLOSED');
  const rejoinedAfterClose = await join(tempCode, 'FreshHost', { room_name: 'Reborn Room' });
  assert.equal(rejoinedAfterClose.snapshot.state.room_name, 'Reborn Room');
  assert.equal(rejoinedAfterClose.snapshot.is_host, true);
  rejoinedAfterClose.ws.close();

  // 9e. Nonexistent room /info preview returns exists: false
  const missingInfo = await (await worker.fetch('/api/rooms/ZZZ-999')).json();
  assert.equal(missingInfo.exists, false);

  // 10. Rapid room switching: Dan opens a completely separate room cleanly
  const other = await join('OTHER', 'Dan', { client_id: 'dan_01' });
  assert.equal(other.snapshot.state.members.length, 1);
  assert.equal(other.snapshot.state.room_code, 'OTHER');

  // Clean up extra guests before testing zombie presence eviction (25s TTL)
  c.ws.close();
  d.ws.close();
  a.ws.close();
  await hostReconnected.read('PARTICIPANT_LIST', p => p.members.length === 2);

  // Transfer host explicitly to Bob
  hostReconnected.send('TRANSFER_HOST', { target_member_id: b.snapshot.member_id });
  const hostTransfer = await b.read('HOST_CHANGED');
  assert.equal(hostTransfer.host_id, b.snapshot.member_id);

  // Measure wire payloads at max queue capacity (100 tracks)
  b.send('QUEUE_CHANGED', { queue: Array.from({ length: 100 }, (_, i) => track(String(i))) });
  await hostReconnected.read('QUEUE_UPDATE', p => p.queue.length === 100);
  b.send('SYNC_REQUEST');
  const fullSnapshot = await b.read('ROOM_STATE');
  b.send('PAUSE', { position_ms: 1000 });
  const delta = await hostReconnected.read('PLAYBACK_STATE', p => p.playback.position_ms === 1000);
  t.diagnostic(
    `100-track room: snapshot ${Buffer.byteLength(JSON.stringify(fullSnapshot))} B, pause delta ${Buffer.byteLength(JSON.stringify(delta))} B`
  );

  // Keep Bob alive with heartbeats while hostReconnected stops sending heartbeats (TCP half-open simulation)
  b.send('PING', { client_ts: Date.now() });
  const timer = setInterval(() => b.send('PING', { client_ts: Date.now() }), 6000);
  try {
    await delay(27000);
    b.send('SYNC_REQUEST');
    const afterEvict = await b.read('ROOM_STATE');
    assert.deepEqual(
      afterEvict.state.members.map(m => m.id),
      [b.snapshot.member_id]
    );
    assert.equal(hostReconnected.ws.readyState, WebSocket.CLOSED);
  } finally {
    clearInterval(timer);
  }
});

test('workerd: Sona ConnectHub lifecycle, fallback handoff position, ownership claim, and security guards', { timeout: 30000 }, async t => {
  const worker = await unstable_dev('src/index.ts', {
    persist: false,
    local: true,
    logLevel: 'error',
    experimental: { disableExperimentalWarning: true, watch: false },
  });
  const sockets = [];
  t.after(async () => {
    for (const ws of sockets) {
      try { ws.close(); } catch {}
    }
    await worker.stop();
  });

  // Short weak pair keys (< 8 chars) must be rejected
  const shortRes = await worker.fetch('/ws/connect/ABCD');
  assert.equal(shortRes.status, 400);

  // Unexpected Origin header on WebSocket route must be rejected
  const badOrigin = await worker.fetch('/ws/connect/ABCD-EF23', {
    headers: { Origin: 'https://evil.example' },
  });
  assert.equal(badOrigin.status, 403);

  const pairRes = await worker.fetch('/api/connect/pair', { method: 'POST' });
  assert.equal(pairRes.status, 201);
  const { pair_key: pairKey } = await pairRes.json();

  const connectDev = async (params) => {
    const qs = new URLSearchParams(params);
    const ws = new WebSocket(`ws://${worker.address}:${worker.port}/ws/connect/${pairKey}?${qs.toString()}`);
    sockets.push(ws);
    const inbox = [];
    const events = new EventTarget();
    ws.onmessage = ({ data }) => {
      inbox.push(JSON.parse(data));
      events.dispatchEvent(new Event('received'));
    };
    const read = async (type, accept = () => true, timeoutMs = 5000) => {
      const signal = AbortSignal.timeout(timeoutMs);
      for (;;) {
        const idx = inbox.findIndex(e => e.type === type && accept(e));
        if (idx >= 0) return inbox.splice(idx, 1)[0];
        await once(events, 'received', { signal });
      }
    };
    const initial = await read('CONNECT_STATE');
    return {
      ws,
      initial,
      read,
      send(obj) {
        ws.send(JSON.stringify(obj));
      },
    };
  };

  const pc = await connectDev({ device_id: 'pc_01', name: 'Windows PC', platform: 'windows' });
  assert.equal(pc.initial.self_device_id, 'pc_01');
  assert.ok(typeof pc.initial.resume_token === 'string' && pc.initial.resume_token.length > 0);

  const phone = await connectDev({ device_id: 'phone_01', name: 'Android', platform: 'android' });
  await pc.read('CONNECT_STATE', m => m.devices.length === 2);

  // Spoofing pc_01 without resume_token must NOT kick pc_01
  const spoof = await connectDev({ device_id: 'pc_01', name: 'FakePC', platform: 'windows' });
  assert.notEqual(spoof.initial.self_device_id, 'pc_01');
  assert.equal(pc.ws.readyState, WebSocket.OPEN);
  spoof.ws.close();
  await pc.read('CONNECT_STATE', m => m.devices.length === 2);

  // TRANSFER_HERE with fallback playback when hub has no track yet must preserve position_ms (not overwrite to 0!)
  phone.send({
    type: 'TRANSFER_HERE',
    target_device_id: 'pc_01',
    auto_play: true,
    playback: {
      track: { video_id: 'dQw4w9WgXcQ', title: 'Track', artist: 'Artist', duration: 212 },
      position_ms: 88_500,
      duration_ms: 212_000,
    },
  });
  const handoff = await pc.read('ACTIVATE_HANDOFF');
  assert.equal(handoff.playback.track.video_id, 'dQw4w9WgXcQ');
  assert.equal(handoff.playback.position_ms, 88_500);

  // Claiming ownership via STATE_UPDATE with force_claim must broadcast new active_device_id BACK to sender too
  phone.send({
    type: 'STATE_UPDATE',
    force_claim: true,
    playback: {
      track: { video_id: 'abc12345678', title: 'Phone Track', artist: 'Artist', duration: 180 },
      is_playing: true,
      position_ms: 5000,
      duration_ms: 180_000,
      volume: 0.7,
    },
  });
  const phoneClaimState = await phone.read('CONNECT_STATE', m => m.active_device_id === 'phone_01');
  assert.equal(phoneClaimState.active_device_id, 'phone_01');
  await pc.read('PAUSE_HANDOFF');

  // COMMAND allowlist & SSRF sanitization
  pc.send({ type: 'COMMAND', command: 'EXEC_SHELL', payload: {} });
  const badCmdErr = await pc.read('ERROR');
  assert.match(badCmdErr.message, /Unsupported/i);

  pc.send({
    type: 'COMMAND',
    command: 'PLAY_TRACK',
    payload: { track: { video_id: 'http://127.0.0.1:9000/evil', title: 'Evil', artist: 'X' } },
  });
  const ssrfErr = await pc.read('ERROR');
  assert.match(ssrfErr.message, /Invalid/i);

  // Valid SET_VOLUME updates target device and relays REMOTE_COMMAND
  pc.send({ type: 'COMMAND', command: 'SET_VOLUME', payload: { volume: 0.45 } });
  const volCmd = await phone.read('REMOTE_COMMAND', m => m.command === 'SET_VOLUME');
  assert.equal(volCmd.payload.volume, 0.45);
});
