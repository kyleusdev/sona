import { useRef, useState } from 'react';
import {
  ChevronDown,
  ChevronUp,
  Heart,
  Pause,
  Play,
  Repeat,
  Repeat1,
  Shuffle,
  SkipBack,
  SkipForward,
  Volume1,
  Volume2,
  VolumeX,
} from 'lucide-react';
import { usePlayer } from '../context/PlayerContext';
import { formatTime } from '../data/demoTracks';
import { useSlidingIndicator } from '../hooks/useTasteMotion';
import { COVER_ART_META, CoverArt } from './CoverArt';
import { EqSplineCanvas } from './EqSplineCanvas';
import { MiniBars } from './MiniBars';
import { SyncedLyricsPanel } from './SyncedLyricsPanel';

type DemoTab = 'lyrics' | 'queue' | 'eq';

/**
 * Interactive fullscreen Sona player showcase inside a dual-surface bezel frame:
 * - Authentic blurred active album photograph behind an obsidian scrim (mirrors src/ui/lyrics_view.rs)
 * - Balanced 2-column stage with generous bottom padding above the transport dock
 * - Live Web Audio synth playback (explicitly labeled), synced word-by-word lyrics, queue, and 10-band EQ.
 */
export function InteractivePlayerDemo() {
  const {
    tracks,
    queueIds,
    currentTrack,
    isPlaying,
    currentTimeSec,
    durationSec,
    volume,
    muted,
    shuffle,
    repeat,
    speed,
    likedIds,
    miniBars,
    togglePlayPause,
    selectTrack,
    nextTrack,
    previousTrack,
    seekTo,
    setVolume,
    toggleMute,
    toggleShuffle,
    cycleRepeat,
    cycleSpeed,
    toggleLike,
    moveQueueItem,
  } = usePlayer();

  const [activeTab, setActiveTab] = useState<DemoTab>('lyrics');
  const tabListRef = useRef<HTMLDivElement | null>(null);
  const tabPill = useSlidingIndicator(tabListRef, activeTab);

  const progressPct = durationSec > 0 ? Math.min(100, (currentTimeSec / durationSec) * 100) : 0;
  const volPct = Math.round((muted ? 0 : volume) * 100);
  const currentLiked = likedIds.has(currentTrack.id);
  const coverMeta = COVER_ART_META[currentTrack.coverVariant];

  const orderedQueue = queueIds
    .map((id) => tracks.find((t) => t.id === id))
    .filter((t): t is NonNullable<typeof t> => t != null);

  const VolumeIcon = muted || volume <= 0.01 ? VolumeX : volume < 0.5 ? Volume1 : Volume2;

  return (
    <section id="demo" className="scroll-mt-20 py-20 md:py-24">
      <div className="wrap-wide">
        <div data-taste-enter="rise" className="mx-auto max-w-[640px] text-center">
          <h2 className="text-[clamp(2rem,3.6vw,2.9rem)] font-medium leading-[1.06] tracking-[-0.036em] text-[#F5F5F7]">
            Built to be listened to
          </h2>
          <p className="mt-3 text-[15.5px] leading-[1.58] text-[#F5F5F7]/68 md:text-[16.5px]">
            Try Sona’s fullscreen synced lyrics, playback queue, and 10-band biquad equalizer — the
            same 64-bit audio chain running on Windows and Android, live in your browser.
          </p>
        </div>

        {/* Framed Bezel Stage with live blurred album-art ambiance */}
        <div data-taste-enter="scale" data-enter-index="1" className="bezel-card mt-10">
          <div className="relative overflow-hidden rounded-[18px] bg-[#09090C]">
            {/* Blurred real album art backdrop + obsidian scrim */}
            <div aria-hidden="true" className="pointer-events-none absolute inset-0 overflow-hidden">
              <img
                src={coverMeta.src}
                alt=""
                className="h-full w-full scale-110 object-cover opacity-[0.26] blur-3xl saturate-[0.72] transition-opacity duration-700"
              />
              <div
                className="absolute inset-0"
                style={{
                  background: `radial-gradient(65% 85% at 22% 35%, ${currentTrack.backdropTone}66 0%, rgba(9, 9, 12, 0.84) 56%, rgba(8, 8, 11, 0.94) 100%)`,
                }}
              />
            </div>

            {/* Stage Header */}
            <div className="relative z-10 flex flex-wrap items-center justify-between gap-3 border-b border-white/[0.08] px-6 py-3.5 md:px-8">
              <div className="flex items-center gap-2.5 text-[13px] text-[#F5F5F7]/85">
                <MiniBars levels={miniBars} />
                <span className="font-medium">
                  {activeTab === 'lyrics'
                    ? 'Synced Lyrics'
                    : activeTab === 'queue'
                      ? 'Playback Queue'
                      : '10-Band Equalizer'}
                </span>
              </div>

              <div
                ref={tabListRef}
                role="tablist"
                aria-label="Player stage views"
                className="relative inline-flex items-center gap-1 rounded-[9px] bg-black/50 p-1 shadow-[inset_0_0_0_1px_rgba(255,255,255,0.09)]"
              >
                {tabPill.ready && (
                  <span
                    aria-hidden="true"
                    className="taste-tab-pill rounded-[6px] bg-[#F5F5F7]"
                    style={{
                      width: tabPill.w,
                      height: tabPill.h,
                      transform: `translate3d(${tabPill.x}px, ${tabPill.y}px, 0)`,
                    }}
                  />
                )}
                {(
                  [
                    ['lyrics', 'Lyrics'],
                    ['queue', `Queue (${orderedQueue.length})`],
                    ['eq', 'Equalizer'],
                  ] as const
                ).map(([tab, label]) => {
                  const active = activeTab === tab;
                  return (
                    <button
                      key={tab}
                      role="tab"
                      type="button"
                      aria-selected={active}
                      data-tab-active={active ? 'true' : 'false'}
                      onClick={() => setActiveTab(tab)}
                      className={`relative z-10 h-8 rounded-[6px] px-3.5 text-[12.5px] font-medium transition-colors duration-200 ${
                        active ? 'text-[#09090B]' : 'text-[#A8A8B2] hover:text-white'
                      }`}
                    >
                      {label}
                    </button>
                  );
                })}
              </div>
            </div>

            {/* Balanced 2-column stage with generous vertical clearance */}
            <div className="relative z-10 grid grid-cols-1 items-stretch gap-8 p-6 md:p-8 lg:h-[520px] lg:grid-cols-[312px_minmax(0,1fr)] lg:gap-10">
              {/* Left: Album Sleeve + Track Metadata + Track Switcher */}
              <div className="flex flex-col justify-between gap-5 pb-1">
                <div>
                  <div
                    key={currentTrack.id}
                    className="mx-auto aspect-square w-full max-w-[260px] overflow-hidden rounded-[14px] shadow-[0_0_0_1px_rgba(255,255,255,0.14),0_24px_54px_rgba(0,0,0,0.72)] transition-transform duration-500 lg:mx-0 lg:max-w-[264px]"
                    style={{ transform: isPlaying ? 'scale(1)' : 'scale(0.985)' }}
                  >
                    <CoverArt
                      variant={currentTrack.coverVariant}
                      title={currentTrack.title}
                      className="h-full w-full"
                    />
                  </div>

                  <div className="mt-5 flex items-start justify-between gap-3">
                    <div className="min-w-0">
                      <h3 className="truncate text-[20px] font-medium tracking-[-0.025em] text-white">
                        {currentTrack.title}
                      </h3>
                      <p className="mt-0.5 truncate text-[13.5px] text-[#F5F5F7]/72">
                        {currentTrack.artist} — {currentTrack.album}
                      </p>
                      <p className="font-mono-num mt-1 text-[11px] text-[#8C8C96]">
                        {currentTrack.formatTag}
                      </p>
                    </div>
                    <button
                      type="button"
                      onClick={() => toggleLike(currentTrack.id)}
                      aria-label={currentLiked ? 'Unlike current track' : 'Like current track'}
                      className="flex h-9 w-9 shrink-0 items-center justify-center rounded-[9px] bg-white/[0.08] text-white transition-colors hover:bg-white/[0.15] active:scale-95"
                    >
                      <Heart className={`h-4 w-4 ${currentLiked ? 'fill-white text-white' : ''}`} />
                    </button>
                  </div>
                </div>

                {/* Compact 2×2 track selector with crisp breathing air above transport divider */}
                <div className="grid grid-cols-2 gap-1.5 pt-1">
                  {tracks.map((track) => {
                    const active = track.id === currentTrack.id;
                    return (
                      <button
                        key={track.id}
                        type="button"
                        onClick={() => selectTrack(track.id, true)}
                        className={`truncate rounded-[8px] px-3 py-2 text-left text-[12px] font-medium transition-colors ${
                          active
                            ? 'bg-white/[0.15] text-white shadow-[inset_0_0_0_1px_rgba(255,255,255,0.12)]'
                            : 'bg-white/[0.045] text-[#F5F5F7]/68 hover:bg-white/[0.09] hover:text-white'
                        }`}
                      >
                        {track.title}
                      </button>
                    );
                  })}
                </div>
              </div>

              {/* Right: Full-height Synced Lyrics / Queue / 10-Band EQ */}
              <div className="flex min-h-[390px] flex-col rounded-[14px] bg-black/38 p-5 shadow-[inset_0_0_0_1px_rgba(255,255,255,0.07)] lg:h-full lg:min-h-0">
                {activeTab === 'lyrics' && (
                  <div key="lyrics" className="tab-swap flex h-full min-h-0 flex-col">
                    <SyncedLyricsPanel />
                  </div>
                )}

                {activeTab === 'queue' && (
                  <div key="queue" className="tab-swap flex h-full flex-col justify-between">
                    <div>
                      <div className="mb-3 flex items-center justify-between">
                        <span className="text-[14px] font-medium text-white">
                          Up next ({orderedQueue.length})
                        </span>
                        <span className="hidden text-[12px] text-[#A8A8B2] sm:inline">
                          Click to play or reorder
                        </span>
                      </div>

                      <div className="divide-y divide-white/[0.07]">
                        {orderedQueue.map((track, idx) => {
                          const isCurr = track.id === currentTrack.id;
                          const liked = likedIds.has(track.id);
                          return (
                            <div
                              key={track.id}
                              className={`flex items-center gap-3 py-3 ${
                                isCurr ? 'text-white' : 'text-[#D4D4DC]'
                              }`}
                            >
                              <button
                                type="button"
                                onClick={() => selectTrack(track.id, true)}
                                className="flex min-w-0 flex-1 items-center gap-3 text-left"
                              >
                                <div className="relative h-10 w-10 shrink-0 overflow-hidden rounded-[7px]">
                                  <CoverArt variant={track.coverVariant} className="h-full w-full" />
                                  {isCurr && (
                                    <div className="absolute inset-0 flex items-center justify-center bg-black/52">
                                      <MiniBars levels={miniBars} className="h-2.5 w-3.5" />
                                    </div>
                                  )}
                                </div>
                                <div className="min-w-0 flex-1">
                                  <div className="truncate text-[14px] font-medium text-white">
                                    {track.title}
                                  </div>
                                  <div className="truncate text-[12px] text-[#A8A8B2]">
                                    {track.artist}
                                  </div>
                                </div>
                              </button>

                              <span className="font-mono-num hidden text-[12px] text-[#A8A8B2] sm:inline">
                                {formatTime(track.durationSec)}
                              </span>

                              <div className="flex shrink-0 items-center gap-0.5">
                                <button
                                  type="button"
                                  onClick={() => toggleLike(track.id)}
                                  aria-label={`Toggle favorite for ${track.title}`}
                                  className="flex h-8 w-8 items-center justify-center rounded-md text-[#A8A8B2] hover:bg-white/[0.08] hover:text-white"
                                >
                                  <Heart
                                    className={`h-3.5 w-3.5 ${liked ? 'fill-white text-white' : ''}`}
                                  />
                                </button>
                                <button
                                  type="button"
                                  disabled={idx === 0}
                                  onClick={() => moveQueueItem(idx, idx - 1)}
                                  aria-label={`Move ${track.title} up`}
                                  className="flex h-8 w-8 items-center justify-center rounded-md text-[#A8A8B2] hover:bg-white/[0.08] hover:text-white disabled:opacity-25"
                                >
                                  <ChevronUp className="h-4 w-4" />
                                </button>
                                <button
                                  type="button"
                                  disabled={idx === orderedQueue.length - 1}
                                  onClick={() => moveQueueItem(idx, idx + 1)}
                                  aria-label={`Move ${track.title} down`}
                                  className="flex h-8 w-8 items-center justify-center rounded-md text-[#A8A8B2] hover:bg-white/[0.08] hover:text-white disabled:opacity-25"
                                >
                                  <ChevronDown className="h-4 w-4" />
                                </button>
                              </div>
                            </div>
                          );
                        })}
                      </div>
                    </div>

                    <div className="flex items-center justify-between border-t border-white/[0.07] pt-3 text-[11.5px] text-[#A8A8B2]">
                      <span>{shuffle ? 'Shuffle on' : 'Sequential order'}</span>
                      <span className="font-mono-num">Repeat {repeat}</span>
                    </div>
                  </div>
                )}

                {activeTab === 'eq' && (
                  <div key="eq" className="tab-swap flex h-full flex-col">
                    <EqSplineCanvas />
                  </div>
                )}
              </div>
            </div>

            {/* Integrated Transport Dock */}
            <div className="relative z-10 border-t border-white/[0.08] bg-black/48 px-6 py-4 md:px-8">
              <div className="flex items-center gap-3">
                <span className="font-mono-num w-9 text-[11.5px] text-[#F5F5F7]/72">
                  {formatTime(currentTimeSec)}
                </span>
                <input
                  type="range"
                  min={0}
                  max={durationSec}
                  step={0.1}
                  value={Math.min(durationSec, currentTimeSec)}
                  aria-label="Seek track position"
                  onChange={(e) => seekTo(Number(e.target.value))}
                  className="sona-slider flex-1"
                  style={{
                    background: `linear-gradient(to right, #F5F5F7 ${progressPct}%, rgba(255,255,255,0.18) ${progressPct}%)`,
                    borderRadius: '999px',
                    height: '3px',
                  }}
                />
                <span className="font-mono-num w-9 text-right text-[11.5px] text-[#F5F5F7]/72">
                  {formatTime(durationSec)}
                </span>
              </div>

              <div className="mt-3.5 grid grid-cols-1 items-center gap-4 md:grid-cols-[1fr_auto_1fr]">
                <div className="hidden items-center gap-2 text-[12px] text-[#F5F5F7]/68 md:flex">
                  <MiniBars levels={miniBars} />
                  <span>{isPlaying ? 'Web Audio synth · live' : 'Web Audio demo · press Play'}</span>
                </div>

                <div className="flex items-center justify-center gap-2.5">
                  <button
                    type="button"
                    onClick={toggleShuffle}
                    aria-label={shuffle ? 'Disable shuffle' : 'Enable shuffle'}
                    aria-pressed={shuffle}
                    className={`flex h-9 w-9 items-center justify-center rounded-lg transition-colors ${
                      shuffle
                        ? 'bg-white/[0.16] text-white'
                        : 'text-[#A8A8B2] hover:bg-white/[0.08] hover:text-white'
                    }`}
                  >
                    <Shuffle className="h-4 w-4" />
                  </button>

                  <button
                    type="button"
                    onClick={previousTrack}
                    aria-label="Previous track"
                    className="flex h-9 w-9 items-center justify-center rounded-lg text-white transition-colors hover:bg-white/[0.08] active:scale-95"
                  >
                    <SkipBack className="h-[18px] w-[18px]" />
                  </button>

                  <button
                    type="button"
                    onClick={togglePlayPause}
                    aria-label={isPlaying ? 'Pause playback' : 'Play demo audio'}
                    className="btn-primary flex h-11 w-11 items-center justify-center rounded-full bg-[#F5F5F7] text-[#09090B] hover:bg-white"
                  >
                    {isPlaying ? (
                      <Pause className="h-[18px] w-[18px] fill-current" />
                    ) : (
                      <Play className="h-[18px] w-[18px] translate-x-[1px] fill-current" />
                    )}
                  </button>

                  <button
                    type="button"
                    onClick={nextTrack}
                    aria-label="Next track"
                    className="flex h-9 w-9 items-center justify-center rounded-lg text-white transition-colors hover:bg-white/[0.08] active:scale-95"
                  >
                    <SkipForward className="h-[18px] w-[18px]" />
                  </button>

                  <button
                    type="button"
                    onClick={cycleRepeat}
                    aria-label={`Repeat mode: ${repeat}`}
                    className={`flex h-9 w-9 items-center justify-center rounded-lg transition-colors ${
                      repeat !== 'off'
                        ? 'bg-white/[0.16] text-white'
                        : 'text-[#A8A8B2] hover:bg-white/[0.08] hover:text-white'
                    }`}
                  >
                    {repeat === 'one' ? (
                      <Repeat1 className="h-4 w-4" />
                    ) : (
                      <Repeat className="h-4 w-4" />
                    )}
                  </button>
                </div>

                <div className="flex items-center justify-center gap-2 md:justify-end">
                  <button
                    type="button"
                    onClick={cycleSpeed}
                    aria-label={`Playback speed ${speed}x`}
                    className={`font-mono-num h-8 rounded-md px-2 text-[11.5px] transition-colors ${
                      speed !== 1
                        ? 'bg-white/[0.16] text-white'
                        : 'text-[#A8A8B2] hover:bg-white/[0.08] hover:text-white'
                    }`}
                  >
                    {speed}×
                  </button>
                  <button
                    type="button"
                    onClick={toggleMute}
                    aria-label={muted ? 'Unmute audio' : 'Mute audio'}
                    className="flex h-8 w-8 items-center justify-center rounded-md text-[#A8A8B2] hover:bg-white/[0.08] hover:text-white"
                  >
                    <VolumeIcon className="h-4 w-4" />
                  </button>
                  <input
                    type="range"
                    min={0}
                    max={1}
                    step={0.01}
                    value={muted ? 0 : volume}
                    aria-label="Volume"
                    onChange={(e) => setVolume(Number(e.target.value))}
                    className="sona-slider w-20"
                    style={{
                      background: `linear-gradient(to right, #F5F5F7 ${volPct}%, rgba(255,255,255,0.18) ${volPct}%)`,
                      borderRadius: '999px',
                      height: '3px',
                    }}
                  />
                  <span className="font-mono-num w-8 text-right text-[11px] text-[#F5F5F7]/72">
                    {volPct}%
                  </span>
                </div>
              </div>
            </div>
          </div>
        </div>
      </div>
    </section>
  );
}
