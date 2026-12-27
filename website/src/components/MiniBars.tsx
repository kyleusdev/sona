interface MiniBarsProps {
  levels: [number, number, number, number];
  className?: string;
}

/**
 * Crisp 4-bar real-audio energy indicator ported from Sona's `src/ui/audio_visualizer.rs`.
 * Uses compositor-only scaleY transforms to avoid per-frame layout recalculation.
 */
export function MiniBars({ levels, className = '' }: MiniBarsProps) {
  return (
    <span
      aria-hidden="true"
      className={`inline-flex h-3 w-4 items-end justify-between gap-[2px] ${className}`}
    >
      {levels.map((lvl, i) => {
        const clamped = Math.max(0, Math.min(1, lvl));
        const scale = 0.2 + clamped * 0.8;
        const opacity = 0.38 + clamped * 0.62;
        return (
          <span
            key={i}
            className="h-full w-[2.5px] origin-bottom rounded-full bg-white transition-transform duration-75"
            style={{ transform: `scaleY(${scale.toFixed(3)})`, opacity }}
          />
        );
      })}
    </span>
  );
}
