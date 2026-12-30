import { useRef, useState } from 'react';
import { ArrowUpRight, Check, Laptop, Play, Radio, Smartphone, Users } from 'lucide-react';
import { usePlayer } from '../context/PlayerContext';
import { formatTime } from '../data/demoTracks';
import { useSlidingIndicator } from '../hooks/useTasteMotion';
import { CoverArt } from './CoverArt';
import { DeckDaemonPreview } from './DeckDaemonPreview';
import { MiniBars } from './MiniBars';
import { GitHubIcon } from './Navbar';
import { SonaAndroidPreview } from './SonaAndroidPreview';

function SonaDesktopPreview() {
  const {
    tracks,
    currentTrack,
    isPlaying,
    activeDevice,
    miniBars,
    togglePlayPause,
    selectTrack,
    handoffTo,
  } = usePlayer();
  const [view, setView] = useState<'sources' | 'rooms'>('sources');
  const [guestQueue, setGuestQueue] = useState(true);
  const [roomTab, setRoomTab] = useState<'queue' | 'chat' | 'members'>('queue');
  const viewTabRef = useRef<HTMLDivElement | null>(null);
  const viewPill = useSlidingIndicator(viewTabRef, view);

  return (
    <div className="relative z-10 w-full max-w-[490px] overflow-hidden rounded-[16px] bg-[#0E0E13] shadow-[inset_0_1px_0_rgba(255,255,255,0.1),0_0_0_1px_rgba(255,255,255,0.08),0_28px_64px_-22px_rgba(0,0,0,0.92)]">
      {/* Window bar + interactive view switch */}
      <div className="flex items-center justify-between border-b border-white/[0.07] bg-[#0A0A0E] px-3.5 py-2.5">
        <div className="flex items-center gap-2">
          <img src="./sona-logo.svg" alt="" width={14} height={14} className="h-3.5 w-3.5" />
          <span className="text-[12px] font-medium text-[#F5F5F7]">Sona Desktop</span>
        </div>

        <div
          ref={viewTabRef}
          role="tablist"
          aria-label="Sona preview views"
          className="relative inline-flex rounded-[7px] bg-white/[0.05] p-0.5 text-[11px]"
        >
          {viewPill.ready && (
            <span
              aria-hidden="true"
              className="taste-tab-pill rounded-[5px] bg-white/[0.15]"
              style={{
                width: viewPill.w,
                height: viewPill.h,
                transform: `translate3d(${viewPill.x}px, ${viewPill.y}px, 0)`,
              }}
            />
          )}
          {(
            [
              ['sources', 'Sources'],
              ['rooms', 'Listen Together'],
            ] as const
          ).map(([id, label]) => {
            const active = view === id;
            return (
              <button
                key={id}
                role="tab"
                type="button"
                aria-selected={active}
                data-tab-active={active ? 'true' : 'false'}
                onClick={() => setView(id)}
                className={`relative z-10 rounded-[5px] px-2.5 py-0.5 font-medium transition-colors duration-200 ${
                  active ? 'text-white' : 'text-[#8C8C96] hover:text-white'
                }`}
              >
                {label}
              </button>
            );
          })}
        </div>
      </div>

      {view === 'sources' ? (
        <div key="sources" className="tab-swap p-4">
          <div className="mb-3 flex flex-wrap items-center gap-1.5 text-[10.5px]">
            {['YouTube Music', 'SoundCloud', 'Spotify match', 'Local FLAC'].map((src, i) => (
              <span
                key={src}
                className={`rounded-[6px] px-2 py-0.5 font-medium ${
                  i === 0 ? 'bg-white/[0.12] text-white' : 'bg-white/[0.045] text-[#A8A8B2]'
                }`}
              >
                {src}
              </span>
            ))}
          </div>

          <div className="divide-y divide-white/[0.06]">
            {tracks.map((track) => {
              const active = track.id === currentTrack.id;
              return (
                <button
                  key={track.id}
                  type="button"
                  onClick={() => selectTrack(track.id, true)}
                  className={`group flex w-full items-center gap-3 py-2.5 text-left transition-colors ${
                    active ? 'text-white' : 'text-[#D4D4DC] hover:text-white'
                  }`}
                >
                  <div className="relative h-9 w-9 shrink-0 overflow-hidden rounded-[7px]">
                    <CoverArt variant={track.coverVariant} className="h-full w-full" />
                    <div
                      className={`absolute inset-0 flex items-center justify-center bg-black/50 transition-opacity ${
                        active ? 'opacity-100' : 'opacity-0 group-hover:opacity-100'
                      }`}
                    >
                      {active ? (
                        <MiniBars levels={miniBars} className="h-2.5 w-3.5" />
                      ) : (
                        <Play className="h-3 w-3 fill-white text-white" />
                      )}
                    </div>
                  </div>

                  <div className="min-w-0 flex-1">
                    <div className="truncate text-[13px] font-medium text-white">{track.title}</div>
                    <div className="truncate text-[11px] text-[#8C8C96]">{track.artist}</div>
                  </div>

                  <span className="font-mono-num hidden rounded bg-white/[0.05] px-1.5 py-0.5 text-[10px] text-[#A8A8B2] sm:inline">
                    {track.sourceLabel}
                  </span>
                  <span className="font-mono-num text-[11px] text-[#8C8C96]">
                    {formatTime(track.durationSec)}
                  </span>
                </button>
              );
            })}
          </div>

          <div className="mt-3 flex items-center justify-between border-t border-white/[0.07] pt-3 text-[11px] text-[#8C8C96]">
            <button
              type="button"
              onClick={() => handoffTo(activeDevice === 'windows' ? 'android' : 'windows')}
              className="inline-flex items-center gap-1.5 text-[#D4D4DC] transition-colors hover:text-white"
            >
              {activeDevice === 'windows' ? (
                <>
                  <Laptop className="h-3.5 w-3.5 text-emerald-400" />
                  <span>Sona Connect · PC active</span>
                </>
              ) : (
                <>
                  <Smartphone className="h-3.5 w-3.5 text-emerald-400" />
                  <span>Sona Connect · Android active</span>
                </>
              )}
            </button>
            <span className="font-mono-num text-[#A8A8B2]">%APPDATA%\Sona</span>
          </div>
        </div>
      ) : (
        <div key="rooms" className="tab-swap p-4">
          <div className="flex items-center gap-3 rounded-[10px] bg-white/[0.045] p-2.5">
            <div className="h-10 w-10 shrink-0 overflow-hidden rounded-[7px]">
              <CoverArt variant={currentTrack.coverVariant} className="h-full w-full" />
            </div>
            <div className="min-w-0 flex-1">
              <div className="flex items-center gap-2">
                <span className="truncate text-[13px] font-medium text-white">
                  {currentTrack.title}
                </span>
                <span className="font-mono-num text-[10px] text-emerald-400">Synced</span>
              </div>
              <div className="truncate text-[11px] text-[#A8A8B2]">
                Late Night Session · Cloudflare Durable Object
              </div>
            </div>
            <button
              type="button"
              onClick={togglePlayPause}
              className="btn-primary h-7 shrink-0 rounded-full bg-[#F5F5F7] px-3 text-[11.5px] font-semibold text-[#09090B]"
            >
              {isPlaying ? 'Pause' : 'Sync'}
            </button>
          </div>

          <div className="mt-3.5 flex gap-4 border-b border-white/[0.08] pb-2 text-[12px]">
            {(['queue', 'chat', 'members'] as const).map((tab) => (
              <button
                key={tab}
                type="button"
                onClick={() => setRoomTab(tab)}
                className={`pb-1 capitalize transition-colors ${
                  roomTab === tab
                    ? 'border-b border-white font-medium text-white'
                    : 'text-[#8C8C96] hover:text-white'
                }`}
              >
                {tab}
              </button>
            ))}
          </div>

          <div className="mt-2.5 min-h-[96px] space-y-1.5 text-[12px]">
            {roomTab === 'queue' &&
              ['Still Signal', 'Glass Corridor', 'After Midnight Rail'].map((t, i) => (
                <div key={t} className="flex items-center justify-between py-1 text-[#E4E4E8]">
                  <span>{t}</span>
                  <span className="font-mono-num text-[11px] text-[#8C8C96]">0{i + 1}</span>
                </div>
              ))}
            {roomTab === 'chat' && (
              <div className="space-y-2 py-1">
                <p className="text-[#A8A8B2]">
                  <span className="font-medium text-white">Alex:</span> RTT offset settled cleanly.
                </p>
                <p className="text-[#A8A8B2]">
                  <span className="font-medium text-white">Mira:</span> Queued Glass Corridor next.
                </p>
              </div>
            )}
            {roomTab === 'members' &&
              [
                ['You', 'Host'],
                ['Alex', '19 ms'],
                ['Mira', '28 ms'],
              ].map(([name, role]) => (
                <div key={name} className="flex items-center justify-between py-1 text-[#E4E4E8]">
                  <span className="inline-flex items-center gap-2">
                    <Users className="h-3.5 w-3.5 text-[#8C8C96]" />
                    {name}
                  </span>
                  <span className="font-mono-num text-[11px] text-[#8C8C96]">{role}</span>
                </div>
              ))}
          </div>

          <button
            type="button"
            role="switch"
            aria-checked={guestQueue}
            onClick={() => setGuestQueue((v) => !v)}
            className="mt-3 flex w-full items-center justify-between border-t border-white/[0.07] pt-3 text-[12px] text-[#A8A8B2]"
          >
            <span className="inline-flex items-center gap-1.5">
              <Radio className="h-3.5 w-3.5" />
              Guests can add tracks
            </span>
            <span
              className={`flex h-4 w-7 items-center rounded-full p-0.5 transition-colors ${
                guestQueue ? 'justify-end bg-white' : 'justify-start bg-white/20'
              }`}
            >
              {/* unslop-anything-ignore status-dot -- Toggle thumb inside role="switch" */}
              <span
                aria-hidden="true"
                className={`h-3 w-3 rounded-full ${guestQueue ? 'bg-[#09090B]' : 'bg-[#A8A8B2]'}`}
              />
            </span>
          </button>
        </div>
      )}
    </div>
  );
}

const SONA_DESKTOP_CAPABILITIES = [
  'Stage 0 pure-Rust InnerTube fast path (~330–650 ms) with yt-dlp fallback, SoundCloud, Spotify match & local FLAC up to 24-bit/192 kHz',
  '64-bit WASAPI DSP: Symphonia, lock-free rtrb, 10-band peaking biquad EQ, 8D/16D spatial panner, stereo reverb & EBU R128 loudness',
  'Dual-Kawase GPU glass blur, looping video backgrounds, 24 WCAG themes, word-synced lyrics & Cloudflare Listen Together rooms',
  'Native Windows 11 DWM chrome, SMTC, Discord RPC, tray controls, and Sona Connect PC ⇄ Android handoff',
];

const SONA_ANDROID_CAPABILITIES = [
  'Sona Connect + zero-config Wi-Fi auto-pairing (UDP 41877 multicast) for remote control and instant PC ⇄ Android handoff',
  'Real-time Android 13+ AGSL Liquid Glass floating dock & mini-player plus all 24 Sona themes ported 1:1 from desktop',
  'Custom 64-bit ExoPlayer DSP (SonaDspAudioProcessor): 10-band biquad EQ, 8D/16D circular spatial, stereo reverb & -0.25 dBFS limiter',
  '120 Hz word-synced karaoke lyrics, artist-spread SmartShuffle, segmented parallel offline downloads & Listen Together rooms',
];

const DECK_CAPABILITIES = [
  'Single 3.67 MB Windows executable embedding Rust daemon, tablet PWA, and Host Studio',
  'WASAPI master and per-app volume mixer with one-tap audio output switching',
  'Live Windows SMTC media controls, Discord local named-pipe IPC, and CPU/RAM/GPU telemetry',
  'AI Agent monitors for Antigravity, Claude Code, Gemini CLI, and OpenCode over LAN QR pairing',
];

/**
 * Three standalone native apps (Sona Windows, Sona Android, DeckDaemon Stream Deck)
 * presented in dual-surface architectural bezel frames with live synced product UIs.
 */
export function ProjectsSection() {
  return (
    <section id="projects" className="scroll-mt-20 py-20 md:py-28">
      <div className="wrap-wide">
        <div data-taste-enter="rise" className="mx-auto max-w-[660px] text-center">
          <h2 className="text-[clamp(2rem,3.8vw,3.1rem)] font-medium leading-[1.06] tracking-[-0.036em] text-[#F5F5F7]">
            Three native apps
          </h2>
          <p className="mt-3 text-[16px] leading-[1.6] text-[#F5F5F7]/68">
            Sona for Windows and Android pair directly over Wi-Fi via Sona Connect. Add DeckDaemon
            on your desk for hardware-grade macro and mixer control.
          </p>
        </div>

        <div className="mt-12 space-y-7">
          {/* App 1: Sona for Windows */}
          <article
            data-taste-enter="scale"
            data-enter-index="1"
            className="bezel-card bezel-card-interactive grid grid-cols-1 gap-2 lg:grid-cols-[1fr_1.06fr]"
          >
            <div className="flex flex-col justify-between p-7 sm:p-10">
              <div>
                <div className="flex items-center gap-2.5">
                  <span className="flex h-7 w-7 items-center justify-center rounded-[8px] bg-white/[0.06] ring-1 ring-white/[0.12]">
                    <img
                      src="./sona-logo.svg"
                      alt="Sona logo"
                      width={17}
                      height={17}
                      className="h-[17px] w-[17px]"
                    />
                  </span>
                  <span className="font-mono-num text-[12px] text-[#8C8C96]">
                    Windows 10 / 11 x64 · v1.0.0
                  </span>
                </div>

                <h3 className="mt-5 text-[28px] font-medium tracking-[-0.03em] text-white">
                  Sona for Windows
                </h3>
                <p className="mt-2.5 text-[15px] leading-[1.6] text-[#A8A8B2]">
                  A native desktop music player built in Rust with{' '}
                  <code className="font-mono-num text-[13.5px] text-white">iced 0.14</code> — fast
                  cold starts, zero WebView bloat, and local-first privacy.
                </p>

                <ul className="mt-5 space-y-2.5 border-t border-white/[0.08] pt-5 text-[13.5px] leading-[1.5] text-[#D4D4DC]">
                  {SONA_DESKTOP_CAPABILITIES.map((cap) => (
                    <li key={cap} className="flex items-start gap-2.5">
                      <Check className="mt-0.5 h-3.5 w-3.5 shrink-0 text-[#A8A8B2]" />
                      <span>{cap}</span>
                    </li>
                  ))}
                </ul>
              </div>

              <div className="mt-8 flex flex-wrap items-center gap-2.5">
                <a
                  href="https://github.com/kyleusdev/sona/releases"
                  target="_blank"
                  rel="noreferrer"
                  className="btn-primary inline-flex h-10 items-center gap-1.5 rounded-[10px] bg-[#F5F5F7] px-4 text-[13.5px] font-semibold text-[#09090B] hover:bg-white"
                >
                  <span>Download Windows</span>
                  <ArrowUpRight className="taste-arrow h-3.5 w-3.5" />
                </a>
                <a
                  href="https://github.com/kyleusdev/sona"
                  target="_blank"
                  rel="noreferrer"
                  className="btn-secondary inline-flex h-10 items-center gap-2 rounded-[10px] bg-white/[0.06] px-4 text-[13.5px] font-medium text-[#F5F5F7] shadow-[inset_0_0_0_1px_rgba(255,255,255,0.08)] hover:bg-white/[0.11]"
                >
                  <GitHubIcon className="h-3.5 w-3.5" />
                  <span>GitHub</span>
                </a>
              </div>
            </div>

            <div className="bezel-art studio-stage flex items-center justify-center p-6 sm:p-9">
              <SonaDesktopPreview />
            </div>
          </article>

          {/* App 2: Sona for Android */}
          <article
            id="android"
            data-taste-enter="scale"
            data-enter-index="2"
            className="bezel-card bezel-card-interactive grid grid-cols-1 gap-2 lg:grid-cols-[1.02fr_1fr]"
          >
            <div className="bezel-art studio-stage order-2 flex items-center justify-center p-6 sm:p-9 lg:order-1">
              <SonaAndroidPreview />
            </div>

            <div className="order-1 flex flex-col justify-between p-7 sm:p-10 lg:order-2">
              <div>
                <div className="flex items-center gap-2.5">
                  <span className="flex h-7 w-7 items-center justify-center rounded-[8px] bg-white/[0.06] ring-1 ring-white/[0.12]">
                    <img
                      src="./sona-logo.svg"
                      alt="Sona Android logo"
                      width={17}
                      height={17}
                      className="h-[17px] w-[17px]"
                    />
                  </span>
                  <span className="font-mono-num text-[12px] text-[#8C8C96]">
                    Android 9+ · v1.2.2
                  </span>
                </div>

                <h3 className="mt-5 text-[28px] font-medium tracking-[-0.03em] text-white">
                  Sona for Android
                </h3>
                <p className="mt-2.5 text-[15px] leading-[1.6] text-[#A8A8B2]">
                  Native mobile client written in Kotlin with{' '}
                  <code className="font-mono-num text-[13.5px] text-white">Jetpack Compose</code>{' '}
                  and Media3. Try switching devices in Sona Connect or changing the live EQ inside
                  the preview.
                </p>

                <ul className="mt-5 space-y-2.5 border-t border-white/[0.08] pt-5 text-[13.5px] leading-[1.5] text-[#D4D4DC]">
                  {SONA_ANDROID_CAPABILITIES.map((cap) => (
                    <li key={cap} className="flex items-start gap-2.5">
                      <Check className="mt-0.5 h-3.5 w-3.5 shrink-0 text-[#A8A8B2]" />
                      <span>{cap}</span>
                    </li>
                  ))}
                </ul>

                <dl className="mt-5 flex flex-wrap gap-x-6 gap-y-2 border-t border-white/[0.08] pt-4 text-[12.5px]">
                  <div>
                    <dt className="text-[#8C8C96]">UI engine</dt>
                    <dd className="font-mono-num font-medium text-white">Compose · AGSL</dd>
                  </div>
                  <div>
                    <dt className="text-[#8C8C96]">Audio DSP</dt>
                    <dd className="font-mono-num font-medium text-white">64-bit Media3</dd>
                  </div>
                  <div>
                    <dt className="text-[#8C8C96]">Auto-pair</dt>
                    <dd className="font-mono-num font-medium text-white">UDP 41877</dd>
                  </div>
                </dl>
              </div>

              <div className="mt-8 flex flex-wrap items-center gap-2.5">
                <a
                  href="https://github.com/kyleusdev/sona/releases"
                  target="_blank"
                  rel="noreferrer"
                  className="btn-primary inline-flex h-10 items-center gap-1.5 rounded-[10px] bg-[#F5F5F7] px-4 text-[13.5px] font-semibold text-[#09090B] hover:bg-white"
                >
                  <span>Download APK</span>
                  <ArrowUpRight className="taste-arrow h-3.5 w-3.5" />
                </a>
                <a
                  href="https://github.com/kyleusdev/sona/tree/main/android"
                  target="_blank"
                  rel="noreferrer"
                  className="btn-secondary inline-flex h-10 items-center gap-2 rounded-[10px] bg-white/[0.06] px-4 text-[13.5px] font-medium text-[#F5F5F7] shadow-[inset_0_0_0_1px_rgba(255,255,255,0.08)] hover:bg-white/[0.11]"
                >
                  <GitHubIcon className="h-3.5 w-3.5" />
                  <span>Android Source</span>
                </a>
              </div>
            </div>
          </article>

          {/* App 3: Stream Deck (DeckDaemon) */}
          <article
            data-taste-enter="scale"
            data-enter-index="3"
            className="bezel-card bezel-card-interactive grid grid-cols-1 gap-2 lg:grid-cols-[1fr_1.06fr]"
          >
            <div className="flex flex-col justify-between p-7 sm:p-10">
              <div>
                <div className="flex items-center gap-2.5">
                  <span className="flex h-7 w-7 items-center justify-center rounded-[8px] bg-[#1A1A21] p-0.5 ring-1 ring-white/[0.22] shadow-[0_2px_10px_rgba(0,0,0,0.6)]">
                    <img
                      src="./deckdaemon-logo.svg"
                      alt="DeckDaemon logo"
                      width={22}
                      height={22}
                      className="h-[22px] w-[22px] rounded-[5px]"
                    />
                  </span>
                  <span className="font-mono-num text-[12px] text-[#8C8C96]">
                    kyleusdev/rust-deck
                  </span>
                </div>

                <h3 className="mt-5 text-[28px] font-medium tracking-[-0.03em] text-white">
                  Stream Deck
                </h3>
                <p className="mt-2.5 text-[15px] leading-[1.6] text-[#A8A8B2]">
                  DeckDaemon turns any phone or tablet on your LAN into a zero-latency Windows
                  macro deck. Tap any tile on the live pad to control Sona’s player, toggle Discord
                  voice state, or drill into the Mixer folder.
                </p>

                <ul className="mt-5 space-y-2.5 border-t border-white/[0.08] pt-5 text-[13.5px] leading-[1.5] text-[#D4D4DC]">
                  {DECK_CAPABILITIES.map((cap) => (
                    <li key={cap} className="flex items-start gap-2.5">
                      <Check className="mt-0.5 h-3.5 w-3.5 shrink-0 text-[#A8A8B2]" />
                      <span>{cap}</span>
                    </li>
                  ))}
                </ul>

                <dl className="mt-5 flex flex-wrap gap-x-6 gap-y-2 border-t border-white/[0.08] pt-4 text-[12.5px]">
                  <div>
                    <dt className="text-[#8C8C96]">Binary</dt>
                    <dd data-count-up className="font-mono-num font-medium text-white">
                      3.67 MB
                    </dd>
                  </div>
                  <div>
                    <dt className="text-[#8C8C96]">Idle RAM</dt>
                    <dd data-count-up className="font-mono-num font-medium text-white">
                      25.1 MB
                    </dd>
                  </div>
                  <div>
                    <dt className="text-[#8C8C96]">WS latency</dt>
                    <dd data-count-up className="font-mono-num font-medium text-white">
                      0.15 ms
                    </dd>
                  </div>
                </dl>
              </div>

              <div className="mt-8 flex flex-wrap items-center gap-2.5">
                <a
                  href="https://github.com/kyleusdev/rust-deck"
                  target="_blank"
                  rel="noreferrer"
                  className="btn-primary inline-flex h-10 items-center gap-2 rounded-[10px] bg-[#F5F5F7] px-4 text-[13.5px] font-semibold text-[#09090B] hover:bg-white"
                >
                  <GitHubIcon className="h-3.5 w-3.5" />
                  <span>GitHub</span>
                </a>
                <a
                  href="https://github.com/kyleusdev/rust-deck/releases"
                  target="_blank"
                  rel="noreferrer"
                  className="btn-secondary inline-flex h-10 items-center gap-1 rounded-[10px] bg-white/[0.06] px-4 text-[13.5px] font-medium text-[#F5F5F7] shadow-[inset_0_0_0_1px_rgba(255,255,255,0.08)] hover:bg-white/[0.11]"
                >
                  <span>Releases</span>
                  <ArrowUpRight className="taste-arrow h-3.5 w-3.5 text-[#A8A8B2]" />
                </a>
              </div>
            </div>

            <div className="bezel-art studio-stage flex items-center justify-center p-5 sm:p-8">
              <DeckDaemonPreview />
            </div>
          </article>
        </div>
      </div>
    </section>
  );
}
