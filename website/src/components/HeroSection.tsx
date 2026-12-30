import { CSSProperties, useEffect, useRef } from 'react';
import {
  ArrowDown,
  ArrowUpRight,
  Heart,
  Laptop,
  Pause,
  Play,
  SkipBack,
  SkipForward,
  Smartphone,
  Wifi,
} from 'lucide-react';
import { usePlayer } from '../context/PlayerContext';
import { formatTime } from '../data/demoTracks';
import { prefersReducedMotion } from '../hooks/useTasteMotion';
import { COVER_ART_META, CoverArt } from './CoverArt';
import { MiniBars } from './MiniBars';
import { GitHubIcon } from './Navbar';
import { WaveMeshCanvas } from './WaveMeshCanvas';

const HERO_WORDS = ['Just', 'music.', 'Nothing', 'else.'];

/**
 * Flagship Hero showcasing Sona on both Windows and Android side-by-side:
 * - New 4-petal Sona emblem across kicker, Windows title bar, and Android header
 * - Sunrise atmospheric fade + dual-layer breathing studio core (pauses off-screen)
 * - Masked tilted word-by-word headline entrance (`heroWord` 0.95s ease-out-expo)
 * - Scroll-unfolding Desktop + Android Sona Connect showcase wired live to PlayerContext.
 */
export function HeroSection() {
  const {
    tracks,
    currentTrack,
    isPlaying,
    activeDevice,
    currentTimeSec,
    durationSec,
    likedIds,
    miniBars,
    togglePlayPause,
    selectTrack,
    nextTrack,
    previousTrack,
    seekTo,
    toggleLike,
    handoffTo,
  } = usePlayer();

  const sectionRef = useRef<HTMLElement | null>(null);
  const frameRef = useRef<HTMLDivElement | null>(null);

  useEffect(() => {
    const section = sectionRef.current;
    const frame = frameRef.current;
    if (!section || !frame) return;

    const io = new IntersectionObserver(
      ([entry]) => {
        section.dataset.asleep = entry.isIntersecting ? 'false' : 'true';
      },
      { threshold: 0.01 },
    );
    io.observe(section);

    if (prefersReducedMotion()) {
      frame.style.transform = 'none';
      return () => io.disconnect();
    }

    let rafId = 0;
    const applyPerspective = () => {
      rafId = 0;
      const mobile = window.innerWidth < 768;
      const maxTilt = mobile ? 5 : 10;
      const minScale = mobile ? 0.975 : 0.955;
      const maxDrop = mobile ? 6 : 12;
      const progress = Math.max(0, Math.min(1, window.scrollY / 260));
      const eased = 1 - Math.pow(1 - progress, 2);
      const tilt = (1 - eased) * maxTilt;
      const scale = minScale + eased * (1 - minScale);
      const drop = (1 - eased) * maxDrop;

      frame.style.transform =
        progress >= 0.995
          ? 'none'
          : `translate3d(0, ${drop.toFixed(1)}px, 0) rotateX(${tilt.toFixed(2)}deg) scale(${scale.toFixed(4)})`;
    };

    const schedule = () => {
      if (!rafId) rafId = window.requestAnimationFrame(applyPerspective);
    };

    applyPerspective();
    window.addEventListener('scroll', schedule, { passive: true });
    window.addEventListener('resize', schedule, { passive: true });

    return () => {
      io.disconnect();
      if (rafId) window.cancelAnimationFrame(rafId);
      window.removeEventListener('scroll', schedule);
      window.removeEventListener('resize', schedule);
    };
  }, []);

  const progressPct = durationSec > 0 ? Math.min(100, (currentTimeSec / durationSec) * 100) : 0;
  const coverMeta = COVER_ART_META[currentTrack.coverVariant];

  const nowMs = currentTimeSec * 1000;
  const activeLyric = (() => {
    let line = currentTrack.lyrics[0];
    for (const candidate of currentTrack.lyrics) {
      if (nowMs >= candidate.timestampMs) line = candidate;
    }
    return line;
  })();

  return (
    <section
      ref={sectionRef}
      id="overview"
      className="hero-atmosphere relative flex min-h-[min(100svh,900px)] flex-col justify-center overflow-hidden pt-20 pb-10 md:pt-24 md:pb-12"
    >
      {/* Rising studio light + breathing ember core + grain + veil */}
      <div aria-hidden="true" className="hero-sun">
        <div className="hero-sun-core" />
      </div>
      <div aria-hidden="true" className="hero-veil" />
      <div aria-hidden="true" className="studio-grain absolute inset-0" />

      <div className="wrap-narrow relative z-10 flex flex-col items-center text-center">
        <div className="hero-kicker inline-flex items-center gap-2 text-[14px] font-medium tracking-[-0.015em] text-[#F5F5F7]/82">
          <img
            src="./sona-logo.svg"
            alt=""
            width={18}
            height={18}
            className="h-[18px] w-[18px]"
          />
          <span>Sona</span>
          <span className="text-[#F5F5F7]/32" aria-hidden="true">
            /
          </span>
          <span className="text-[#F5F5F7]/62">Windows &amp; Android</span>
        </div>

        <h1
          aria-label="Just music. Nothing else."
          className="mt-3.5 text-[clamp(2.65rem,5.4vw,4.45rem)] font-medium leading-[1.03] tracking-[-0.044em] text-[#F5F5F7]"
        >
          {HERO_WORDS.map((word, idx) => (
            <span key={word} aria-hidden="true">
              <span className="hero-word">
                <span style={{ '--w': idx } as CSSProperties}>{word}</span>
              </span>
              {idx < HERO_WORDS.length - 1 ? ' ' : ''}
            </span>
          ))}
        </h1>

        <p className="hero-sub mt-4 max-w-[60ch] text-[15.5px] leading-[1.58] text-[#F5F5F7]/72 md:text-[17px]">
          Free, open-source music player for Windows and Android. Pure-Rust 64-bit DSP on desktop,
          Liquid Glass on mobile, synced karaoke lyrics, and instant Wi-Fi handoff.
        </p>

        <div className="hero-actions mt-6 flex flex-wrap items-center justify-center gap-3">
          <a
            href="#projects"
            className="btn-primary inline-flex h-11 items-center justify-center gap-2 rounded-[11px] bg-[#F5F5F7] px-5 text-[14px] font-semibold text-[#09090B] hover:bg-white"
          >
            <span>Download Sona</span>
          </a>

          <a
            href="https://github.com/kyleusdev/sona"
            target="_blank"
            rel="noreferrer"
            className="btn-secondary inline-flex h-11 items-center justify-center gap-2 rounded-[11px] bg-[#111116]/90 px-5 text-[14px] font-medium text-[#F5F5F7] shadow-[inset_0_0_0_1px_rgba(255,255,255,0.14)] hover:bg-[#191920]"
          >
            <GitHubIcon className="h-4 w-4" />
            <span>View on GitHub</span>
            <ArrowUpRight className="taste-arrow h-3.5 w-3.5 text-[#A8A8B2]" />
          </a>
        </div>
      </div>

      {/* Flagship Multi-Platform Stage: Sona Windows Desktop + Sona Android Phone */}
      <div className="wrap-wide work-scene relative z-10 mt-8 md:mt-9">
        <div
          ref={frameRef}
          className="work-frame grid grid-cols-1 gap-4 lg:grid-cols-[minmax(0,1fr)_272px]"
        >
          {/* Left: Sona Windows Desktop Window */}
          <div className="float-window flex flex-col overflow-hidden">
            {/* Minimal frameless title bar */}
            <div className="flex h-10 items-center justify-between border-b border-white/[0.07] bg-[#08080B] px-4">
              <div className="flex items-center gap-2.5">
                <img
                  src="./sona-logo.svg"
                  alt=""
                  width={15}
                  height={15}
                  className="h-[15px] w-[15px]"
                />
                <span className="text-[12.5px] font-medium text-[#F5F5F7]">Sona Desktop</span>
                <span className="hidden font-mono-num text-[11px] text-[#8C8C96] sm:inline">
                  31.4 MB RAM · 61 ms start
                </span>
              </div>

              <div className="flex items-center gap-3.5">
                <button
                  type="button"
                  onClick={() => handoffTo(activeDevice === 'windows' ? 'android' : 'windows')}
                  className="hidden items-center gap-1.5 rounded-full bg-white/[0.06] px-2.5 py-0.5 text-[11px] font-medium text-[#D4D4DC] ring-1 ring-white/[0.09] transition-colors hover:bg-white/[0.12] hover:text-white md:inline-flex"
                >
                  {activeDevice === 'windows' ? (
                    <>
                      <Laptop className="h-3 w-3 text-emerald-400" />
                      <span>Playing on PC</span>
                    </>
                  ) : (
                    <>
                      <Smartphone className="h-3 w-3 text-emerald-400" />
                      <span>Handed to Android</span>
                    </>
                  )}
                </button>
                <a
                  href="#demo"
                  className="group inline-flex items-center gap-1 text-[11.5px] font-medium text-[#A8A8B2] transition-colors hover:text-white"
                >
                  <span>Open lyrics &amp; EQ</span>
                  <ArrowDown className="h-3 w-3 transition-transform duration-150 group-hover:translate-y-0.5" />
                </a>
              </div>
            </div>

            <div className="grid flex-1 grid-cols-1 md:grid-cols-[minmax(0,1fr)_278px]">
              {/* My Wave live horizon banner */}
              <div className="relative flex min-h-[258px] flex-col justify-between overflow-hidden bg-[#0D0D11] p-5 sm:min-h-[296px] sm:p-6">
                <div
                  aria-hidden="true"
                  className="pointer-events-none absolute inset-0 transition-colors duration-700"
                  style={{
                    background: `radial-gradient(66% 84% at 74% 52%, ${currentTrack.backdropTone} 0%, transparent 74%)`,
                  }}
                />
                <div className="pointer-events-none absolute inset-0 opacity-75">
                  <WaveMeshCanvas ambientDrift layerCount={24} />
                </div>

                <div className="relative z-10 flex items-center justify-between text-[12px] text-[#F5F5F7]/75">
                  <span className="inline-flex items-center gap-2">
                    <MiniBars levels={miniBars} />
                    <span>My Wave</span>
                  </span>
                  <span className="font-mono-num text-[11px] text-[#F5F5F7]/58">
                    {currentTrack.formatTag}
                  </span>
                </div>

                <div className="relative z-10 mt-5 flex flex-wrap items-end justify-between gap-4">
                  <div className="flex items-center gap-3.5">
                    <div className="h-16 w-16 shrink-0 overflow-hidden rounded-[11px] shadow-[0_0_0_1px_rgba(255,255,255,0.15),0_14px_34px_rgba(0,0,0,0.72)] sm:h-[72px] sm:w-[72px]">
                      <CoverArt
                        variant={currentTrack.coverVariant}
                        title={currentTrack.title}
                        className="h-full w-full"
                      />
                    </div>
                    <div className="min-w-0">
                      <div className="truncate text-[22px] font-medium leading-tight tracking-[-0.03em] text-white sm:text-[26px]">
                        {currentTrack.title}
                      </div>
                      <div className="mt-0.5 truncate text-[13px] text-[#F5F5F7]/74">
                        {currentTrack.artist} — {currentTrack.sourceLabel}
                      </div>
                    </div>
                  </div>

                  <div className="flex items-center gap-2">
                    <button
                      type="button"
                      onClick={togglePlayPause}
                      className="btn-primary inline-flex h-10 items-center gap-2 rounded-full bg-[#F5F5F7] px-4.5 text-[13.5px] font-semibold text-[#09090B] hover:bg-white"
                    >
                      {isPlaying ? (
                        <>
                          <Pause className="h-3.5 w-3.5 fill-current" />
                          Pause
                        </>
                      ) : (
                        <>
                          <Play className="h-3.5 w-3.5 fill-current" />
                          Listen
                        </>
                      )}
                    </button>
                    <button
                      type="button"
                      onClick={previousTrack}
                      aria-label="Previous track"
                      className="flex h-10 w-10 items-center justify-center rounded-full bg-white/[0.08] text-white transition-colors hover:bg-white/[0.15] active:scale-95"
                    >
                      <SkipBack className="h-4 w-4" />
                    </button>
                    <button
                      type="button"
                      onClick={nextTrack}
                      aria-label="Next track"
                      className="flex h-10 w-10 items-center justify-center rounded-full bg-white/[0.08] text-white transition-colors hover:bg-white/[0.15] active:scale-95"
                    >
                      <SkipForward className="h-4 w-4" />
                    </button>
                  </div>
                </div>

                <div className="relative z-10 mt-5 flex items-center gap-3">
                  <span className="font-mono-num w-8 text-[11px] text-[#F5F5F7]/68">
                    {formatTime(currentTimeSec)}
                  </span>
                  <input
                    type="range"
                    min={0}
                    max={durationSec}
                    step={0.1}
                    value={Math.min(durationSec, currentTimeSec)}
                    aria-label="Seek hero preview playback"
                    onChange={(e) => seekTo(Number(e.target.value))}
                    className="sona-slider flex-1"
                    style={{
                      background: `linear-gradient(to right, #F5F5F7 ${progressPct}%, rgba(255,255,255,0.18) ${progressPct}%)`,
                      borderRadius: '999px',
                      height: '3px',
                    }}
                  />
                  <span className="font-mono-num w-8 text-right text-[11px] text-[#F5F5F7]/68">
                    {formatTime(durationSec)}
                  </span>
                </div>
              </div>

              {/* Up Next queue */}
              <div className="flex flex-col border-t border-white/[0.07] bg-[#0A0A0E] p-3 md:border-t-0 md:border-l">
                <div className="mb-1.5 flex items-center justify-between px-2 text-[11px] font-medium text-[#8C8C96]">
                  <span>Demo queue</span>
                  <span className="font-mono-num">Web Audio</span>
                </div>
                <div className="flex flex-1 flex-col justify-between gap-1">
                  {tracks.map((track) => {
                    const active = track.id === currentTrack.id;
                    const liked = likedIds.has(track.id);
                    return (
                      <div
                        key={track.id}
                        className={`flex items-center gap-2 rounded-[9px] px-2 py-1.5 transition-colors ${
                          active ? 'bg-white/[0.08]' : 'hover:bg-white/[0.04]'
                        }`}
                      >
                        <button
                          type="button"
                          onClick={() => selectTrack(track.id, true)}
                          className="flex min-w-0 flex-1 items-center gap-2.5 text-left"
                        >
                          <div className="relative h-9 w-9 shrink-0 overflow-hidden rounded-[6px]">
                            <CoverArt variant={track.coverVariant} className="h-full w-full" />
                            {active && (
                              <div className="absolute inset-0 flex items-center justify-center bg-black/48">
                                <MiniBars levels={miniBars} className="h-2.5 w-3.5" />
                              </div>
                            )}
                          </div>
                          <div className="min-w-0 flex-1">
                            <div
                              className={`truncate text-[12.5px] ${
                                active ? 'font-medium text-white' : 'text-[#E4E4E8]'
                              }`}
                            >
                              {track.title}
                            </div>
                            <div className="truncate text-[11px] text-[#8C8C96]">
                              {track.artist}
                            </div>
                          </div>
                        </button>
                        <button
                          type="button"
                          onClick={() => toggleLike(track.id)}
                          aria-label={liked ? `Unlike ${track.title}` : `Like ${track.title}`}
                          className="flex h-7 w-7 items-center justify-center rounded-md text-[#8C8C96] transition-colors hover:text-white"
                        >
                          <Heart className={`h-3.5 w-3.5 ${liked ? 'fill-white text-white' : ''}`} />
                        </button>
                      </div>
                    );
                  })}
                </div>
              </div>
            </div>
          </div>

          {/* Right: Live Synced Sona Android Companion Frame */}
          <div className="float-window relative flex flex-col justify-between overflow-hidden rounded-[22px] p-4">
            {/* Blurred artwork ambiance mirroring Sona Android */}
            <div aria-hidden="true" className="pointer-events-none absolute inset-0 overflow-hidden">
              <img
                src={coverMeta.src}
                alt=""
                className="h-full w-full scale-125 object-cover opacity-[0.22] blur-2xl saturate-[0.75]"
              />
              <div
                className="absolute inset-0"
                style={{
                  background: `linear-gradient(180deg, rgba(10,10,14,0.72) 0%, ${currentTrack.backdropTone}44 45%, rgba(10,10,14,0.95) 100%)`,
                }}
              />
            </div>

            {/* Android header */}
            <div className="relative z-10 flex items-center justify-between">
              <div className="flex items-center gap-2">
                <img
                  src="./sona-logo.svg"
                  alt=""
                  width={15}
                  height={15}
                  className="h-[15px] w-[15px]"
                />
                <span className="text-[12.5px] font-medium text-[#F5F5F7]">Sona Android</span>
              </div>
              <span className="inline-flex items-center gap-1 font-mono-num text-[10.5px] text-[#A8A8B2]">
                <Wifi className="h-3 w-3 text-emerald-400" />
                <span>v1.2.2</span>
              </span>
            </div>

            {/* Synced Android Now Playing + 120 Hz Karaoke Line */}
            <div className="relative z-10 my-3.5 flex flex-col gap-3 sm:flex-row sm:items-center lg:my-3 lg:flex-col lg:items-start">
              <div className="flex min-w-0 flex-1 items-center gap-3 lg:w-full">
                <div className="h-12 w-12 shrink-0 overflow-hidden rounded-[10px] shadow-[0_0_0_1px_rgba(255,255,255,0.14),0_10px_24px_rgba(0,0,0,0.7)]">
                  <CoverArt
                    variant={currentTrack.coverVariant}
                    title={currentTrack.title}
                    className="h-full w-full"
                  />
                </div>
                <div className="min-w-0 flex-1">
                  <div className="truncate text-[14px] font-semibold text-white">
                    {currentTrack.title}
                  </div>
                  <div className="truncate text-[11.5px] text-[#F5F5F7]/68">
                    {currentTrack.artist}
                  </div>
                </div>
              </div>

              <div className="hidden rounded-[11px] bg-black/38 px-3 py-2 ring-1 ring-white/[0.08] sm:block sm:flex-1 lg:w-full">
                <div className="flex items-center justify-between text-[9.5px] text-[#8C8C96]">
                  <span>120 Hz Lyrics</span>
                  <span className="font-mono-num">Liquid Glass</span>
                </div>
                <p className="mt-1 line-clamp-2 text-[11.5px] leading-[1.4] text-[#F5F5F7]">
                  {activeLyric?.text}
                </p>
              </div>
            </div>

            {/* Liquid Glass Sona Connect Handoff Bar */}
            <div className="liquid-glass-dock relative z-10 flex items-center justify-between gap-2 rounded-[14px] px-3 py-2">
              <div className="min-w-0">
                <div className="text-[10px] font-medium text-[#A8A8B2]">Sona Connect</div>
                <div className="truncate text-[11.5px] font-medium text-white">
                  {activeDevice === 'android' ? 'Playing on Android' : 'Paired via Wi-Fi'}
                </div>
              </div>
              <button
                type="button"
                onClick={() => handoffTo(activeDevice === 'android' ? 'windows' : 'android')}
                className="btn-primary h-8 shrink-0 rounded-full bg-[#F5F5F7] px-3 text-[11.5px] font-semibold text-[#09090B] hover:bg-white"
              >
                {activeDevice === 'android' ? 'To PC' : 'Handoff'}
              </button>
            </div>
          </div>
        </div>
      </div>
    </section>
  );
}
