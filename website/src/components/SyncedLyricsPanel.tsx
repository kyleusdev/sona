import { useEffect, useMemo, useRef, useState } from 'react';
import { Check, Copy, RotateCcw } from 'lucide-react';
import { usePlayer } from '../context/PlayerContext';
import { LyricLine } from '../data/demoTracks';

const INTRO_THRESHOLD_MS = 3500;
const BREAK_THRESHOLD_MS = 2500;

interface WordWeight {
  word: string;
  startFrac: number;
  endFrac: number;
}

function splitWordsWeighted(text: string): WordWeight[] {
  const tokens = text.split(/\s+/).filter(Boolean);
  const weights = tokens.map((w) => {
    const pauseBonus = /[,;:]$/.test(w) ? 0.9 : /[.!?…—]$/.test(w) ? 1.5 : 0;
    return Math.max(1, w.length) + 0.55 + pauseBonus;
  });
  const total = weights.reduce((a, b) => a + b, 0) || 1;
  let acc = 0;
  return tokens.map((word, idx) => {
    const startFrac = acc / total;
    acc += weights[idx];
    return { word, startFrac, endFrac: acc / total };
  });
}

function hasBreakAfter(lines: LyricLine[], idx: number): boolean {
  const curr = lines[idx];
  const next = lines[idx + 1];
  if (!curr || !next || curr.endMs == null) return false;
  return next.timestampMs - curr.endMs >= BREAK_THRESHOLD_MS;
}

function InterludeDots({ active, progress }: { active: boolean; progress: number }) {
  return (
    <div
      aria-hidden="true"
      className="flex h-7 items-center gap-2 px-4 transition-opacity duration-300"
      style={{ opacity: active ? 1 : 0.14 }}
    >
      {[0, 1, 2].map((i) => {
        const segStart = i / 3;
        const segEnd = (i + 1) / 3;
        const fill = active
          ? Math.max(0, Math.min(1, (progress - segStart) / (segEnd - segStart)))
          : 0;
        const scale = active ? 0.9 + fill * 0.25 : 0.85;
        return (
          /* unslop-anything-ignore status-dot -- Instrumental interlude countdown indicator */
          <span
            key={i}
            className="h-1.5 w-1.5 rounded-full bg-white transition-transform duration-150"
            style={{
              opacity: active ? 0.28 + fill * 0.72 : 0.25,
              transform: `scale(${scale})`,
            }}
          />
        );
      })}
    </div>
  );
}

/**
 * Full-height synced lyrics panel with clean vertical balance (zero dead void below lines),
 * smooth white word-by-word highlight sweep (no underline/box clutter), and click-to-seek.
 */
export function SyncedLyricsPanel() {
  const {
    currentTrack,
    currentTimeSec,
    isPlaying,
    lyricsOffsetMs,
    wordHighlightEnabled,
    seekTo,
    togglePlayPause,
    adjustLyricsOffset,
    resetLyricsOffset,
    toggleWordHighlight,
  } = usePlayer();

  const scrollRef = useRef<HTMLDivElement | null>(null);
  const lineRefs = useRef<Map<number, HTMLButtonElement>>(new Map());
  const [autoScroll, setAutoScroll] = useState(true);
  const [copied, setCopied] = useState(false);

  const lines = currentTrack.lyrics;
  const effectiveMs = currentTimeSec * 1000 + lyricsOffsetMs;

  const { activeIndex, nextIndex, inInterlude, interludeProgress } = useMemo(() => {
    let active: number | null = null;
    let next: number | null = null;

    for (let i = 0; i < lines.length; i++) {
      const line = lines[i];
      const nextLine = lines[i + 1];
      const lineEnd = line.endMs ?? nextLine?.timestampMs ?? currentTrack.durationSec * 1000;

      if (effectiveMs >= line.timestampMs && effectiveMs < lineEnd) {
        active = i;
        next = i + 1 < lines.length ? i + 1 : null;
        break;
      }
      if (effectiveMs < line.timestampMs) {
        next = i;
        break;
      }
    }

    let interlude = false;
    let progress = 0;
    if (active === null && next === 0 && lines[0] && lines[0].timestampMs >= INTRO_THRESHOLD_MS) {
      interlude = true;
      progress = Math.max(0, Math.min(1, effectiveMs / lines[0].timestampMs));
    } else if (active === null && next !== null && next > 0) {
      const prev = lines[next - 1];
      const upcoming = lines[next];
      if (prev.endMs != null && upcoming.timestampMs - prev.endMs >= BREAK_THRESHOLD_MS) {
        interlude = true;
        const span = Math.max(1, upcoming.timestampMs - prev.endMs);
        progress = Math.max(0, Math.min(1, (effectiveMs - prev.endMs) / span));
      }
    }

    return {
      activeIndex: active,
      nextIndex: next,
      inInterlude: interlude,
      interludeProgress: progress,
    };
  }, [currentTrack.durationSec, effectiveMs, lines]);

  useEffect(() => {
    setAutoScroll(true);
  }, [currentTrack.id]);

  useEffect(() => {
    if (!autoScroll) return;
    const container = scrollRef.current;
    if (!container) return;
    const targetIdx = activeIndex ?? (nextIndex !== null ? Math.max(0, nextIndex - 1) : 0);
    const el = lineRefs.current.get(targetIdx);
    if (!el) return;

    const targetTop = el.offsetTop - container.clientHeight * 0.36 + el.clientHeight * 0.5;
    container.scrollTo({
      top: Math.max(0, targetTop),
      behavior: 'smooth',
    });
  }, [activeIndex, nextIndex, autoScroll, currentTrack.id]);

  const handleManualScrollIntent = () => {
    if (autoScroll) setAutoScroll(false);
  };

  const handleLineClick = (line: LyricLine) => {
    const targetSec = Math.max(0, (line.timestampMs - lyricsOffsetMs) / 1000);
    seekTo(targetSec);
    setAutoScroll(true);
    if (!isPlaying) {
      togglePlayPause();
    }
  };

  const handleCopy = async () => {
    try {
      await navigator.clipboard.writeText(lines.map((l) => l.text).join('\n'));
      setCopied(true);
      window.setTimeout(() => setCopied(false), 1800);
    } catch {
      // Clipboard unavailable
    }
  };

  const hasIntro = lines[0] && lines[0].timestampMs >= INTRO_THRESHOLD_MS;
  const anchorIdx = activeIndex ?? nextIndex ?? 0;

  return (
    <div className="flex h-full min-h-0 flex-col">
      {/* Minimal toolbar */}
      <div className="flex flex-wrap items-center justify-between gap-2 pb-3">
        <div className="flex flex-wrap items-center gap-2">
          <span className="font-mono-num whitespace-nowrap text-[11px] text-[#A8A8B2]">
            {currentTrack.lyricsSource}
          </span>
          <span className="hidden h-3 w-px bg-white/[0.14] sm:inline-block" aria-hidden="true" />
          <button
            type="button"
            onClick={toggleWordHighlight}
            className={`whitespace-nowrap rounded-[5px] px-2 py-0.5 text-[11px] transition-colors ${
              wordHighlightEnabled
                ? 'bg-white/[0.1] font-medium text-white'
                : 'text-[#8C8C96] hover:bg-white/[0.05] hover:text-white'
            }`}
          >
            Word sync: {wordHighlightEnabled ? 'On' : 'Off'}
          </button>
        </div>

        <div className="flex items-center gap-1.5">
          <div className="inline-flex items-center rounded-[6px] border border-white/[0.1] bg-[#09090B] p-0.5">
            <button
              type="button"
              onClick={() => adjustLyricsOffset(-100)}
              aria-label="Delay lyrics by 100 milliseconds"
              className="px-2 py-0.5 text-[11px] font-medium text-[#A8A8B2] transition-colors hover:text-white"
            >
              −
            </button>
            <button
              type="button"
              onClick={resetLyricsOffset}
              title="Reset lyrics timing offset"
              className={`font-mono-num px-1.5 py-0.5 text-[10.5px] ${
                lyricsOffsetMs !== 0 ? 'text-white' : 'text-[#8C8C96]'
              }`}
            >
              {lyricsOffsetMs > 0 ? `+${lyricsOffsetMs}ms` : `${lyricsOffsetMs}ms`}
            </button>
            <button
              type="button"
              onClick={() => adjustLyricsOffset(100)}
              aria-label="Advance lyrics by 100 milliseconds"
              className="px-2 py-0.5 text-[11px] font-medium text-[#A8A8B2] transition-colors hover:text-white"
            >
              +
            </button>
          </div>

          <button
            type="button"
            onClick={() => void handleCopy()}
            aria-label="Copy lyrics"
            className="flex h-7 w-7 items-center justify-center rounded-[6px] text-[#A8A8B2] transition-colors hover:bg-white/[0.06] hover:text-white"
          >
            {copied ? (
              <Check className="h-3.5 w-3.5 text-emerald-400" />
            ) : (
              <Copy className="h-3.5 w-3.5" />
            )}
          </button>
        </div>
      </div>

      {/* Scroll container fills the entire remaining column height — zero dead black gap */}
      <div className="relative min-h-[340px] flex-1">
        <div
          ref={scrollRef}
          onWheel={handleManualScrollIntent}
          onTouchMove={handleManualScrollIntent}
          className="sona-scroll absolute inset-0 overflow-y-auto pr-3"
          style={{
            maskImage:
              'linear-gradient(to bottom, transparent 0%, black 14%, black 86%, transparent 100%)',
            WebkitMaskImage:
              'linear-gradient(to bottom, transparent 0%, black 14%, black 86%, transparent 100%)',
          }}
        >
          <div className="space-y-1.5 pt-10 pb-24">
            {hasIntro && (
              <InterludeDots active={inInterlude && nextIndex === 0} progress={interludeProgress} />
            )}

            {lines.map((line, idx) => {
              const isActive = activeIndex === idx;
              const isPassed =
                activeIndex !== null ? idx < activeIndex : nextIndex !== null && idx < nextIndex;
              const dist = Math.abs(idx - anchorIdx);

              const inactiveAlpha = isPassed
                ? dist === 1
                  ? 0.34
                  : dist === 2
                    ? 0.24
                    : 0.17
                : dist <= 1
                  ? 0.56
                  : dist === 2
                    ? 0.36
                    : dist === 3
                      ? 0.24
                      : 0.18;

              const lineEnd =
                line.endMs ??
                lines[idx + 1]?.timestampMs ??
                currentTrack.durationSec * 1000;
              const lineDur = Math.max(400, (lineEnd - line.timestampMs) * 0.94);
              const lineProgress = isActive
                ? Math.max(0, Math.min(1, (effectiveMs - line.timestampMs) / lineDur))
                : 0;

              const words = isActive && wordHighlightEnabled ? splitWordsWeighted(line.text) : null;
              const showBreak = hasBreakAfter(lines, idx);

              return (
                <div key={`${currentTrack.id}-${idx}`}>
                  <button
                    ref={(el) => {
                      if (el) lineRefs.current.set(idx, el);
                      else lineRefs.current.delete(idx);
                    }}
                    type="button"
                    onClick={() => handleLineClick(line)}
                    className={`group flex w-full items-center gap-3.5 rounded-[8px] px-3 py-2.5 text-left transition-colors duration-200 ${
                      isActive ? 'bg-white/[0.05]' : 'hover:bg-white/[0.03]'
                    }`}
                  >
                    <span
                      aria-hidden="true"
                      className="h-6 w-[2.5px] shrink-0 rounded-full bg-[#F5F5F7] transition-[transform,opacity] duration-300"
                      style={{
                        opacity: isActive ? 1 : 0,
                        transform: isActive ? 'scaleY(1)' : 'scaleY(0.4)',
                      }}
                    />

                    <span
                      className="text-[20px] font-medium leading-[1.35] tracking-[-0.02em] transition-colors duration-200 md:text-[23px]"
                      style={{
                        color: isActive ? '#FFFFFF' : `rgba(245,245,247,${inactiveAlpha})`,
                      }}
                    >
                      {words ? (
                        words.map((w, wIdx) => {
                          const isSung = lineProgress >= w.endFrac;
                          const isCurrentWord =
                            lineProgress >= w.startFrac && lineProgress < w.endFrac;
                          const wordProg = isCurrentWord
                            ? (lineProgress - w.startFrac) /
                              Math.max(0.001, w.endFrac - w.startFrac)
                            : isSung
                              ? 1
                              : 0;

                          return (
                            <span
                              key={wIdx}
                              className="transition-colors duration-100"
                              style={{
                                color: isSung
                                  ? '#FFFFFF'
                                  : isCurrentWord
                                    ? `rgba(255,255,255,${(0.62 + wordProg * 0.38).toFixed(2)})`
                                    : 'rgba(245,245,247,0.34)',
                              }}
                            >
                              {w.word}
                              {wIdx < words.length - 1 ? ' ' : ''}
                            </span>
                          );
                        })
                      ) : (
                        <span className="group-hover:text-white/85">{line.text}</span>
                      )}
                    </span>
                  </button>

                  {showBreak && (
                    <InterludeDots
                      active={inInterlude && nextIndex === idx + 1}
                      progress={interludeProgress}
                    />
                  )}
                </div>
              );
            })}
          </div>
        </div>

        {!autoScroll && (
          <button
            type="button"
            onClick={() => setAutoScroll(true)}
            className="absolute right-3 bottom-3 inline-flex items-center gap-1.5 rounded-full bg-[#F5F5F7] px-3.5 py-1.5 text-[11.5px] font-medium text-[#09090B] transition-colors hover:bg-white active:scale-95"
          >
            <RotateCcw className="h-3 w-3" />
            Return to active line
          </button>
        )}
      </div>

      <div className="mt-2 flex items-center justify-between border-t border-white/[0.07] pt-2.5 text-[11.5px] text-[#8C8C96]">
        <span>Click any line to seek playback</span>
        <span className="font-mono-num">{lines.length} lines</span>
      </div>
    </div>
  );
}
