import { useRef, useState } from 'react';
import {
  Check,
  Heart,
  Home,
  Laptop,
  Library,
  Pause,
  Play,
  Radio,
  Search,
  SkipBack,
  SkipForward,
  Sliders,
  Smartphone,
  Volume2,
  Wifi,
} from 'lucide-react';
import { usePlayer } from '../context/PlayerContext';
import { BUILTIN_PRESETS, formatTime } from '../data/demoTracks';
import { useSlidingIndicator } from '../hooks/useTasteMotion';
import { COVER_ART_META, CoverArt } from './CoverArt';
import { MiniBars } from './MiniBars';

type AndroidView = 'player' | 'connect' | 'sound';
type SpatialChoice = 'Off' | '8D' | '16D';
type ReverbChoice = 'Off' | 'Room' | 'Hall' | 'Atmosphere';

/**
 * Interactive Sona for Android (v1.2.2) live phone preview wired to PlayerContext:
 * - Now Playing with blurred cover backdrop, 120 Hz word-synced karaoke line, and AGSL Liquid Glass dock
 * - Sona Connect with Wi-Fi LAN auto-discovery (UDP 41877) and live PC ⇄ Android handoff
 * - Sound Panel sheet wired directly to the Web Audio 10-band EQ presets + Spatial / Reverb controls
 */
export function SonaAndroidPreview() {
  const {
    currentTrack,
    isPlaying,
    activeDevice,
    currentTimeSec,
    durationSec,
    volume,
    muted,
    likedIds,
    eqEnabled,
    eqPreset,
    miniBars,
    togglePlayPause,
    nextTrack,
    previousTrack,
    seekTo,
    setVolume,
    toggleLike,
    setEqEnabled,
    selectEqPreset,
    handoffTo,
  } = usePlayer();

  const [view, setView] = useState<AndroidView>('player');
  const [spatial, setSpatial] = useState<SpatialChoice>('Off');
  const [reverb, setReverb] = useState<ReverbChoice>('Off');
  const tabRef = useRef<HTMLDivElement | null>(null);
  const pill = useSlidingIndicator(tabRef, view);

  const coverMeta = COVER_ART_META[currentTrack.coverVariant];
  const progressPct = durationSec > 0 ? Math.min(100, (currentTimeSec / durationSec) * 100) : 0;
  const volPct = Math.round((muted ? 0 : volume) * 100);
  const liked = likedIds.has(currentTrack.id);

  // Pick the active synced lyric line for the 120 Hz karaoke preview
  const nowMs = currentTimeSec * 1000;
  const activeLyricIdx = (() => {
    let idx = 0;
    for (let i = 0; i < currentTrack.lyrics.length; i++) {
      if (nowMs >= currentTrack.lyrics[i].timestampMs) idx = i;
    }
    return idx;
  })();
  const currentLine = currentTrack.lyrics[activeLyricIdx];
  const nextLine = currentTrack.lyrics[activeLyricIdx + 1];

  return (
    <div className="relative z-10 flex w-full flex-col items-center">
      {/* External interactive mode switcher */}
      <div
        ref={tabRef}
        role="tablist"
        aria-label="Sona Android preview screens"
        className="relative mb-4 inline-flex items-center rounded-[9px] bg-[#0B0B10]/90 p-1 shadow-[inset_0_0_0_1px_rgba(255,255,255,0.09)]"
      >
        {pill.ready && (
          <span
            aria-hidden="true"
            className="taste-tab-pill rounded-[6px] bg-white/[0.14]"
            style={{
              width: pill.w,
              height: pill.h,
              transform: `translate3d(${pill.x}px, ${pill.y}px, 0)`,
            }}
          />
        )}
        {(
          [
            ['player', 'Now Playing'],
            ['connect', 'Sona Connect'],
            ['sound', 'Sound DSP'],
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
              className={`relative z-10 rounded-[6px] px-3 py-1 text-[11.5px] font-medium transition-colors duration-200 ${
                active ? 'text-white' : 'text-[#8C8C96] hover:text-white'
              }`}
            >
              {label}
            </button>
          );
        })}
      </div>

      {/* Sleek anodized Android hardware chassis */}
      <div className="relative w-full max-w-[308px] rounded-[34px] bg-[#14141A] p-[7px] shadow-[inset_0_1px_0_rgba(255,255,255,0.18),0_0_0_1px_rgba(255,255,255,0.1),0_32px_70px_-24px_rgba(0,0,0,0.96)]">
        <div className="relative flex h-[548px] flex-col overflow-hidden rounded-[28px] bg-[#09090D]">
          {/* Live blurred cover backdrop */}
          <div aria-hidden="true" className="pointer-events-none absolute inset-0 overflow-hidden">
            <img
              src={coverMeta.src}
              alt=""
              className="h-full w-full scale-125 object-cover opacity-[0.26] blur-2xl saturate-[0.8]"
            />
            <div
              className="absolute inset-0"
              style={{
                background: `linear-gradient(180deg, rgba(9,9,13,0.62) 0%, ${currentTrack.backdropTone}48 40%, rgba(9,9,13,0.95) 86%)`,
              }}
            />
          </div>

          {/* Android status bar + subtle camera cutout */}
          <div className="relative z-10 flex items-center justify-between px-5 pt-3 pb-2 text-[10.5px] font-medium text-[#F5F5F7]/80">
            <span className="font-mono-num">21:47</span>
            {/* unslop-anything-ignore status-dot -- Android hardware punch-hole camera cutout */}
            <span
              aria-hidden="true"
              className="h-[11px] w-[11px] rounded-full bg-[#050507] ring-1 ring-white/[0.08]"
            />
            <span className="inline-flex items-center gap-1.5 font-mono-num text-[10px]">
              <Wifi className="h-3 w-3" />
              <span>120Hz</span>
            </span>
          </div>

          {/* App header with new 4-petal Sona emblem */}
          <div className="relative z-10 flex items-center justify-between px-4 pb-2">
            <div className="flex items-center gap-2">
              <img
                src="./sona-logo.svg"
                alt=""
                width={15}
                height={15}
                className="h-[15px] w-[15px]"
              />
              <span className="text-[12.5px] font-semibold tracking-[-0.02em] text-white">
                Sona
              </span>
              <span className="font-mono-num text-[10px] text-[#A8A8B2]">v1.2.2</span>
            </div>
            <button
              type="button"
              onClick={() => setView(view === 'connect' ? 'player' : 'connect')}
              className="inline-flex items-center gap-1.5 rounded-full bg-white/[0.08] px-2.5 py-1 text-[10px] font-medium text-[#F5F5F7] ring-1 ring-white/[0.1] transition-colors hover:bg-white/[0.14]"
            >
              {activeDevice === 'android' ? (
                <>
                  <Smartphone className="h-3 w-3 text-emerald-400" />
                  <span>This phone</span>
                </>
              ) : (
                <>
                  <Laptop className="h-3 w-3 text-[#D4D4DC]" />
                  <span>PC active</span>
                </>
              )}
            </button>
          </div>

          {/* Screen body */}
          <div className="relative z-10 flex flex-1 flex-col justify-between px-4 pt-1 pb-3">
            {view === 'player' && (
              <div key="player" className="tab-swap flex flex-1 flex-col justify-between">
                {/* Cover + Title */}
                <div className="flex flex-col items-center">
                  <div className="aspect-square w-[166px] overflow-hidden rounded-[16px] shadow-[0_0_0_1px_rgba(255,255,255,0.14),0_18px_38px_rgba(0,0,0,0.75)]">
                    <CoverArt
                      variant={currentTrack.coverVariant}
                      title={currentTrack.title}
                      className="h-full w-full"
                    />
                  </div>

                  <div className="mt-3.5 flex w-full items-center justify-between gap-2">
                    <div className="min-w-0">
                      <div className="truncate text-[16px] font-semibold tracking-[-0.025em] text-white">
                        {currentTrack.title}
                      </div>
                      <div className="truncate text-[11.5px] text-[#F5F5F7]/70">
                        {currentTrack.artist} · {currentTrack.formatTag}
                      </div>
                    </div>
                    <button
                      type="button"
                      onClick={() => toggleLike(currentTrack.id)}
                      aria-label={liked ? `Unlike ${currentTrack.title}` : `Like ${currentTrack.title}`}
                      className="flex h-8 w-8 shrink-0 items-center justify-center rounded-full bg-white/[0.08] text-white transition-colors hover:bg-white/[0.15]"
                    >
                      <Heart className={`h-3.5 w-3.5 ${liked ? 'fill-white text-white' : ''}`} />
                    </button>
                  </div>
                </div>

                {/* Live 120 Hz Karaoke Lyrics preview card */}
                <div className="mt-2.5 rounded-[12px] bg-black/38 px-3 py-2 ring-1 ring-white/[0.08]">
                  <div className="flex items-center justify-between text-[9.5px] text-[#8C8C96]">
                    <span>Karaoke lyrics</span>
                    <span className="font-mono-num">Word sync</span>
                  </div>
                  <p className="mt-1 line-clamp-1 text-[12px] font-medium text-white">
                    {currentLine?.text}
                  </p>
                  {nextLine && (
                    <p className="mt-0.5 line-clamp-1 text-[10.5px] text-[#F5F5F7]/42">
                      {nextLine.text}
                    </p>
                  )}
                </div>

                {/* Seek + Transport */}
                <div className="mt-2.5">
                  <div className="flex items-center gap-2">
                    <span className="font-mono-num w-7 text-[9.5px] text-[#A8A8B2]">
                      {formatTime(currentTimeSec)}
                    </span>
                    <input
                      type="range"
                      min={0}
                      max={durationSec}
                      step={0.1}
                      value={Math.min(durationSec, currentTimeSec)}
                      aria-label="Seek Android preview playback"
                      onChange={(e) => seekTo(Number(e.target.value))}
                      className="sona-slider flex-1"
                      style={{
                        background: `linear-gradient(to right, #F5F5F7 ${progressPct}%, rgba(255,255,255,0.2) ${progressPct}%)`,
                        borderRadius: '999px',
                        height: '3px',
                      }}
                    />
                    <span className="font-mono-num w-7 text-right text-[9.5px] text-[#A8A8B2]">
                      {formatTime(durationSec)}
                    </span>
                  </div>

                  <div className="mt-2.5 flex items-center justify-center gap-4">
                    <button
                      type="button"
                      onClick={previousTrack}
                      aria-label="Android previous track"
                      className="flex h-9 w-9 items-center justify-center rounded-full text-[#F5F5F7] transition-colors hover:bg-white/[0.1]"
                    >
                      <SkipBack className="h-4 w-4" />
                    </button>
                    <button
                      type="button"
                      onClick={togglePlayPause}
                      aria-label={isPlaying ? 'Pause Android preview' : 'Play Android preview'}
                      className="btn-primary flex h-11 w-11 items-center justify-center rounded-full bg-[#F5F5F7] text-[#09090B] hover:bg-white"
                    >
                      {isPlaying ? (
                        <Pause className="h-4 w-4 fill-current" />
                      ) : (
                        <Play className="h-4 w-4 translate-x-[1px] fill-current" />
                      )}
                    </button>
                    <button
                      type="button"
                      onClick={nextTrack}
                      aria-label="Android next track"
                      className="flex h-9 w-9 items-center justify-center rounded-full text-[#F5F5F7] transition-colors hover:bg-white/[0.1]"
                    >
                      <SkipForward className="h-4 w-4" />
                    </button>
                  </div>
                </div>
              </div>
            )}

            {view === 'connect' && (
              <div key="connect" className="tab-swap flex flex-1 flex-col justify-between py-1">
                <div>
                  <div className="flex items-center justify-between">
                    <span className="text-[14px] font-semibold text-white">Sona Connect</span>
                    <span className="font-mono-num rounded bg-white/[0.08] px-1.5 py-0.5 text-[9.5px] text-emerald-400">
                      Wi-Fi LAN
                    </span>
                  </div>
                  <p className="mt-1 text-[11px] leading-[1.45] text-[#A8A8B2]">
                    Auto-discovered via UDP 41877 multicast. Tap a device to transfer playback
                    mid-track.
                  </p>

                  <div className="mt-3 space-y-2">
                    <button
                      type="button"
                      onClick={() => handoffTo('windows')}
                      className={`flex w-full items-center gap-3 rounded-[13px] p-3 text-left transition-colors ${
                        activeDevice === 'windows'
                          ? 'bg-white/[0.13] ring-1 ring-white/[0.22]'
                          : 'bg-white/[0.045] ring-1 ring-white/[0.08] hover:bg-white/[0.08]'
                      }`}
                    >
                      <div className="flex h-9 w-9 shrink-0 items-center justify-center rounded-[9px] bg-white/[0.08] text-white">
                        <Laptop className="h-4 w-4" />
                      </div>
                      <div className="min-w-0 flex-1">
                        <div className="flex items-center gap-1.5 text-[12.5px] font-medium text-white">
                          <span>Windows PC</span>
                          {activeDevice === 'windows' && (
                            <MiniBars levels={miniBars} className="h-2.5 w-3" />
                          )}
                        </div>
                        <div className="font-mono-num text-[10px] text-[#A8A8B2]">
                          Sona Desktop · WASAPI
                        </div>
                      </div>
                      {activeDevice === 'windows' && <Check className="h-4 w-4 text-white" />}
                    </button>

                    <button
                      type="button"
                      onClick={() => handoffTo('android')}
                      className={`flex w-full items-center gap-3 rounded-[13px] p-3 text-left transition-colors ${
                        activeDevice === 'android'
                          ? 'bg-white/[0.13] ring-1 ring-white/[0.22]'
                          : 'bg-white/[0.045] ring-1 ring-white/[0.08] hover:bg-white/[0.08]'
                      }`}
                    >
                      <div className="flex h-9 w-9 shrink-0 items-center justify-center rounded-[9px] bg-white/[0.08] text-white">
                        <Smartphone className="h-4 w-4" />
                      </div>
                      <div className="min-w-0 flex-1">
                        <div className="flex items-center gap-1.5 text-[12.5px] font-medium text-white">
                          <span>Android Phone</span>
                          {activeDevice === 'android' && (
                            <MiniBars levels={miniBars} className="h-2.5 w-3" />
                          )}
                        </div>
                        <div className="font-mono-num text-[10px] text-[#A8A8B2]">
                          Media3 · 64-bit DSP
                        </div>
                      </div>
                      {activeDevice === 'android' && <Check className="h-4 w-4 text-white" />}
                    </button>
                  </div>
                </div>

                {/* Remote Volume + Handoff CTA */}
                <div className="space-y-3 rounded-[13px] bg-black/42 p-3 ring-1 ring-white/[0.08]">
                  <div className="flex items-center justify-between text-[11px] text-[#D4D4DC]">
                    <span className="inline-flex items-center gap-1.5">
                      <Volume2 className="h-3.5 w-3.5 text-[#A8A8B2]" />
                      Remote volume
                    </span>
                    <span className="font-mono-num text-white">{volPct}%</span>
                  </div>
                  <input
                    type="range"
                    min={0}
                    max={1}
                    step={0.01}
                    value={muted ? 0 : volume}
                    aria-label="Sona Connect remote volume"
                    onChange={(e) => setVolume(Number(e.target.value))}
                    className="sona-slider w-full"
                    style={{
                      background: `linear-gradient(to right, #F5F5F7 ${volPct}%, rgba(255,255,255,0.2) ${volPct}%)`,
                      borderRadius: '999px',
                      height: '3px',
                    }}
                  />
                  <button
                    type="button"
                    onClick={() => handoffTo(activeDevice === 'windows' ? 'android' : 'windows')}
                    className="btn-primary h-9 w-full rounded-[9px] bg-[#F5F5F7] text-[12px] font-semibold text-[#09090B] hover:bg-white"
                  >
                    {activeDevice === 'windows' ? 'Pull playback to phone' : 'Hand off to Windows PC'}
                  </button>
                </div>
              </div>
            )}

            {view === 'sound' && (
              <div key="sound" className="tab-swap flex flex-1 flex-col justify-between py-1">
                <div className="space-y-3">
                  <div className="flex items-center justify-between">
                    <div>
                      <div className="text-[14px] font-semibold text-white">Sound Panel</div>
                      <div className="font-mono-num text-[10px] text-[#8C8C96]">
                        64-bit ExoPlayer DSP · -0.25 dBFS
                      </div>
                    </div>
                    <button
                      type="button"
                      role="switch"
                      aria-checked={eqEnabled}
                      aria-label="Toggle 10-band equalizer"
                      onClick={() => setEqEnabled(!eqEnabled)}
                      className={`flex h-5 w-9 items-center rounded-full p-0.5 transition-colors ${
                        eqEnabled ? 'justify-end bg-white' : 'justify-start bg-white/20'
                      }`}
                    >
                      {/* unslop-anything-ignore status-dot -- Toggle thumb inside role="switch" */}
                      <span
                        aria-hidden="true"
                        className={`h-4 w-4 rounded-full ${eqEnabled ? 'bg-[#09090B]' : 'bg-[#A8A8B2]'}`}
                      />
                    </button>
                  </div>

                  {/* Live Web Audio EQ presets */}
                  <div>
                    <div className="mb-1.5 text-[10.5px] font-medium text-[#A8A8B2]">
                      10-Band Biquad EQ (live)
                    </div>
                    <div className="flex flex-wrap gap-1.5">
                      {BUILTIN_PRESETS.map((preset) => {
                        const selected = eqPreset === preset;
                        return (
                          <button
                            key={preset}
                            type="button"
                            onClick={() => selectEqPreset(preset)}
                            className={`rounded-[7px] px-2.5 py-1 text-[11px] font-medium transition-colors ${
                              selected
                                ? 'bg-[#F5F5F7] text-[#09090B]'
                                : 'bg-white/[0.06] text-[#D4D4DC] hover:bg-white/[0.12]'
                            }`}
                          >
                            {preset}
                          </button>
                        );
                      })}
                    </div>
                  </div>

                  {/* Circular Spatial Panner */}
                  <div>
                    <div className="mb-1.5 text-[10.5px] font-medium text-[#A8A8B2]">
                      Circular Spatial Panner
                    </div>
                    <div className="grid grid-cols-3 gap-1.5">
                      {(['Off', '8D', '16D'] as const).map((mode) => (
                        <button
                          key={mode}
                          type="button"
                          onClick={() => setSpatial(mode)}
                          className={`rounded-[7px] py-1.5 text-[11px] font-medium transition-colors ${
                            spatial === mode
                              ? 'bg-white/[0.16] text-white ring-1 ring-white/[0.2]'
                              : 'bg-white/[0.05] text-[#A8A8B2] hover:bg-white/[0.1]'
                          }`}
                        >
                          {mode}
                        </button>
                      ))}
                    </div>
                  </div>

                  {/* Schroeder Stereo Reverb */}
                  <div>
                    <div className="mb-1.5 text-[10.5px] font-medium text-[#A8A8B2]">
                      Stereo Reverb
                    </div>
                    <div className="grid grid-cols-2 gap-1.5">
                      {(['Off', 'Room', 'Hall', 'Atmosphere'] as const).map((preset) => (
                        <button
                          key={preset}
                          type="button"
                          onClick={() => setReverb(preset)}
                          className={`rounded-[7px] py-1.5 text-[11px] font-medium transition-colors ${
                            reverb === preset
                              ? 'bg-white/[0.16] text-white ring-1 ring-white/[0.2]'
                              : 'bg-white/[0.05] text-[#A8A8B2] hover:bg-white/[0.1]'
                          }`}
                        >
                          {preset}
                        </button>
                      ))}
                    </div>
                  </div>
                </div>

                <div className="flex items-center justify-between rounded-[10px] bg-black/40 px-3 py-2 text-[10.5px] text-[#A8A8B2] ring-1 ring-white/[0.08]">
                  <span>SmartShuffle</span>
                  <span className="font-mono-num text-white">4-artist spread</span>
                </div>
              </div>
            )}

            {/* Liquid Glass Floating Bottom Dock (mirrors FloatingDock.kt) */}
            <div className="liquid-glass-dock mt-3 flex items-center justify-around rounded-[18px] px-2 py-2">
              {(
                [
                  { id: 'player', label: 'Player', icon: Home },
                  { id: 'sound', label: 'DSP', icon: Sliders },
                  { id: 'connect', label: 'Connect', icon: Radio },
                ] as const
              ).map(({ id, label, icon: Icon }) => {
                const active = view === id;
                return (
                  <button
                    key={id}
                    type="button"
                    onClick={() => setView(id)}
                    className={`flex items-center gap-1.5 rounded-full px-3 py-1.5 text-[11px] font-medium transition-colors ${
                      active ? 'bg-white/[0.16] text-white' : 'text-[#A8A8B2] hover:text-white'
                    }`}
                  >
                    <Icon className="h-3.5 w-3.5" />
                    <span>{label}</span>
                  </button>
                );
              })}
              <span
                aria-hidden="true"
                className="hidden items-center gap-2 text-[#8C8C96]"
              >
                <Search className="h-3.5 w-3.5" />
                <Library className="h-3.5 w-3.5" />
              </span>
            </div>
          </div>
        </div>
      </div>
    </div>
  );
}
