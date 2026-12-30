import { ArrowUpRight, Check, Minus } from 'lucide-react';
import { GitHubIcon } from './Navbar';

const NEVER_INCLUDED = [
  'Premium tiers or monthly subscriptions',
  'Paid features or locked equalizer presets',
  'Artificial playback or queue limits',
  'Paid updates, telemetry, or license keys',
];

const ALWAYS_YOURS = [
  'Download and use Windows, Android, and DeckDaemon free forever',
  'Inspect every line of Rust and Kotlin source code',
  'Fork, modify, and self-host Listen Together & Connect rooms',
  'Open issues, suggest improvements, and contribute',
];

const LINKS = [
  { label: 'Sona Windows (Rust)', meta: 'kyleusdev/sona', href: 'https://github.com/kyleusdev/sona' },
  {
    label: 'Sona Android (Kotlin)',
    meta: 'kyleusdev/sona/tree/main/android',
    href: 'https://github.com/kyleusdev/sona/tree/main/android',
  },
  { label: 'Releases (EXE & APK)', meta: 'kyleusdev/sona/releases', href: 'https://github.com/kyleusdev/sona/releases' },
  { label: 'Issues', meta: 'kyleusdev/sona/issues', href: 'https://github.com/kyleusdev/sona/issues' },
  { label: 'Pull Requests', meta: 'kyleusdev/sona/pulls', href: 'https://github.com/kyleusdev/sona/pulls' },
  { label: 'MIT License', meta: 'LICENSE', href: 'https://github.com/kyleusdev/sona/blob/main/LICENSE' },
];

/**
 * Open-source philosophy manifesto directly expressing what Sona refuses to include
 * alongside what stays permanently open to every listener and contributor.
 */
export function OpenSourceSection() {
  return (
    <section id="open-source" className="scroll-mt-20 py-20 md:py-28">
      <div className="wrap-narrow">
        <div data-taste-enter="rise" className="text-center">
          <h2 className="text-[clamp(2.2rem,4.6vw,3.55rem)] font-medium leading-[1.04] tracking-[-0.04em] text-[#F5F5F7]">
            Free software. No catch.
          </h2>
          <p className="mx-auto mt-4 max-w-[54ch] text-[16px] leading-[1.6] text-[#F5F5F7]/68">
            Sona is an independent MIT-licensed open-source project for Windows and Android. Nothing
            is for sale, nothing is gated, and your listening stays on your own devices.
          </p>
        </div>

        {/* Minimalist two-column manifesto inside a dual-surface bezel frame */}
        <div
          data-taste-enter="scale"
          data-enter-index="1"
          className="bezel-card mt-11 grid grid-cols-1 gap-2 md:grid-cols-2"
        >
          <div className="p-6 sm:p-8">
            <div className="text-[12px] font-medium tracking-[0.02em] text-[#8C8C96]">
              Never included
            </div>
            <ul className="mt-4 space-y-3 text-[14.5px] leading-[1.5] text-[#A8A8B2]">
              {NEVER_INCLUDED.map((item) => (
                <li key={item} className="flex items-start gap-2.5">
                  <Minus className="mt-1 h-3.5 w-3.5 shrink-0 text-[#71717A]" />
                  <span>{item}</span>
                </li>
              ))}
            </ul>
          </div>

          <div className="bezel-art p-6 sm:p-8">
            <div className="text-[12px] font-medium tracking-[0.02em] text-[#E4E4E8]">
              Always yours
            </div>
            <ul className="mt-4 space-y-3 text-[14.5px] leading-[1.5] text-[#F5F5F7]">
              {ALWAYS_YOURS.map((item) => (
                <li key={item} className="flex items-start gap-2.5">
                  <Check className="mt-1 h-3.5 w-3.5 shrink-0 text-[#F5F5F7]" />
                  <span>{item}</span>
                </li>
              ))}
            </ul>
          </div>
        </div>

        {/* Clean Swiss hairline repository index */}
        <div
          data-taste-enter="rise"
          data-enter-index="2"
          className="mt-10 divide-y divide-white/[0.08] border-y border-white/[0.08]"
        >
          {LINKS.map((item) => (
            <a
              key={item.href}
              href={item.href}
              target="_blank"
              rel="noreferrer"
              className="group flex items-center justify-between gap-4 py-4 transition-colors hover:bg-white/[0.025] sm:px-3"
            >
              <span className="flex items-center gap-3 text-[14.5px] font-medium text-[#F5F5F7]">
                <GitHubIcon className="h-4 w-4 text-[#8C8C96] transition-colors group-hover:text-white" />
                {item.label}
              </span>
              <span className="font-mono-num inline-flex items-center gap-1.5 text-[12px] text-[#8C8C96] transition-colors group-hover:text-white">
                {item.meta}
                <ArrowUpRight className="taste-arrow h-3.5 w-3.5" />
              </span>
            </a>
          ))}
        </div>
      </div>
    </section>
  );
}
