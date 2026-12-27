import { useEffect, useRef } from 'react';
import { usePlayer } from '../context/PlayerContext';

interface WaveMeshCanvasProps {
  className?: string;
  /** Keep gentle ambient drift even when player is paused (true for Hero backdrop) */
  ambientDrift?: boolean;
  layerCount?: number;
}

function smoothstep(edge0: number, edge1: number, x: number): number {
  const t = Math.max(0, Math.min(1, (x - edge0) / (edge1 - edge0)));
  return t * t * (3 - 2 * t);
}

function mixChannel(a: number, b: number, t: number): number {
  return Math.round(a + (b - a) * t);
}

/**
 * Ported faithfully from Sona's Rust `src/ui/animations.rs` (`draw_wave_layers`):
 * 30 depth-faded monochrome silver-white perspective wireframe strands floating cleanly over `#09090B`,
 * responding smoothly to real Web Audio `rmsEnergy` with zero jitter.
 */
export function WaveMeshCanvas({
  className = '',
  ambientDrift = true,
  layerCount = 28,
}: WaveMeshCanvasProps) {
  const canvasRef = useRef<HTMLCanvasElement | null>(null);
  const { isPlaying, telemetryRef } = usePlayer();
  const playingRef = useRef(isPlaying);
  playingRef.current = isPlaying;

  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas) return;
    const ctx = canvas.getContext('2d');
    if (!ctx) return;

    const prefersReduced =
      typeof window !== 'undefined' &&
      window.matchMedia('(prefers-reduced-motion: reduce)').matches;

    let rafId = 0;
    let phase = 1.4;
    let lastTime = performance.now();
    let width = 0;
    let height = 0;
    let dpr = 1;

    const resize = () => {
      const rect = canvas.getBoundingClientRect();
      dpr = Math.min(window.devicePixelRatio || 1, 2);
      width = rect.width;
      height = rect.height;
      canvas.width = Math.max(1, Math.floor(width * dpr));
      canvas.height = Math.max(1, Math.floor(height * dpr));
      ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    };

    resize();
    const ro = new ResizeObserver(resize);
    ro.observe(canvas);

    const drawFrame = (t: number, ampScale: number) => {
      if (width < 16 || height < 16) return;
      ctx.clearRect(0, 0, width, height);

      const layers = layerCount;
      const steps = 68;

      for (let layer = layers - 1; layer >= 0; layer--) {
        const z = layer / Math.max(1, layers - 1);
        const depthFade = 1 - z * 0.8;
        const baseY = height * (0.54 + (z - 0.5) * 0.46);

        ctx.beginPath();
        for (let s = 0; s <= steps; s++) {
          const u = s / steps;
          const x = u * width;

          const leftEnv = smoothstep(0.04, 0.30, u);
          const rightEnv = 1 - 0.1 * smoothstep(0.92, 1.0, u);

          const ridge1 = Math.exp(-Math.pow((u - 0.55) / 0.18, 2));
          const ridge2 = Math.exp(-Math.pow((u - 0.84) / 0.16, 2));
          const macroRidge = (0.24 + 0.94 * ridge1 + 1.02 * ridge2) * leftEnv * rightEnv;

          const w1 = Math.sin(u * 5.6 - t + z * 3.0) * 0.54;
          const w2 = Math.cos(u * 9.8 + t * 0.72 - z * 4.4) * 0.26;
          const w3 = Math.sin(u * 15.2 - t * 1.12 + z * 6.2) * 0.12;
          const elevation = (w1 + w2 + w3) * macroRidge * (height * 0.36) * ampScale;

          const zLift = Math.sin(z * Math.PI - 1.1) * (height * 0.1) * leftEnv;
          const y = Math.max(2, Math.min(height - 2, baseY - elevation - zLift));

          if (s === 0) ctx.moveTo(x, y);
          else ctx.lineTo(x, y);
        }

        // Bright crest -> Mid strand -> Deep strand (monochrome platinum)
        let r: number;
        let g: number;
        let b: number;
        if (z < 0.45) {
          const f = z / 0.45;
          r = mixChannel(240, 168, f);
          g = mixChannel(240, 168, f);
          b = mixChannel(245, 178, f);
        } else {
          const f = (z - 0.45) / 0.55;
          r = mixChannel(168, 82, f);
          g = mixChannel(168, 82, f);
          b = mixChannel(178, 92, f);
        }

        const alpha = Math.max(0.035, Math.min(0.42, 0.045 + 0.36 * depthFade * depthFade));
        ctx.strokeStyle = `rgba(${r}, ${g}, ${b}, ${alpha.toFixed(3)})`;
        ctx.lineWidth = 0.68 + 0.72 * (1 - z);
        ctx.stroke();
      }
    };

    if (prefersReduced) {
      drawFrame(phase, 0.82);
      return () => ro.disconnect();
    }

    const loop = (now: number) => {
      const dt = Math.min(0.05, Math.max(0, (now - lastTime) / 1000));
      lastTime = now;

      const playing = playingRef.current;
      const rms = telemetryRef.current.rmsEnergy;

      if (playing) {
        phase += dt * (0.68 + rms * 0.72);
        drawFrame(phase, 0.86 + rms * 0.34);
      } else if (ambientDrift) {
        phase += dt * 0.22;
        drawFrame(phase, 0.78);
      } else {
        drawFrame(phase, 0.78);
      }

      rafId = window.requestAnimationFrame(loop);
    };

    rafId = window.requestAnimationFrame(loop);
    return () => {
      window.cancelAnimationFrame(rafId);
      ro.disconnect();
    };
  }, [ambientDrift, layerCount, telemetryRef]);

  return (
    <canvas
      ref={canvasRef}
      aria-hidden="true"
      className={`pointer-events-none block h-full w-full ${className}`}
    />
  );
}
