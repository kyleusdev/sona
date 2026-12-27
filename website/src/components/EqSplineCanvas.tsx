import React, { useEffect, useRef, useState } from 'react';
import { RotateCcw } from 'lucide-react';
import { usePlayer, VisualizerMode } from '../context/PlayerContext';
import {
  BUILTIN_PRESETS,
  EQ_FREQUENCIES,
  EQ_SHORT_LABELS,
  logFreqPosition,
} from '../data/demoTracks';

const PAD_Y = 16;

function bandX(width: number, idx: number): number {
  const halfCol = width / (EQ_FREQUENCIES.length * 2);
  const span = Math.max(1, width - halfCol * 2);
  return halfCol + logFreqPosition(EQ_FREQUENCIES[idx]) * span;
}

function gainToY(height: number, db: number): number {
  const usableH = Math.max(1, height - PAD_Y * 2);
  const norm = (Math.max(-12, Math.min(12, db)) + 12) / 24;
  return PAD_Y + (1 - norm) * usableH;
}

function yToGain(height: number, y: number): number {
  const usableH = Math.max(1, height - PAD_Y * 2);
  const norm = 1 - Math.max(0, Math.min(1, (y - PAD_Y) / usableH));
  const raw = -12 + norm * 24;
  return Math.round(raw * 2) / 2;
}

function nearestBand(width: number, x: number): number {
  let best = 0;
  let bestDist = Infinity;
  for (let i = 0; i < EQ_FREQUENCIES.length; i++) {
    const d = Math.abs(bandX(width, i) - x);
    if (d < bestDist) {
      bestDist = d;
      best = i;
    }
  }
  return best;
}

/**
 * Direct web port of Sona's `src/ui/eq_modal.rs` + `src/ui/audio_visualizer.rs`:
 * - Direct-drag 10-band Catmull-Rom spline (`32 Hz – 16 kHz`) wired to 10 live Web Audio BiquadFilterNodes
 * - Overlaid on real-time 32-band FFT spectrum bars (with peak-hold caps) or PCM oscilloscope waveform
 * - Built-in presets (`Flat`, `Club`, `Bass boost`, `Vocal`, `Air`) + Preamp slider & Reset.
 */
export function EqSplineCanvas() {
  const {
    eqEnabled,
    eqPreset,
    eqBands,
    preampDb,
    visualizerMode,
    telemetryRef,
    setEqEnabled,
    selectEqPreset,
    setEqBand,
    setPreampDb,
    resetEq,
    setVisualizerMode,
  } = usePlayer();

  const canvasRef = useRef<HTMLCanvasElement | null>(null);
  const draggingRef = useRef<number | null>(null);
  const hoveredRef = useRef<number | null>(null);
  const [draggingBand, setDraggingBand] = useState<number | null>(null);

  const bandsRef = useRef(eqBands);
  bandsRef.current = eqBands;
  const enabledRef = useRef(eqEnabled);
  enabledRef.current = eqEnabled;
  const visModeRef = useRef<VisualizerMode>(visualizerMode);
  visModeRef.current = visualizerMode;

  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas) return;
    const ctx = canvas.getContext('2d');
    if (!ctx) return;

    let rafId = 0;
    let width = 0;
    let height = 0;

    const resize = () => {
      const rect = canvas.getBoundingClientRect();
      const dpr = Math.min(window.devicePixelRatio || 1, 2);
      width = rect.width;
      height = rect.height;
      canvas.width = Math.max(1, Math.floor(width * dpr));
      canvas.height = Math.max(1, Math.floor(height * dpr));
      ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    };

    resize();
    const ro = new ResizeObserver(resize);
    ro.observe(canvas);

    const draw = () => {
      if (width > 8 && height > 8) {
        ctx.clearRect(0, 0, width, height);
        const bands = bandsRef.current;
        const enabled = enabledRef.current;
        const mode = visModeRef.current;
        const telemetry = telemetryRef.current;

        // 1. Horizontal dB grid & vertical frequency rails
        for (const db of [12, 6, 0, -6, -12]) {
          const y = gainToY(height, db);
          ctx.beginPath();
          ctx.moveTo(0, y);
          ctx.lineTo(width, y);
          ctx.strokeStyle = db === 0 ? 'rgba(255,255,255,0.13)' : 'rgba(255,255,255,0.045)';
          ctx.lineWidth = 1;
          ctx.stroke();
        }
        for (let i = 0; i < EQ_FREQUENCIES.length; i++) {
          const x = bandX(width, i);
          ctx.beginPath();
          ctx.moveTo(x, PAD_Y * 0.5);
          ctx.lineTo(x, height - PAD_Y * 0.5);
          ctx.strokeStyle = 'rgba(255,255,255,0.04)';
          ctx.lineWidth = 1;
          ctx.stroke();
        }

        // 2. Real-time audio FFT spectrum or PCM waveform backdrop
        const usableH = Math.max(1, height - PAD_Y * 2);
        const bottomY = height - PAD_Y * 0.6;

        if (mode === 'spectrum') {
          const count = telemetry.spectrum.length;
          const slotW = width / count;
          const barW = Math.max(2, Math.min(12, slotW * 0.62));
          const inset = (slotW - barW) * 0.5;
          const maxBarH = usableH * 0.88;

          for (let i = 0; i < count; i++) {
            const lvl = telemetry.spectrum[i] ?? 0;
            const peak = telemetry.peaks[i] ?? 0;
            const x = i * slotW + inset;

            if (lvl > 0.005) {
              const bh = Math.max(2, lvl * maxBarH);
              const y = bottomY - bh;
              const alpha = (enabled ? 0.1 + lvl * 0.24 : 0.06 + lvl * 0.12);
              ctx.fillStyle = `rgba(236, 236, 242, ${alpha.toFixed(3)})`;
              ctx.beginPath();
              ctx.roundRect(x, y, barW, bh, Math.min(2.5, barW * 0.35));
              ctx.fill();
            }

            if (peak > 0.025) {
              const py = Math.max(PAD_Y * 0.5, bottomY - Math.max(2, peak * maxBarH) - 2);
              ctx.fillStyle = `rgba(255, 255, 255, ${(0.14 + peak * 0.3).toFixed(3)})`;
              ctx.fillRect(x, py, barW, 1.6);
            }
          }
        } else if (mode === 'waveform') {
          const pts = telemetry.waveform;
          const midY = height * 0.5;
          const amp = usableH * 0.42;
          const stepX = width / Math.max(1, pts.length - 1);

          ctx.beginPath();
          for (let i = 0; i < pts.length; i++) {
            const x = i * stepX;
            const y = Math.max(PAD_Y * 0.5, Math.min(height - PAD_Y * 0.5, midY - pts[i] * amp));
            if (i === 0) ctx.moveTo(x, y);
            else ctx.lineTo(x, y);
          }
          ctx.strokeStyle = enabled ? 'rgba(240,240,245,0.44)' : 'rgba(154,154,162,0.28)';
          ctx.lineWidth = 1.6;
          ctx.stroke();
        }

        // 3. Catmull-Rom 10-band EQ spline
        const pts = bands.map((db, i) => ({
          x: bandX(width, i),
          y: gainToY(height, db),
        }));
        const zeroY = gainToY(height, 0);

        const traceCurve = (closeToZero: boolean) => {
          ctx.beginPath();
          ctx.moveTo(pts[0].x, pts[0].y);
          for (let i = 0; i < pts.length - 1; i++) {
            const p0 = i === 0 ? pts[0] : pts[i - 1];
            const p1 = pts[i];
            const p2 = pts[i + 1];
            const p3 = i + 2 < pts.length ? pts[i + 2] : pts[pts.length - 1];
            const c1x = p1.x + (p2.x - p0.x) / 6;
            const c1y = p1.y + (p2.y - p0.y) / 6;
            const c2x = p2.x - (p3.x - p1.x) / 6;
            const c2y = p2.y - (p3.y - p1.y) / 6;
            ctx.bezierCurveTo(c1x, c1y, c2x, c2y, p2.x, p2.y);
          }
          if (closeToZero) {
            ctx.lineTo(pts[pts.length - 1].x, zeroY);
            ctx.lineTo(pts[0].x, zeroY);
            ctx.closePath();
          }
        };

        traceCurve(true);
        ctx.fillStyle = enabled ? 'rgba(255,255,255,0.06)' : 'rgba(255,255,255,0.02)';
        ctx.fill();

        traceCurve(false);
        ctx.strokeStyle = enabled ? 'rgba(255,255,255,0.14)' : 'rgba(255,255,255,0.05)';
        ctx.lineWidth = 5;
        ctx.stroke();

        traceCurve(false);
        ctx.strokeStyle = enabled ? '#F4F4F6' : '#62626A';
        ctx.lineWidth = 2;
        ctx.stroke();

        // 4. Band anchor nodes
        pts.forEach((p, idx) => {
          const active = draggingRef.current === idx || hoveredRef.current === idx;
          if (enabled && active) {
            ctx.beginPath();
            ctx.arc(p.x, p.y, 11, 0, Math.PI * 2);
            ctx.fillStyle = 'rgba(255,255,255,0.15)';
            ctx.fill();
          }
          const r = active ? 5.6 : 4.5;
          ctx.beginPath();
          ctx.arc(p.x, p.y, r, 0, Math.PI * 2);
          ctx.fillStyle = '#09090B';
          ctx.fill();
          ctx.strokeStyle = active ? '#FFFFFF' : enabled ? '#E4E4E8' : '#62626A';
          ctx.lineWidth = active ? 2.2 : 1.7;
          ctx.stroke();
        });
      }

      rafId = window.requestAnimationFrame(draw);
    };

    rafId = window.requestAnimationFrame(draw);
    return () => {
      window.cancelAnimationFrame(rafId);
      ro.disconnect();
    };
  }, [telemetryRef]);

  const updateFromPointer = (e: React.PointerEvent<HTMLCanvasElement>) => {
    const canvas = canvasRef.current;
    if (!canvas) return;
    const rect = canvas.getBoundingClientRect();
    const x = Math.max(0, Math.min(rect.width, e.clientX - rect.left));
    const y = e.clientY - rect.top;
    const band = nearestBand(rect.width, x);
    draggingRef.current = band;
    hoveredRef.current = band;
    setDraggingBand(band);
    setEqBand(band, yToGain(rect.height, y));
  };

  return (
    <div className="flex h-full flex-col justify-between gap-4">
      {/* Header controls */}
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="flex items-center gap-2.5">
          <span className="text-[14px] font-semibold text-white">10-Band Peaking EQ</span>
          <span className="font-mono-num rounded-full border border-white/[0.1] bg-white/[0.05] px-2 py-0.5 text-[10px] text-[#9A9AA2]">
            32 Hz – 16 kHz
          </span>
        </div>

        <div className="flex items-center gap-2">
          {/* Visualizer mode segmented switcher */}
          <div className="inline-flex rounded-full border border-white/[0.08] bg-black/40 p-0.5 text-[10.5px]">
            {(
              [
                ['spectrum', 'Spectrum'],
                ['waveform', 'Wave'],
                ['off', 'Hide'],
              ] as const
            ).map(([mode, label]) => (
              <button
                key={mode}
                type="button"
                onClick={() => setVisualizerMode(mode)}
                className={`rounded-full px-2.5 py-1 transition-colors ${
                  visualizerMode === mode
                    ? 'bg-white/[0.14] font-medium text-white'
                    : 'text-[#9A9AA2] hover:text-white'
                }`}
              >
                {label}
              </button>
            ))}
          </div>

          {/* Monochrome enable switch */}
          <button
            type="button"
            role="switch"
            aria-checked={eqEnabled}
            aria-label="Toggle 10-band equalizer"
            onClick={() => setEqEnabled(!eqEnabled)}
            className={`relative h-5 w-9 rounded-full border transition-colors ${
              eqEnabled
                ? 'border-white/30 bg-white'
                : 'border-white/15 bg-white/[0.08]'
            }`}
          >
            <span
              className={`block h-3.5 w-3.5 rounded-full transition-transform ${
                eqEnabled
                  ? 'translate-x-[18px] bg-[#09090B]'
                  : 'translate-x-[2px] bg-[#9A9AA2]'
              }`}
            />
          </button>
        </div>
      </div>

      {/* Preset segmented bar (Flat | Club | Bass boost | Vocal | Air) */}
      <div className="grid grid-cols-5 gap-1 rounded-[10px] border border-white/[0.07] bg-black/40 p-1">
        {BUILTIN_PRESETS.map((preset) => {
          const active = eqPreset === preset;
          return (
            <button
              key={preset}
              type="button"
              onClick={() => selectEqPreset(preset)}
              className={`h-7 rounded-[7px] text-[11.5px] transition-colors ${
                active
                  ? 'bg-white/[0.13] font-semibold text-white'
                  : 'text-[#9A9AA2] hover:bg-white/[0.04] hover:text-white'
              }`}
            >
              {preset}
            </button>
          );
        })}
      </div>

      {/* Graph well (recessed #09090B matching Sona's eq_canvas_well) */}
      <div className="rounded-[10px] border border-white/[0.08] bg-[#09090B] px-3 pt-3 pb-2.5">
        {/* Y-axis scale (+12 .. -12) */}
        <div className="flex gap-2">
          <div className="font-mono-num flex h-[196px] w-7 shrink-0 flex-col justify-between py-1 text-right text-[9.5px] text-[#8A8A94]">
            <span>+12</span>
            <span>+6</span>
            <span className="text-[#D4D4DC]">0</span>
            <span>-6</span>
            <span>-12</span>
          </div>

          <canvas
            ref={canvasRef}
            onPointerDown={(e) => {
              e.currentTarget.setPointerCapture(e.pointerId);
              updateFromPointer(e);
            }}
            onPointerMove={(e) => {
              const rect = e.currentTarget.getBoundingClientRect();
              const x = Math.max(0, Math.min(rect.width, e.clientX - rect.left));
              if (draggingRef.current !== null) {
                updateFromPointer(e);
              } else {
                hoveredRef.current = nearestBand(rect.width, x);
              }
            }}
            onPointerUp={(e) => {
              if (draggingRef.current !== null) {
                draggingRef.current = null;
                setDraggingBand(null);
                try {
                  e.currentTarget.releasePointerCapture(e.pointerId);
                } catch {
                  // ignore
                }
              }
            }}
            onPointerLeave={() => {
              if (draggingRef.current === null) {
                hoveredRef.current = null;
              }
            }}
            className={`h-[196px] w-full touch-none ${
              draggingBand !== null ? 'cursor-grabbing' : 'cursor-pointer'
            }`}
          />
        </div>

        {/* Band labels & keyboard-accessible dB readouts (ArrowUp/Down adjusts by 0.5 dB) */}
        <div className="mt-2 flex pl-9">
          {EQ_SHORT_LABELS.map((label, idx) => {
            const db = eqBands[idx] ?? 0;
            const dbText = db > 0.05 ? `+${db.toFixed(0)}` : db < -0.05 ? `${db.toFixed(0)}` : '0';
            return (
              <div
                key={label}
                role="slider"
                tabIndex={0}
                aria-label={`${EQ_FREQUENCIES[idx]} Hz band gain`}
                aria-valuemin={-12}
                aria-valuemax={12}
                aria-valuenow={db}
                aria-valuetext={`${db > 0 ? '+' : ''}${db.toFixed(1)} dB`}
                onKeyDown={(e) => {
                  if (e.key === 'ArrowUp' || e.key === 'ArrowRight') {
                    e.preventDefault();
                    setEqBand(idx, db + 0.5);
                  } else if (e.key === 'ArrowDown' || e.key === 'ArrowLeft') {
                    e.preventDefault();
                    setEqBand(idx, db - 0.5);
                  } else if (e.key === 'Home') {
                    e.preventDefault();
                    setEqBand(idx, -12);
                  } else if (e.key === 'End') {
                    e.preventDefault();
                    setEqBand(idx, 12);
                  } else if (e.key === '0') {
                    e.preventDefault();
                    setEqBand(idx, 0);
                  }
                }}
                className="flex flex-1 cursor-ns-resize flex-col items-center gap-0.5 rounded py-0.5 hover:bg-white/[0.05]"
              >
                <span className="text-[10px] font-medium text-[#A1A1AA]">{label}</span>
                <span
                  className={`font-mono-num text-[9.5px] ${
                    !eqEnabled
                      ? 'text-[#71717A]'
                      : Math.abs(db) > 0.05
                        ? 'text-white'
                        : 'text-[#8A8A94]'
                  }`}
                >
                  {dbText}
                </span>
              </div>
            );
          })}
        </div>
      </div>

      {/* Preamp slider & Reset */}
      <div className="flex flex-col gap-2">
        <div className="flex items-center justify-between text-[12px]">
          <span className="font-medium text-[#E4E4E8]">Preamp headroom</span>
          <div className="flex items-center gap-2">
            <button
              type="button"
              onClick={resetEq}
              className="inline-flex items-center gap-1 rounded px-2 py-0.5 text-[11px] text-[#9A9AA2] transition-colors hover:bg-white/[0.06] hover:text-white"
            >
              <RotateCcw className="h-3 w-3" />
              Reset
            </button>
            <span className="font-mono-num rounded-full border border-white/[0.09] bg-white/[0.06] px-2.5 py-0.5 text-[11px] text-[#F4F4F6]">
              {preampDb > 0 ? `+${preampDb.toFixed(1)}` : preampDb.toFixed(1)} dB
            </span>
          </div>
        </div>
        <input
          type="range"
          min={-12}
          max={12}
          step={0.5}
          value={preampDb}
          aria-label="Equalizer preamp gain in decibels"
          onChange={(e) => setPreampDb(Number(e.target.value))}
          className="sona-slider w-full"
          style={{
            background: `linear-gradient(to right, rgba(255,255,255,0.75) ${((preampDb + 12) / 24) * 100}%, rgba(255,255,255,0.12) ${((preampDb + 12) / 24) * 100}%)`,
            borderRadius: '999px',
            height: '3px',
          }}
        />
      </div>
    </div>
  );
}
