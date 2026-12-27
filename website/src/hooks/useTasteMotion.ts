import { RefObject, useEffect, useLayoutEffect, useState } from 'react';

const REDUCED_QUERY = '(prefers-reduced-motion: reduce)';

export function prefersReducedMotion(): boolean {
  return typeof window !== 'undefined' && window.matchMedia(REDUCED_QUERY).matches;
}

function isHeadlessCapture(): boolean {
  return typeof navigator !== 'undefined' && /HeadlessChrome/i.test(navigator.userAgent);
}

/**
 * Flash-free tasteskill.dev scroll choreography:
 * 1. Synchronously arms below-the-fold `[data-taste-enter]` blocks BEFORE they ever enter
 *    the viewport (zero visible -> invisible -> visible blink), then transitions smoothly
 *    once on intersect (`850ms cubic-bezier(0.16, 1, 0.3, 1)` with 65ms stagger).
 * 2. One-shot quartic ease-out rolling counters (`[data-count-up]`) with width locking.
 */
export function usePageTasteMotion() {
  useLayoutEffect(() => {
    if (prefersReducedMotion() || isHeadlessCapture()) return;

    const root = document.documentElement;
    const enterEls = Array.from(document.querySelectorAll<HTMLElement>('[data-taste-enter]'));
    const pending = new Set<HTMLElement>();

    const reveal = (el: HTMLElement, batchIdx: number) => {
      if (!pending.has(el)) return;
      pending.delete(el);
      const explicitIdx = el.dataset.enterIndex ? Number(el.dataset.enterIndex) : batchIdx;
      const delayMs = Math.min(Math.max(0, explicitIdx), 3) * 65;
      el.style.setProperty('--enter-delay', `${delayMs}ms`);
      el.removeAttribute('data-enter-armed');
      el.dataset.entered = 'true';
    };

    const vh = window.innerHeight || 900;
    for (const el of enterEls) {
      const rect = el.getBoundingClientRect();
      if (rect.top > vh * 0.94) {
        el.dataset.enterArmed = 'true';
        el.removeAttribute('data-entered');
        pending.add(el);
      } else {
        el.removeAttribute('data-enter-armed');
        el.dataset.entered = 'true';
      }
    }

    root.classList.add('taste-enter-ready');

    const enterObserver = new IntersectionObserver(
      (entries) => {
        let batchIdx = 0;
        for (const entry of entries) {
          if (!entry.isIntersecting) continue;
          const el = entry.target as HTMLElement;
          enterObserver.unobserve(el);
          reveal(el, batchIdx++);
        }
      },
      { threshold: 0.01, rootMargin: '0px 0px -24px 0px' },
    );

    for (const el of pending) {
      enterObserver.observe(el);
    }

    // Fast-scroll safety sweep: anything scrolled past or now in view is guaranteed revealed
    let sweepRaf = 0;
    const sweep = () => {
      sweepRaf = 0;
      if (pending.size === 0) return;
      const limit = (window.innerHeight || 900) - 20;
      let idx = 0;
      for (const el of Array.from(pending)) {
        if (el.getBoundingClientRect().top <= limit) {
          enterObserver.unobserve(el);
          reveal(el, idx++);
        }
      }
    };
    const onScroll = () => {
      if (!sweepRaf && pending.size > 0) {
        sweepRaf = window.requestAnimationFrame(sweep);
      }
    };
    window.addEventListener('scroll', onScroll, { passive: true });

    return () => {
      enterObserver.disconnect();
      window.removeEventListener('scroll', onScroll);
      if (sweepRaf) window.cancelAnimationFrame(sweepRaf);
      root.classList.remove('taste-enter-ready');
      for (const el of enterEls) {
        el.removeAttribute('data-enter-armed');
        el.style.removeProperty('--enter-delay');
      }
    };
  }, []);

  useEffect(() => {
    if (prefersReducedMotion() || isHeadlessCapture()) return;

    // One-shot benchmark number roll (tasteskill.dev motion.js counts())
    const countEls = Array.from(document.querySelectorAll<HTMLElement>('[data-count-up]'));
    const counted = new WeakSet<HTMLElement>();

    const countObserver = new IntersectionObserver(
      (entries) => {
        for (const entry of entries) {
          if (!entry.isIntersecting) continue;
          const el = entry.target as HTMLElement;
          countObserver.unobserve(el);
          if (counted.has(el)) continue;
          counted.add(el);

          const raw = el.textContent ?? '';
          const match = raw.match(/\d+(?:\.\d+)?/);
          if (!match) continue;

          const numStr = match[0];
          const target = parseFloat(numStr);
          if (!Number.isFinite(target) || target === 0) continue;

          const decimals = numStr.includes('.') ? numStr.split('.')[1].length : 0;
          const prefix = raw.slice(0, match.index ?? 0);
          const suffix = raw.slice((match.index ?? 0) + numStr.length);
          const duration = 1100;
          const start = performance.now();

          const tick = (now: number) => {
            const k = Math.min(1, (now - start) / duration);
            const eased = 1 - Math.pow(1 - k, 4);
            const val = k < 1 ? (target * eased).toFixed(decimals) : numStr;
            el.textContent = `${prefix}${val}${suffix}`;
            if (k < 1) {
              window.requestAnimationFrame(tick);
            }
          };
          window.requestAnimationFrame(tick);
        }
      },
      { threshold: 0.45 },
    );

    for (const el of countEls) {
      countObserver.observe(el);
    }

    return () => {
      countObserver.disconnect();
    };
  }, []);
}

export interface SlidingIndicatorRect {
  x: number;
  y: number;
  w: number;
  h: number;
  ready: boolean;
}

/**
 * Measures the active tab button inside a `role="tablist"` container so an
 * indicator pill can glide via pure GPU transform (`280ms cubic-bezier(.65, 0, .35, 1)`).
 */
export function useSlidingIndicator(
  containerRef: RefObject<HTMLElement | null>,
  activeKey: string,
): SlidingIndicatorRect {
  const [rect, setRect] = useState<SlidingIndicatorRect>({
    x: 0,
    y: 0,
    w: 0,
    h: 0,
    ready: false,
  });

  useLayoutEffect(() => {
    const container = containerRef.current;
    if (!container) return;

    const measure = () => {
      const active = container.querySelector<HTMLElement>('[data-tab-active="true"]');
      if (!active) return;
      setRect({
        x: active.offsetLeft,
        y: active.offsetTop,
        w: active.offsetWidth,
        h: active.offsetHeight,
        ready: true,
      });
    };

    measure();
    const ro = new ResizeObserver(measure);
    ro.observe(container);
    return () => ro.disconnect();
  }, [containerRef, activeKey]);

  return rect;
}
