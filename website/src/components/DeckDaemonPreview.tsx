import { useRef, useState } from 'react';
import {
  ArrowLeft,
  Bot,
  Cpu,
  Gamepad2,
  HeadphoneOff,
  Headphones,
  Mic,
  MicOff,
  Pause,
  Play,
  SkipBack,
  SkipForward,
  Sliders,
  Speaker,
  Terminal,
  Volume1,
  Volume2,
  VolumeX,
} from 'lucide-react';
import { usePlayer } from '../context/PlayerContext';
import { useSlidingIndicator } from '../hooks/useTasteMotion';
import { CoverArt } from './CoverArt';

type DeckProfileId = 'desk' | 'dev' | 'gaming';
const OUTPUTS = ['Headphones', 'Speakers', 'Monitor'] as const;

/**
 * Tactile 4×3 anodized hardware Stream Deck showcase wired live to Sona's player:
 * - Crisp square & 2×1 proportional tiles (never wide stretched rectangles)
 * - Live SMTC Media tile with real cover art, Discord Mic/Deafen, Nested WASAPI Mixer folder,
 *   System Telemetry (CPU/RAM/GPU), Master Volume fader, and Dev/AI + Gaming profile switching.
 */
export function DeckDaemonPreview() {
  const {
    currentTrack,
    isPlaying,
    volume,
    muted,
    togglePlayPause,
    nextTrack,
    previousTrack,
    setVolume,
    toggleMute,
  } = usePlayer();

  const [profile, setProfile] = useState<DeckProfileId>('desk');
  const [inMixer, setInMixer] = useState(false);
  const [micMuted, setMicMuted] = useState(false);
  const [deafened, setDeafened] = useState(false);
  const [outIdx, setOutIdx] = useState(0);
  const [toast, setToast] = useState<string | null>(null);
  const [appVols, setAppVols] = useState({ focused: 78, discord: 84 });
  const timerRef = useRef<number | null>(null);
  const profileTabRef = useRef<HTMLDivElement | null>(null);
  const profilePill = useSlidingIndicator(profileTabRef, profile);

  const flash = (msg: string) => {
    setToast(msg);
    if (timerRef.current !== null) window.clearTimeout(timerRef.current);
    timerRef.current = window.setTimeout(() => setToast(null), 1600);
  };

  const volPct = Math.round((muted ? 0 : volume) * 100);
  const VolIcon = muted || volPct === 0 ? VolumeX : volPct < 45 ? Volume1 : Volume2;

  return (
    <div className="relative z-10 w-full max-w-[500px] rounded-[18px] bg-[#0B0B10] p-3.5 shadow-[inset_0_1px_0_rgba(255,255,255,0.1),0_0_0_1px_rgba(255,255,255,0.08),0_28px_64px_-22px_rgba(0,0,0,0.92)]">
      {/* Compact profile & LAN bar */}
      <div className="mb-3 flex items-center justify-between px-0.5">
        <div
          ref={profileTabRef}
          role="tablist"
          aria-label="DeckDaemon profiles"
          className="relative inline-flex items-center gap-0.5 rounded-[7px] bg-white/[0.045] p-0.5"
        >
          {profilePill.ready && (
            <span
              aria-hidden="true"
              className="taste-tab-pill rounded-[5px] bg-white/[0.15]"
              style={{
                width: profilePill.w,
                height: profilePill.h,
                transform: `translate3d(${profilePill.x}px, ${profilePill.y}px, 0)`,
              }}
            />
          )}
          {(
            [
              ['desk', 'Desk'],
              ['dev', 'Dev / AI'],
              ['gaming', 'Gaming'],
            ] as const
          ).map(([id, label]) => {
            const active = profile === id;
            return (
              <button
                key={id}
                role="tab"
                type="button"
                aria-selected={active}
                data-tab-active={active ? 'true' : 'false'}
                onClick={() => {
                  setProfile(id);
                  setInMixer(false);
                }}
                className={`relative z-10 rounded-[5px] px-2.5 py-1 text-[11px] font-medium transition-colors duration-200 ${
                  active ? 'text-white' : 'text-[#8C8C96] hover:text-white'
                }`}
              >
                {label}
              </button>
            );
          })}
        </div>

        <span className="font-mono-num text-[10.5px] text-[#8C8C96]">
          {inMixer ? 'Desk / Mixer' : 'LAN :8787'}
        </span>
      </div>

      {/* Physical 4×3 proportional grid */}
      {profile === 'desk' && !inMixer && (
        <div key="desk" className="tab-swap grid grid-cols-4 gap-2">
          {/* Row 1: Mic | Deafen | SMTC Media (2×1) */}
          <button
            type="button"
            onClick={() => {
              setMicMuted((m) => !m);
              flash(!micMuted ? 'Discord: Mic muted' : 'Discord: Mic live');
            }}
            className={`deck-key flex aspect-square flex-col items-center justify-center gap-1 rounded-[12px] p-2 ${
              micMuted ? 'deck-key-alert' : ''
            }`}
          >
            {micMuted ? (
              <MicOff className="h-5 w-5 text-[#E11D48]" />
            ) : (
              <Mic className="h-5 w-5 text-[#F5F5F7]" />
            )}
            <span className="text-[11px] font-medium text-[#F5F5F7]">
              {micMuted ? 'Muted' : 'Mic'}
            </span>
          </button>

          <button
            type="button"
            onClick={() => {
              setDeafened((d) => !d);
              flash(!deafened ? 'Discord: Deafened' : 'Discord: Audio live');
            }}
            className={`deck-key flex aspect-square flex-col items-center justify-center gap-1 rounded-[12px] p-2 ${
              deafened ? 'deck-key-alert' : ''
            }`}
          >
            {deafened ? (
              <HeadphoneOff className="h-5 w-5 text-[#E11D48]" />
            ) : (
              <Headphones className="h-5 w-5 text-[#F5F5F7]" />
            )}
            <span className="text-[11px] font-medium text-[#F5F5F7]">Deafen</span>
          </button>

          <div className="deck-key col-span-2 flex flex-col justify-between rounded-[12px] p-2.5">
            <div className="flex items-center gap-2.5">
              <div className="h-8 w-8 shrink-0 overflow-hidden rounded-[6px]">
                <CoverArt variant={currentTrack.coverVariant} className="h-full w-full" />
              </div>
              <div className="min-w-0 flex-1">
                <div className="truncate text-[11.5px] font-medium text-white">
                  {currentTrack.title}
                </div>
                <div className="truncate text-[9.5px] text-[#8C8C96]">
                  SMTC · {currentTrack.artist}
                </div>
              </div>
            </div>
            <div className="flex items-center gap-1.5">
              <button
                type="button"
                onClick={previousTrack}
                aria-label="Deck previous track"
                className="flex h-7 flex-1 items-center justify-center rounded-[6px] bg-white/[0.06] text-[#F5F5F7] hover:bg-white/[0.12]"
              >
                <SkipBack className="h-3.5 w-3.5" />
              </button>
              <button
                type="button"
                onClick={togglePlayPause}
                aria-label="Deck play or pause"
                className="flex h-7 flex-[1.2] items-center justify-center rounded-[6px] bg-[#F5F5F7] text-[#09090B] hover:bg-white"
              >
                {isPlaying ? (
                  <Pause className="h-3.5 w-3.5 fill-current" />
                ) : (
                  <Play className="h-3.5 w-3.5 fill-current" />
                )}
              </button>
              <button
                type="button"
                onClick={nextTrack}
                aria-label="Deck next track"
                className="flex h-7 flex-1 items-center justify-center rounded-[6px] bg-white/[0.06] text-[#F5F5F7] hover:bg-white/[0.12]"
              >
                <SkipForward className="h-3.5 w-3.5" />
              </button>
            </div>
          </div>

          {/* Row 2: Mixer Folder | Output Switch | System Telemetry (2×1) */}
          <button
            type="button"
            onClick={() => setInMixer(true)}
            className="deck-key flex aspect-square flex-col items-center justify-center gap-1 rounded-[12px] p-2"
          >
            <Sliders className="h-5 w-5 text-[#F5F5F7]" />
            <span className="text-[11px] font-medium text-[#F5F5F7]">Mixer</span>
          </button>

          <button
            type="button"
            onClick={() => {
              const next = (outIdx + 1) % OUTPUTS.length;
              setOutIdx(next);
              flash(`Audio output: ${OUTPUTS[next]}`);
            }}
            className="deck-key flex aspect-square flex-col items-center justify-center gap-1 rounded-[12px] p-2"
          >
            <Speaker className="h-5 w-5 text-[#F5F5F7]" />
            <span className="max-w-full truncate text-[10.5px] font-medium text-[#F5F5F7]">
              {OUTPUTS[outIdx]}
            </span>
          </button>

          <div className="deck-key col-span-2 flex flex-col justify-between rounded-[12px] p-2.5">
            <div className="flex items-center justify-between text-[10px] text-[#A8A8B2]">
              <span className="inline-flex items-center gap-1">
                <Cpu className="h-3 w-3" />
                System
              </span>
              <span className="font-mono-num hidden text-[9.5px] text-[#8C8C96] sm:inline">
                NVML · PDH
              </span>
            </div>
            <div className="grid grid-cols-3 gap-1.5 font-mono-num sm:gap-2">
              {/* unslop-anything-ignore invented-stat -- Interactive Stream Deck telemetry preview */}
              {[
                ['CPU', '18%', 0.18],
                ['RAM', '11G', 0.36],
                ['GPU', '42%', 0.42],
              ].map(([label, val, ratio]) => (
                <div key={String(label)} className="min-w-0">
                  <div className="text-[9px] text-[#8C8C96]">{label}</div>
                  <div className="truncate text-[11px] font-medium text-white sm:text-[12.5px]">
                    {val}
                  </div>
                  <div className="mt-1 h-[2px] w-full overflow-hidden rounded-full bg-white/[0.1]">
                    <div
                      className="h-full w-full origin-left bg-[#F5F5F7]/80"
                      style={{ transform: `scaleX(${ratio})` }}
                    />
                  </div>
                </div>
              ))}
            </div>
          </div>

          {/* Row 3: Master Volume (2×1) | Dev/AI | Gaming */}
          <div className="deck-key col-span-2 flex flex-col justify-between rounded-[12px] p-3">
            <div className="flex items-center justify-between text-[11px] text-[#A8A8B2]">
              <button
                type="button"
                onClick={toggleMute}
                aria-label="Toggle master mute"
                className="inline-flex items-center gap-1.5 text-[#F5F5F7]"
              >
                <VolIcon className="h-3.5 w-3.5" />
                <span>Master</span>
              </button>
              <span className="font-mono-num text-[#F5F5F7]">{muted ? 'MUTE' : `${volPct}%`}</span>
            </div>
            <input
              type="range"
              min={0}
              max={1}
              step={0.01}
              value={muted ? 0 : volume}
              aria-label="Deck master volume"
              onChange={(e) => setVolume(Number(e.target.value))}
              className="sona-slider w-full"
              style={{
                background: `linear-gradient(to right, #F5F5F7 ${volPct}%, rgba(255,255,255,0.18) ${volPct}%)`,
                borderRadius: '999px',
                height: '3px',
              }}
            />
          </div>

          <button
            type="button"
            onClick={() => setProfile('dev')}
            className="deck-key flex aspect-square flex-col items-center justify-center gap-1 rounded-[12px] p-2"
          >
            <Bot className="h-5 w-5 text-[#F5F5F7]" />
            <span className="text-[11px] font-medium text-[#F5F5F7]">Dev / AI</span>
          </button>

          <button
            type="button"
            onClick={() => setProfile('gaming')}
            className="deck-key flex aspect-square flex-col items-center justify-center gap-1 rounded-[12px] p-2"
          >
            <Gamepad2 className="h-5 w-5 text-[#F5F5F7]" />
            <span className="text-[11px] font-medium text-[#F5F5F7]">Gaming</span>
          </button>
        </div>
      )}

      {/* Nested WASAPI Per-App Mixer folder (auto Back tile in slot 0,0) */}
      {profile === 'desk' && inMixer && (
        <div key="mixer" className="tab-swap grid grid-cols-3 gap-2">
          <button
            type="button"
            onClick={() => setInMixer(false)}
            className="deck-key flex aspect-square flex-col items-center justify-center gap-1.5 rounded-[12px] p-3"
          >
            <ArrowLeft className="h-5 w-5 text-white" />
            <span className="text-[11.5px] font-medium text-white">Back</span>
          </button>

          {(
            [
              ['focused', 'Focused App'],
              ['discord', 'Discord.exe'],
            ] as const
          ).map(([key, label]) => (
            <div
              key={key}
              className="deck-key flex aspect-square flex-col justify-between rounded-[12px] p-3"
            >
              <span className="truncate text-[11px] font-medium text-white">{label}</span>
              <span className="font-mono-num text-[18px] font-medium text-white">
                {appVols[key]}%
              </span>
              <input
                type="range"
                min={0}
                max={100}
                value={appVols[key]}
                aria-label={`${label} volume`}
                onChange={(e) => setAppVols((prev) => ({ ...prev, [key]: Number(e.target.value) }))}
                className="sona-slider w-full"
                style={{
                  background: `linear-gradient(to right, #F5F5F7 ${appVols[key]}%, rgba(255,255,255,0.18) ${appVols[key]}%)`,
                  borderRadius: '999px',
                  height: '3px',
                }}
              />
            </div>
          ))}
        </div>
      )}

      {/* Dev / AI Profile */}
      {profile === 'dev' && (
        <div key="dev" className="tab-swap grid grid-cols-2 gap-2 sm:grid-cols-4">
          {[
            ['Antigravity', '38%', 'Running'],
            ['Claude Code', '24%', 'Idle'],
            ['Gemini CLI', '12%', 'Idle'],
            ['Back to Desk', '', 'Profile'],
          ].map(([name, val, sub]) => (
            <button
              key={name}
              type="button"
              onClick={() => {
                if (name === 'Back to Desk') setProfile('desk');
                else flash(`Refreshed ${name}`);
              }}
              className="deck-key flex aspect-square flex-col items-center justify-center gap-1 rounded-[12px] p-2.5 text-center"
            >
              {val ? (
                <span className="font-mono-num text-[18px] font-medium text-white">{val}</span>
              ) : (
                <ArrowLeft className="h-5 w-5 text-white" />
              )}
              <span className="text-[11px] font-medium text-[#F5F5F7]">{name}</span>
              <span className="font-mono-num text-[9.5px] text-[#8C8C96]">{sub}</span>
            </button>
          ))}
        </div>
      )}

      {/* Gaming Profile */}
      {profile === 'gaming' && (
        <div key="gaming" className="tab-swap grid grid-cols-4 gap-2">
          <div className="deck-key col-span-2 flex flex-col justify-between rounded-[12px] p-3.5">
            <div className="inline-flex items-center gap-1.5 text-[11px] text-[#A8A8B2]">
              <Cpu className="h-3.5 w-3.5" />
              Game Telemetry
            </div>
            <div className="mt-3 grid grid-cols-2 gap-3 font-mono-num">
              <div>
                <div className="text-[9.5px] text-[#8C8C96]">GPU</div>
                {/* unslop-anything-ignore invented-stat -- Interactive demo telemetry preview value */}
                <div className="text-[20px] font-medium text-white">42%</div>
              </div>
              <div>
                <div className="text-[9.5px] text-[#8C8C96]">CPU</div>
                {/* unslop-anything-ignore invented-stat -- Interactive demo telemetry preview value */}
                <div className="text-[20px] font-medium text-white">18%</div>
              </div>
            </div>
          </div>

          <button
            type="button"
            onClick={() => flash('Launched wt.exe')}
            className="deck-key flex aspect-square flex-col items-center justify-center gap-1 rounded-[12px] p-2"
          >
            <Terminal className="h-5 w-5 text-[#F5F5F7]" />
            <span className="text-[11px] font-medium text-[#F5F5F7]">Terminal</span>
          </button>

          <button
            type="button"
            onClick={() => setProfile('desk')}
            className="deck-key flex aspect-square flex-col items-center justify-center gap-1 rounded-[12px] p-2"
          >
            <ArrowLeft className="h-5 w-5 text-white" />
            <span className="text-[11px] font-medium text-white">Desk</span>
          </button>
        </div>
      )}

      {toast && (
        <div className="pointer-events-none absolute right-3 bottom-3 rounded-full bg-[#1C1C24] px-3 py-1 font-mono-num text-[10.5px] text-white shadow-[0_0_0_1px_rgba(255,255,255,0.14),0_8px_20px_rgba(0,0,0,0.7)]">
          {toast}
        </div>
      )}
    </div>
  );
}
