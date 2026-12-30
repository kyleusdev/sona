import { useEffect, useRef, useState } from 'react';
import { Menu, X } from 'lucide-react';

const NAV_LINKS = [
  { label: 'Overview', href: '#overview', id: 'overview' },
  { label: 'Apps', href: '#projects', id: 'projects' },
  { label: 'Android', href: '#android', id: 'android' },
  { label: 'Architecture', href: '#features', id: 'features' },
  { label: 'Open Source', href: '#open-source', id: 'open-source' },
];

export function GitHubIcon({ className = 'h-4 w-4' }: { className?: string }) {
  return (
    <svg viewBox="0 0 24 24" fill="currentColor" aria-hidden="true" className={className}>
      <path d="M12 2C6.477 2 2 6.484 2 12.017c0 4.425 2.865 8.18 6.839 9.504.5.092.682-.217.682-.483 0-.237-.008-.868-.013-1.703-2.782.605-3.369-1.343-3.369-1.343-.454-1.158-1.11-1.466-1.11-1.466-.908-.62.069-.608.069-.608 1.003.07 1.53 1.032 1.53 1.032.892 1.53 2.341 1.088 2.91.832.092-.647.35-1.088.636-1.338-2.22-.253-4.555-1.113-4.555-4.951 0-1.093.39-1.988 1.029-2.688-.103-.253-.446-1.272.098-2.65 0 0 .84-.27 2.75 1.026A9.564 9.564 0 0112 6.844c.85.004 1.705.115 2.504.337 1.909-1.296 2.747-1.027 2.747-1.027.546 1.379.202 2.398.1 2.651.64.7 1.028 1.595 1.028 2.688 0 3.848-2.339 4.695-4.566 4.943.359.309.678.92.678 1.855 0 1.338-.012 2.419-.012 2.747 0 .268.18.58.688.482A10.019 10.019 0 0022 12.017C22 6.484 17.522 2 12 2z" />
    </svg>
  );
}

/**
 * Floating minimal navigation bar with tasteskill.dev smart scroll-tucking
 * (`data-tucked="true"` hides gently while scrolling down past the hero and
 * glides back on upward scroll or focus) + directional underline draw.
 */
export function Navbar() {
  const [scrolled, setScrolled] = useState(false);
  const [tucked, setTucked] = useState(false);
  const [activeId, setActiveId] = useState<string>('overview');
  const [mobileOpen, setMobileOpen] = useState(false);
  const lastYRef = useRef(0);

  useEffect(() => {
    const sectionIds = ['overview', 'demo', 'projects', 'android', 'features', 'open-source'];

    const onScroll = () => {
      const y = window.scrollY;
      setScrolled(y > 28);

      // Smart scroll-tuck matching tasteskill.dev: tuck while scrolling down past 180px, show on scroll up
      const dy = y - lastYRef.current;
      if (y < 140) {
        setTucked(false);
      } else if (dy > 8) {
        setTucked(true);
      } else if (dy < -5) {
        setTucked(false);
      }
      lastYRef.current = y;

      const probe = y + window.innerHeight * 0.34;
      let current = 'overview';
      for (const id of sectionIds) {
        const el = document.getElementById(id);
        if (el && el.offsetTop <= probe) {
          current = id === 'demo' ? 'overview' : id;
        }
      }
      setActiveId(current);
    };

    lastYRef.current = window.scrollY;
    onScroll();
    window.addEventListener('scroll', onScroll, { passive: true });
    return () => window.removeEventListener('scroll', onScroll);
  }, []);

  const isTucked = tucked && !mobileOpen;

  return (
    <header
      data-tucked={isTucked ? 'true' : 'false'}
      onFocus={() => setTucked(false)}
      className="taste-nav-shell fixed inset-x-0 top-3 z-50 px-4 md:top-4"
    >
      <div
        className={`wrap-wide flex h-12 items-center justify-between rounded-[14px] px-3 transition-colors duration-300 md:grid md:h-[52px] md:grid-cols-[1fr_auto_1fr] md:px-4 ${
          scrolled || mobileOpen
            ? 'bg-[#0B0B0F]/92 shadow-[inset_0_1px_0_rgba(255,255,255,0.09),0_0_0_1px_rgba(255,255,255,0.1),0_14px_36px_-14px_rgba(0,0,0,0.88)] backdrop-blur-md'
            : 'bg-transparent'
        }`}
      >
        <a
          href="#overview"
          className="flex w-fit items-center gap-2 text-[15.5px] font-semibold tracking-[-0.03em] text-[#F5F5F7]"
        >
          <img
            src="./sona-logo.svg"
            alt="Sona"
            width={20}
            height={20}
            className="h-5 w-5 shrink-0"
          />
          <span>Sona</span>
        </a>

        <nav aria-label="Primary" className="hidden items-center gap-1 md:flex">
          {NAV_LINKS.map((item) => {
            const active = activeId === item.id;
            return (
              <a
                key={item.href}
                href={item.href}
                aria-current={active ? 'location' : undefined}
                className={`taste-nav-link rounded-[8px] px-3 py-1.5 text-[13.5px] font-medium ${
                  active ? 'text-[#F5F5F7]' : 'text-[#F5F5F7]/68 hover:text-[#F5F5F7]'
                }`}
              >
                {item.label}
              </a>
            );
          })}
        </nav>

        <div className="flex items-center justify-end gap-2">
          <a
            href="https://github.com/kyleusdev/sona"
            target="_blank"
            rel="noreferrer"
            className="btn-primary inline-flex h-9 items-center gap-2 rounded-[10px] bg-[#F5F5F7] px-3.5 text-[13.5px] font-medium text-[#09090B] hover:bg-white"
          >
            <GitHubIcon className="h-3.5 w-3.5" />
            <span>GitHub</span>
          </a>

          <button
            type="button"
            onClick={() => setMobileOpen((v) => !v)}
            aria-label={mobileOpen ? 'Close navigation menu' : 'Open navigation menu'}
            aria-expanded={mobileOpen}
            className="inline-flex h-9 w-9 items-center justify-center rounded-[9px] bg-white/[0.08] text-[#F5F5F7] transition-colors hover:bg-white/[0.14] md:hidden"
          >
            {mobileOpen ? <X className="h-4 w-4" /> : <Menu className="h-4 w-4" />}
          </button>
        </div>
      </div>

      {mobileOpen && (
        <nav
          aria-label="Mobile navigation"
          className="tab-swap wrap-wide mt-2 rounded-[14px] bg-[#0F0F13]/96 p-2 shadow-[0_0_0_1px_rgba(255,255,255,0.12),0_24px_48px_rgba(0,0,0,0.88)] backdrop-blur-md md:hidden"
        >
          {NAV_LINKS.map((item) => (
            <a
              key={item.href}
              href={item.href}
              onClick={() => setMobileOpen(false)}
              className="flex h-12 items-center rounded-[10px] px-3.5 text-[15px] font-medium text-[#F5F5F7] hover:bg-white/[0.06]"
            >
              {item.label}
            </a>
          ))}
        </nav>
      )}
    </header>
  );
}
