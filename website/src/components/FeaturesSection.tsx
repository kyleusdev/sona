import { useRef, useState } from 'react';
import { Check, Copy } from 'lucide-react';
import { usePlayer } from '../context/PlayerContext';
import { useSlidingIndicator } from '../hooks/useTasteMotion';

const BENCHMARKS = [
  { label: 'Idle private RAM (tiny-skia)', value: '31.4 MB', note: '62.2 MB working set' },
  { label: 'Cold start to native window', value: '61 ms', note: 'tiny-skia release binary' },
  /* unslop-anything-ignore invented-stat -- Measured in docs/PERFORMANCE_BASELINE.md */
  { label: 'Audio thread CPU when paused', value: '0.0%', note: 'Blocks on cmd_rx' },
  { label: 'DeckDaemon single binary', value: '3.67 MB', note: 'Daemon + embedded PWA' },
];

const SUBSYSTEMS = [
  {
    name: 'Pure-Rust Windows engine',
    detail:
      'Symphonia, symphonia-opus, WASAPI, lock-free rtrb ring buffers, and Stage 0 native InnerTube resolution.',
  },
  {
    name: '64-bit DSP on Windows & Android',
    detail:
      '10-band peaking biquad EQ (32 Hz–16 kHz), 8D/16D circular spatial panner, stereo reverb, and -0.25 dBFS true-peak limiter.',
  },
  {
    name: 'Sona Connect & Wi-Fi auto-pairing',
    detail:
      'Zero-config UDP 41877 LAN discovery and Cloudflare ConnectHub WebSockets for live PC ⇄ Android handoff.',
  },
  {
    name: 'Multi-source & offline playback',
    detail:
      'YouTube Music, SoundCloud, matched public Spotify playlists, local FLAC/Opus folders, and segmented offline downloads on Android.',
  },
  {
    name: 'Local-first privacy',
    detail:
      'Zero telemetry, zero embedded keys. Config and caches stay local under %APPDATA%\\Sona or Android app storage.',
  },
];

const SIGNAL_CHAINS = {
  windows: [
    { label: 'Sources', sub: 'YTM / FLAC' },
    { label: 'Symphonia', sub: 'Pure Rust' },
    { label: '64-bit DSP', sub: 'EQ · Spatial' },
    { label: 'rtrb', sub: 'Lock-Free' },
    { label: 'WASAPI', sub: 'cpal Out' },
  ],
  android: [
    { label: 'Sources', sub: 'YTM / Offline' },
    { label: 'Media3', sub: 'ExoPlayer' },
    { label: '64-bit DSP', sub: 'EQ · Reverb' },
    { label: 'Limiter', sub: '-0.25 dBFS' },
    { label: 'AudioTrack', sub: 'Android Out' },
  ],
} as const;

const BUILD_TARGETS = {
  windows: {
    label: 'Build Windows (Rust 1.95+)',
    tag: 'Edition 2024',
    line1: 'git clone https://github.com/kyleusdev/sona.git',
    line2: 'cd sona && cargo build --release',
  },
  android: {
    label: 'Build Android (Gradle · JDK 21)',
    tag: 'API 28–35',
    line1: 'git clone https://github.com/kyleusdev/sona.git',
    line2: 'cd sona/android && ./gradlew assembleRelease',
  },
} as const;

type PlatformKey = 'windows' | 'android';

/**
 * Shared native architecture showcase across Windows (Rust) and Android (Kotlin/Media3):
 * - Left: verified cross-platform subsystems
 * - Right (.studio-stage): live Windows / Android Audio Signal Chain schematic + measured
 *   Windows 11 x64 benchmarks + switchable build-from-source commands.
 */
export function FeaturesSection() {
  const { isPlaying, eqEnabled } = usePlayer();
  const [platform, setPlatform] = useState<PlatformKey>('windows');
  const [copied, setCopied] = useState(false);
  const tabRef = useRef<HTMLDivElement | null>(null);
  const pill = useSlidingIndicator(tabRef, platform);

  const stages = SIGNAL_CHAINS[platform];
  const build = BUILD_TARGETS[platform];
  const fullCmd = `${build.line1} && ${build.line2}`;

  const handleCopy = async () => {
    try {
      await navigator.clipboard.writeText(fullCmd);
      setCopied(true);
      window.setTimeout(() => setCopied(false), 1800);
    } catch {
      // Clipboard unavailable
    }
  };

  return (
    <section id="features" className="scroll-mt-20 py-20 md:py-24">
      <div className="wrap-wide">
        <div data-taste-enter="scale" className="bezel-card grid grid-cols-1 gap-2 lg:grid-cols-2">
          {/* Left: Verified subsystem breakdown */}
          <div className="flex flex-col justify-between p-7 sm:p-10">
            <div>
              <h2 className="text-[clamp(1.85rem,3.2vw,2.5rem)] font-medium leading-[1.06] tracking-[-0.035em] text-white">
                Shared audio architecture
              </h2>
              <p className="mt-2.5 text-[15px] leading-[1.6] text-[#A8A8B2]">
                Native engines on both Windows and Android — no Electron shell, no WebView wrapper,
                and the same 64-bit DSP math on every device.
              </p>

              <ul className="mt-7 divide-y divide-white/[0.07]">
                {SUBSYSTEMS.map((s) => (
                  <li key={s.name} className="py-3.5 first:pt-0 last:pb-0">
                    <div className="text-[14.5px] font-medium text-[#F5F5F7]">{s.name}</div>
                    <div className="mt-0.5 text-[13px] leading-[1.52] text-[#8C8C96]">
                      {s.detail}
                    </div>
                  </li>
                ))}
              </ul>
            </div>
          </div>

          {/* Right: Live signal chain diagram + measured benchmarks + build commands */}
          <div className="bezel-art studio-stage flex flex-col justify-between gap-7 p-7 sm:p-10">
            {/* Switchable Windows / Android Audio Signal Path Schematic */}
            <div className="relative z-10 rounded-[13px] bg-[#0B0B10]/92 p-4 shadow-[inset_0_0_0_1px_rgba(255,255,255,0.08)]">
              <div className="mb-3 flex flex-wrap items-center justify-between gap-2 text-[11.5px]">
                <div
                  ref={tabRef}
                  role="tablist"
                  aria-label="Audio signal path platform"
                  className="relative inline-flex rounded-[7px] bg-white/[0.05] p-0.5 text-[11px]"
                >
                  {pill.ready && (
                    <span
                      aria-hidden="true"
                      className="taste-tab-pill rounded-[5px] bg-white/[0.15]"
                      style={{
                        width: pill.w,
                        height: pill.h,
                        transform: `translate3d(${pill.x}px, ${pill.y}px, 0)`,
                      }}
                    />
                  )}
                  {(
                    [
                      ['windows', 'Windows · Rust'],
                      ['android', 'Android · Media3'],
                    ] as const
                  ).map(([id, label]) => {
                    const active = platform === id;
                    return (
                      <button
                        key={id}
                        role="tab"
                        type="button"
                        aria-selected={active}
                        data-tab-active={active ? 'true' : 'false'}
                        onClick={() => setPlatform(id)}
                        className={`relative z-10 rounded-[5px] px-2.5 py-0.5 font-medium transition-colors duration-200 ${
                          active ? 'text-white' : 'text-[#8C8C96] hover:text-white'
                        }`}
                      >
                        {label}
                      </button>
                    );
                  })}
                </div>

                <span className="font-mono-num text-[10.5px] text-[#8C8C96]">
                  {isPlaying
                    ? 'Streaming · 48 kHz'
                    : platform === 'windows'
                      ? 'Idle · blocking_recv'
                      : 'Idle · Bit-exact bypass'}
                </span>
              </div>

              <div className="relative grid grid-cols-2 items-center gap-2 sm:grid-cols-5 sm:gap-1.5">
                <div
                  aria-hidden="true"
                  className="pointer-events-none absolute inset-x-4 top-1/2 hidden h-px -translate-y-1/2 overflow-hidden bg-white/[0.12] sm:block"
                >
                  {isPlaying && (
                    <span className="signal-pulse-dot block h-full w-16 bg-gradient-to-r from-transparent via-white to-transparent" />
                  )}
                </div>

                {stages.map((stage, idx) => {
                  const highlight = isPlaying || (idx === 2 && eqEnabled);
                  return (
                    <div
                      key={stage.label}
                      className={`relative z-10 flex flex-col items-center rounded-[8px] px-2 py-2 text-center transition-colors ${
                        idx === stages.length - 1 ? 'col-span-2 sm:col-span-1' : ''
                      } ${
                        highlight
                          ? 'bg-[#16161D] shadow-[inset_0_0_0_1px_rgba(255,255,255,0.16)]'
                          : 'bg-[#111116] shadow-[inset_0_0_0_1px_rgba(255,255,255,0.08)]'
                      }`}
                    >
                      <span className="whitespace-nowrap text-[11px] font-medium text-[#F5F5F7]">
                        {stage.label}
                      </span>
                      <span className="font-mono-num mt-0.5 whitespace-nowrap text-[9.5px] text-[#8C8C96] sm:text-[9px]">
                        {stage.sub}
                      </span>
                    </div>
                  );
                })}
              </div>
            </div>

            {/* Verified Windows 11 x64 Benchmarks */}
            <div className="relative z-10">
              <div className="text-[12.5px] font-medium text-[#A8A8B2]">
                Measured on Windows 11 x64 release builds
              </div>

              <dl className="mt-4 grid grid-cols-1 gap-x-6 gap-y-5 sm:grid-cols-2">
                {BENCHMARKS.map((b) => (
                  <div key={b.label} className="border-t border-white/[0.08] pt-3.5">
                    <dt className="text-[12px] text-[#A8A8B2]">{b.label}</dt>
                    <dd
                      data-count-up
                      className="font-mono-num mt-1 text-[27px] font-medium tracking-[-0.03em] text-white"
                    >
                      {b.value}
                    </dd>
                    <p className="mt-0.5 text-[11px] text-[#8C8C96]">{b.note}</p>
                  </div>
                ))}
              </dl>
            </div>

            {/* Full, untruncated 2-line build command (Windows or Android) */}
            <div className="relative z-10">
              <div className="mb-2 flex items-center justify-between text-[12px] text-[#8C8C96]">
                <span>{build.label}</span>
                <span className="font-mono-num text-[11px]">{build.tag}</span>
              </div>
              <button
                type="button"
                onClick={() => void handleCopy()}
                aria-label="Copy build from source commands"
                className="flex w-full items-center justify-between gap-3 rounded-[11px] bg-[#0D0D12] py-2.5 pr-2.5 pl-3.5 text-left shadow-[inset_0_0_0_1px_rgba(255,255,255,0.11)] transition-colors hover:bg-[#14141B]"
              >
                <code className="font-mono-num min-w-0 flex-1 overflow-x-auto text-[11px] leading-[1.6] text-[#E8E6E3] sm:text-[11.5px]">
                  <span className="block whitespace-nowrap text-[#A8A8B2]">{build.line1}</span>
                  <span className="block whitespace-nowrap text-white">{build.line2}</span>
                </code>
                <span className="flex h-8 w-8 shrink-0 items-center justify-center rounded-[7px] bg-white/[0.08] text-white">
                  {copied ? (
                    <Check className="h-3.5 w-3.5 text-emerald-400" />
                  ) : (
                    <Copy className="h-3.5 w-3.5" />
                  )}
                </span>
              </button>
            </div>
          </div>
        </div>
      </div>
    </section>
  );
}
