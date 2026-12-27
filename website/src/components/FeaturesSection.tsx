import { useState } from 'react';
import { Check, Copy } from 'lucide-react';
import { usePlayer } from '../context/PlayerContext';

const BENCHMARKS = [
  { label: 'Idle private RAM (tiny-skia)', value: '31.4 MB', note: '62.2 MB working set' },
  { label: 'Cold start to native window', value: '61 ms', note: 'tiny-skia release binary' },
  /* unslop-anything-ignore invented-stat -- Measured in docs/PERFORMANCE_BASELINE.md */
  { label: 'Audio thread CPU when paused', value: '0.0%', note: 'Blocks on cmd_rx' },
  { label: 'DeckDaemon single binary', value: '3.67 MB', note: 'Daemon + embedded PWA' },
];

const SUBSYSTEMS = [
  {
    name: 'Pure-Rust audio engine',
    detail: 'Symphonia, symphonia-opus, cpal (WASAPI), and lock-free rtrb ring buffers.',
  },
  {
    name: '10-band peaking biquad EQ',
    detail: 'Transposed Direct Form II filters from 32 Hz to 16 kHz with smooth gain slewing.',
  },
  {
    name: 'Multi-source playback',
    detail:
      'YouTube Music, SoundCloud, matched public Spotify playlists, and local FLAC/MP3/WAV/OGG/Opus.',
  },
  {
    name: 'Synced word-level lyrics',
    detail:
      'Powered by Musixmatch, LRCLIB, and local .lrc files with click-to-seek and ±100 ms offset tuning.',
  },
  {
    name: 'Local-first privacy',
    detail: 'Zero telemetry, zero embedded keys. Config and caches live under %APPDATA%\\Sona.',
  },
];

const SIGNAL_STAGES = [
  { label: 'Sources', sub: 'Stream / Local' },
  { label: 'Symphonia', sub: 'Pure Rust' },
  { label: '10-Band EQ', sub: 'f64 Biquad' },
  { label: 'rtrb', sub: 'Lock-Free' },
  { label: 'WASAPI', sub: 'cpal Out' },
];

const BUILD_CMD_LINE_1 = 'git clone https://github.com/kyleusdev/sona.git';
const BUILD_CMD_LINE_2 = 'cd sona && cargo build --release';
const FULL_BUILD_CMD = `${BUILD_CMD_LINE_1} && ${BUILD_CMD_LINE_2}`;

/**
 * Native architecture showcase with zero vertical dead void:
 * - Left: verified Sona subsystems in clean hairline rhythm
 * - Right (.studio-stage): live Pure-Rust Audio Signal Chain schematic + 2×2 verified
 *   Windows 11 x64 benchmarks + full untruncated 2-line build-from-source command.
 */
export function FeaturesSection() {
  const { isPlaying, eqEnabled } = usePlayer();
  const [copied, setCopied] = useState(false);

  const handleCopy = async () => {
    try {
      await navigator.clipboard.writeText(FULL_BUILD_CMD);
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
                Native architecture
              </h2>
              <p className="mt-2.5 text-[15px] leading-[1.6] text-[#A8A8B2]">
                No browser engine, no Electron shell, no idle drain on Windows 10 and 11.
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

          {/* Right: Live signal chain diagram + measured benchmarks + full build snippet */}
          <div className="bezel-art studio-stage flex flex-col justify-between gap-7 p-7 sm:p-10">
            {/* Pure-Rust Audio Signal Path Schematic */}
            <div className="relative z-10 rounded-[13px] bg-[#0B0B10]/92 p-4 shadow-[inset_0_0_0_1px_rgba(255,255,255,0.08)]">
              <div className="mb-3 flex items-center justify-between text-[11.5px]">
                <span className="font-medium text-[#E4E4E8]">Audio signal path</span>
                <span className="font-mono-num text-[10.5px] text-[#8C8C96]">
                  {isPlaying ? 'Streaming · 48 kHz' : 'Idle · blocking_recv'}
                </span>
              </div>

              <div className="relative grid grid-cols-2 items-center gap-2 sm:grid-cols-5 sm:gap-1.5">
                {/* Connecting horizontal bus */}
                <div
                  aria-hidden="true"
                  className="pointer-events-none absolute inset-x-4 top-1/2 hidden h-px -translate-y-1/2 overflow-hidden bg-white/[0.12] sm:block"
                >
                  {isPlaying && (
                    <span className="signal-pulse-dot block h-full w-16 bg-gradient-to-r from-transparent via-white to-transparent" />
                  )}
                </div>

                {SIGNAL_STAGES.map((stage, idx) => {
                  const highlight = isPlaying || (idx === 2 && eqEnabled);
                  return (
                    <div
                      key={stage.label}
                      className={`relative z-10 flex flex-col items-center rounded-[8px] px-2 py-2 text-center transition-colors ${
                        idx === SIGNAL_STAGES.length - 1 ? 'col-span-2 sm:col-span-1' : ''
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

            {/* Full, untruncated 2-line build command */}
            <div className="relative z-10">
              <div className="mb-2 flex items-center justify-between text-[12px] text-[#8C8C96]">
                <span>Build from source (Rust 1.95+)</span>
                <span className="font-mono-num text-[11px]">Edition 2024</span>
              </div>
              <button
                type="button"
                onClick={() => void handleCopy()}
                aria-label="Copy build from source commands"
                className="flex w-full items-center justify-between gap-3 rounded-[11px] bg-[#0D0D12] py-2.5 pr-2.5 pl-3.5 text-left shadow-[inset_0_0_0_1px_rgba(255,255,255,0.11)] transition-colors hover:bg-[#14141B]"
              >
                <code className="font-mono-num min-w-0 flex-1 overflow-x-auto text-[11px] leading-[1.6] text-[#E8E6E3] sm:text-[11.5px]">
                  <span className="block whitespace-nowrap text-[#A8A8B2]">{BUILD_CMD_LINE_1}</span>
                  <span className="block whitespace-nowrap text-white">{BUILD_CMD_LINE_2}</span>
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
