import { CSSProperties, useEffect, useRef } from 'react';
import { prefersReducedMotion } from '../hooks/useTasteMotion';
import { GitHubIcon } from './Navbar';

const WORDMARK_LETTERS = ['S', 'O', 'N', 'A'];

/**
 * Closing Dawn Horizon finale modeled on tasteskill.dev's `foot-sunrise`:
 * - Scroll-reactive rising studio horizon glow + breathing ember (`fs-glow` / `fs-ember`)
 * - Giant sculptural rising SONA wordmark with per-letter scroll parallax
 * - Clean minimal footer navigation with underline-draw hover and photo credits.
 */
export function Footer() {
  const footerRef = useRef<HTMLElement | null>(null);

  useEffect(() => {
    const el = footerRef.current;
    if (!el) return;

    const io = new IntersectionObserver(
      ([entry]) => {
        el.dataset.awake = entry.isIntersecting ? 'true' : 'false';
      },
      { threshold: 0.02 },
    );
    io.observe(el);

    if (prefersReducedMotion()) {
      el.style.setProperty('--horizon-p', '1');
      return () => io.disconnect();
    }

    let rafId = 0;
    const update = () => {
      rafId = 0;
      const rect = el.getBoundingClientRect();
      const vh = window.innerHeight || 1;
      const raw = (vh - rect.top) / (vh * 0.72 + rect.height * 0.35);
      const clamped = Math.max(0.2, Math.min(1, raw));
      el.style.setProperty('--horizon-p', clamped.toFixed(3));
    };

    const schedule = () => {
      if (!rafId) rafId = window.requestAnimationFrame(update);
    };

    update();
    window.addEventListener('scroll', schedule, { passive: true });
    window.addEventListener('resize', schedule, { passive: true });
    return () => {
      io.disconnect();
      if (rafId) window.cancelAnimationFrame(rafId);
      window.removeEventListener('scroll', schedule);
      window.removeEventListener('resize', schedule);
    };
  }, []);

  return (
    <footer
      ref={footerRef}
      data-awake="true"
      className="closing-horizon border-t border-white/[0.08] pt-28 pb-6 md:pt-36"
    >
      <div aria-hidden="true" className="fs-glow" />
      <div aria-hidden="true" className="studio-grain absolute inset-0" />

      <div className="wrap-narrow relative z-10 text-center">
        <div
          data-taste-enter="rise"
          className="flex items-center justify-center gap-2.5 text-[16.5px] font-medium tracking-[-0.02em] text-[#F5F5F7]"
        >
          <img src="./sona-logo.svg" alt="Sona" width={22} height={22} className="h-[22px] w-[22px]" />
          <span>Sona</span>
        </div>

        <p
          data-taste-enter="rise"
          data-enter-index="1"
          className="mt-5 text-[clamp(2.25rem,5.4vw,3.9rem)] font-medium leading-[1.02] tracking-[-0.042em] text-[#F5F5F7]"
        >
          Just music. Nothing else.
        </p>

        <nav
          aria-label="Footer"
          className="mt-10 flex flex-wrap items-center justify-center gap-x-7 gap-y-3 text-[14px] text-[#F5F5F7]/74"
        >
          <a href="#overview" className="taste-link hover:text-white">
            Overview
          </a>
          <a href="#projects" className="taste-link hover:text-white">
            Apps
          </a>
          <a href="#android" className="taste-link hover:text-white">
            Android
          </a>
          <a href="#features" className="taste-link hover:text-white">
            Architecture
          </a>
          <a
            href="https://github.com/kyleusdev/sona"
            target="_blank"
            rel="noreferrer"
            className="taste-link inline-flex items-center gap-1.5 hover:text-white"
          >
            <GitHubIcon className="h-3.5 w-3.5" />
            GitHub
          </a>
          <a
            href="https://github.com/kyleusdev/sona/releases"
            target="_blank"
            rel="noreferrer"
            className="taste-link hover:text-white"
          >
            Releases
          </a>
        </nav>

        <div className="mt-14 space-y-2 border-t border-white/[0.09] pt-6 text-[12px] text-[#8C8C96]">
          <div className="flex flex-col items-center justify-between gap-2 sm:flex-row">
            <p>© 2026 Sona Contributors. MIT License.</p>
            <p>Not affiliated with YouTube, Google, SoundCloud, Spotify, or Discord.</p>
          </div>
          <p className="text-[11px] text-[#8C8C96]/78 sm:text-left">
            Demo album photography via Wikimedia Commons: Barry Marsh (Public Domain Mark 1.0), Eric
            Kilby (CC BY-SA 2.0), Vincent van Zeijst (CC BY-SA 3.0).
          </p>
        </div>
      </div>

      {/* Giant scroll-rising sculptural SONA horizon wordmark (tasteskill.dev foot-sunrise) */}
      <div aria-hidden="true" className="fs-fit relative z-10 mt-10">
        <div className="fs-word">
          {WORDMARK_LETTERS.map((ch, idx) => (
            <span key={ch} style={{ '--l': idx } as CSSProperties}>
              {ch}
            </span>
          ))}
        </div>
      </div>
    </footer>
  );
}
