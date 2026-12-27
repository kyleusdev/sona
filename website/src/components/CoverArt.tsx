import { DemoTrack } from '../data/demoTracks';

export const COVER_ART_META: Record<
  DemoTrack['coverVariant'],
  { src: string; alt: string; objectPosition: string; filter: string }
> = {
  signal: {
    src: './covers/still-signal.webp',
    alt: 'Quiet fjord beneath rust-toned mountain slopes and low clouds in the Westfjords',
    objectPosition: '50% 48%',
    filter: 'contrast(1.06) saturate(0.92) brightness(0.96)',
  },
  corridor: {
    src: './covers/glass-corridor.webp',
    alt: 'Long-exposure silver sea mist over dark basalt shoreline in Iceland',
    objectPosition: '42% 58%',
    filter: 'contrast(1.08) saturate(0.84) brightness(0.92)',
  },
  rail: {
    src: './covers/after-midnight-rail.webp',
    alt: 'Stepped cliffs dusted with snow under an Atlantic squall in the Faroe Islands',
    objectPosition: '52% 52%',
    filter: 'contrast(1.06) saturate(0.88) brightness(0.9)',
  },
  silicon: {
    src: './covers/zero-floor.webp',
    alt: 'Wind-ruffled monochrome surf breaking along dark volcanic scree in Eastfjords',
    objectPosition: '46% 54%',
    filter: 'contrast(1.1) saturate(0.68) brightness(0.9)',
  },
};

interface CoverArtProps {
  variant: DemoTrack['coverVariant'];
  title?: string;
  className?: string;
  size?: number;
}

/**
 * Real fine-art Nordic photography sleeves cropped cleanly to 1:1 with subtle
 * darkroom vignette grading and crisp hairline framing.
 */
export function CoverArt({ variant, title, className = '', size }: CoverArtProps) {
  const style = size ? { width: size, height: size } : undefined;
  const meta = COVER_ART_META[variant];

  return (
    <div
      style={style}
      className={`relative overflow-hidden bg-[#101014] select-none ${className}`}
    >
      <img
        src={meta.src}
        alt={title ? `${title} album cover — ${meta.alt}` : meta.alt}
        loading="eager"
        decoding="async"
        className="h-full w-full object-cover"
        style={{
          objectPosition: meta.objectPosition,
          filter: meta.filter,
        }}
      />
      <div
        aria-hidden="true"
        className="pointer-events-none absolute inset-0"
        style={{
          background:
            'radial-gradient(120% 100% at 50% 0%, transparent 45%, rgba(6, 6, 9, 0.38) 100%)',
          boxShadow: 'inset 0 0 0 1px rgba(255, 255, 255, 0.11)',
        }}
      />
    </div>
  );
}
