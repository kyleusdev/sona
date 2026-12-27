export type TrackSourceKind = 'local' | 'ytm' | 'soundcloud';

export interface LyricLine {
  timestampMs: number;
  endMs?: number;
  text: string;
}

export interface SynthPattern {
  bpm: number;
  /** Four 4-note MIDI chords cycling every 2 bars */
  chords: [number, number, number, number][];
  /** Bass MIDI root notes per chord */
  bass: number[];
  /** Pentatonic / melodic pluck MIDI notes */
  melody: (number | null)[];
  /** Kick pattern over 16 sixteenth-steps */
  kickSteps: number[];
  /** Brushed hi-hat steps over 16 sixteenth-steps */
  hatSteps: number[];
  padCutoff: number;
  pluckWave: OscillatorType;
}

export interface DemoTrack {
  id: string;
  title: string;
  artist: string;
  album: string;
  durationSec: number;
  source: TrackSourceKind;
  sourceLabel: string;
  formatTag: string;
  lyricsSource: 'Musixmatch · Word Sync' | 'LRCLIB · Line Sync';
  coverVariant: 'signal' | 'corridor' | 'rail' | 'silicon';
  /** Subtle dark desaturated backdrop tint for fullscreen blurred ambiance (never bright/neon) */
  backdropTone: string;
  lyrics: LyricLine[];
  synth: SynthPattern;
}

export const EQ_FREQUENCIES = [32, 64, 125, 250, 500, 1000, 2000, 4000, 8000, 16000] as const;
export const EQ_SHORT_LABELS = ['31', '62', '125', '250', '500', '1k', '2k', '4k', '8k', '16k'] as const;

export type EqPresetId = 'Flat' | 'Club' | 'Bass boost' | 'Vocal' | 'Air' | 'Custom';

export const EQ_PRESETS: Record<
  Exclude<EqPresetId, 'Custom'>,
  { bands: number[]; preampDb: number }
> = {
  Flat: {
    bands: [0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    preampDb: 0,
  },
  Club: {
    bands: [2.0, 3.5, 2.5, 0.5, 0.0, 1.5, 2.5, 2.0, 1.5, 1.0],
    preampDb: -1.0,
  },
  'Bass boost': {
    bands: [5.5, 4.5, 3.0, 1.0, 0.0, 0.0, 0.0, 0.5, 1.0, 1.0],
    preampDb: -2.0,
  },
  Vocal: {
    bands: [-2.0, -1.5, 0.0, 2.5, 4.0, 4.0, 3.0, 1.5, 0.0, -1.0],
    preampDb: -1.0,
  },
  Air: {
    bands: [0.0, 0.0, 0.0, 0.0, 0.5, 1.0, 2.0, 3.5, 4.5, 5.0],
    preampDb: -1.0,
  },
};

export const BUILTIN_PRESETS: Exclude<EqPresetId, 'Custom'>[] = [
  'Flat',
  'Club',
  'Bass boost',
  'Vocal',
  'Air',
];

export const PLAYBACK_SPEEDS = [0.75, 1, 1.25, 1.5] as const;

export const DEMO_TRACKS: DemoTrack[] = [
  {
    id: 'still-signal',
    title: 'Still Signal',
    artist: 'Kaito Mercer',
    album: 'Quiet Precision',
    durationSec: 72,
    source: 'local',
    sourceLabel: 'Local FLAC',
    formatTag: 'FLAC · 48 kHz',
    lyricsSource: 'Musixmatch · Word Sync',
    coverVariant: 'signal',
    backdropTone: '#3c251b',
    synth: {
      bpm: 94,
      // Dm9 -> Bbmaj7 -> Gm9 -> A7sus4
      chords: [
        [50, 57, 60, 64],
        [46, 53, 57, 62],
        [43, 50, 53, 57],
        [45, 52, 55, 62],
      ],
      bass: [38, 34, 31, 33],
      melody: [69, null, 72, null, 74, null, 69, 67, 65, null, 69, null, 64, null, 62, null],
      kickSteps: [0, 6, 10],
      hatSteps: [2, 4, 8, 12, 14],
      padCutoff: 1180,
      pluckWave: 'triangle',
    },
    lyrics: [
      { timestampMs: 4200, endMs: 8800, text: 'Static clears along the glass before the room wakes up' },
      { timestampMs: 9200, endMs: 14100, text: 'No banners on the skyline, no noise between the beats' },
      { timestampMs: 14600, endMs: 19400, text: 'Every wire carries weight when nothing fights for air' },
      { timestampMs: 20000, endMs: 24800, text: 'Leave the chrome outside the door and let the signal breathe' },
      { timestampMs: 29400, endMs: 34400, text: 'Low light on the table, thirty megabytes of calm' },
      { timestampMs: 34900, endMs: 39800, text: 'Ten bands drawn in silver across an empty floor' },
      { timestampMs: 40300, endMs: 45200, text: 'Hold the tempo steady while the midnight city slows' },
      { timestampMs: 45800, endMs: 50600, text: 'Every note arrives on time without a second thought' },
      { timestampMs: 55200, endMs: 60400, text: 'Nothing left to sell here, nothing left to hide' },
      { timestampMs: 61000, endMs: 67600, text: 'Just the tape, the open air, and quiet in between' },
    ],
  },
  {
    id: 'glass-corridor',
    title: 'Glass Corridor',
    artist: 'Nora Lindqvist',
    album: 'Meridian Tape',
    durationSec: 76,
    source: 'ytm',
    sourceLabel: 'YouTube Music',
    formatTag: 'Opus · 256 kbps',
    lyricsSource: 'Musixmatch · Word Sync',
    coverVariant: 'corridor',
    backdropTone: '#1c2936',
    synth: {
      bpm: 106,
      // Am9 -> Fmaj7 -> Dm9 -> Em7
      chords: [
        [45, 52, 55, 59],
        [41, 48, 52, 57],
        [50, 57, 60, 64],
        [40, 47, 50, 55],
      ],
      bass: [33, 29, 38, 28],
      melody: [72, null, 71, 69, null, 64, null, 67, 69, null, 72, null, 76, null, 71, null],
      kickSteps: [0, 4, 8, 12],
      hatSteps: [2, 6, 10, 14, 15],
      padCutoff: 1450,
      pluckWave: 'sine',
    },
    lyrics: [
      { timestampMs: 3800, endMs: 8500, text: 'Footsteps in the corridor, a quiet metric pulse' },
      { timestampMs: 9000, endMs: 13800, text: 'Rain writes narrow lines along the concrete window frame' },
      { timestampMs: 14400, endMs: 19200, text: 'Every room stays synchronized across a thousand miles' },
      { timestampMs: 19800, endMs: 24600, text: 'Same chord landing softly on two desks in different zones' },
      { timestampMs: 29600, endMs: 34800, text: 'Watch the waveform settle down to zero when we pause' },
      { timestampMs: 35400, endMs: 40600, text: 'No spinning fans, no hungry tabs competing for the night' },
      { timestampMs: 41200, endMs: 46500, text: 'Keep the edges clean and sharp so only sound remains' },
      { timestampMs: 47200, endMs: 52400, text: 'Step from dusk to morning through the open stereo field' },
      { timestampMs: 57200, endMs: 63000, text: 'Clear the queue, dim the glass, and let the final bar fade out' },
      { timestampMs: 63800, endMs: 71000, text: 'Stillness holds the rhythm long after the needle lifts' },
    ],
  },
  {
    id: 'after-midnight-rail',
    title: 'After Midnight Rail',
    artist: 'Soren Halvorsen',
    album: 'Northbound',
    durationSec: 68,
    source: 'soundcloud',
    sourceLabel: 'SoundCloud',
    formatTag: 'Stream · 48 kHz',
    lyricsSource: 'LRCLIB · Line Sync',
    coverVariant: 'rail',
    backdropTone: '#1b2b24',
    synth: {
      bpm: 84,
      // Fmaj9 -> Cmaj7 -> Dm9 -> Am7
      chords: [
        [41, 48, 52, 55],
        [48, 52, 55, 59],
        [50, 53, 57, 60],
        [45, 52, 55, 60],
      ],
      bass: [29, 36, 38, 33],
      melody: [69, null, null, 67, 64, null, 60, null, 62, null, 64, null, 67, null, null, 64],
      kickSteps: [0, 7, 10],
      hatSteps: [4, 12],
      padCutoff: 960,
      pluckWave: 'triangle',
    },
    lyrics: [
      { timestampMs: 4400, endMs: 9600, text: 'Sodium lamps go sliding past the dark commuter glass' },
      { timestampMs: 10200, endMs: 15600, text: 'Headphones tuned a decibel below the winter wind' },
      { timestampMs: 16200, endMs: 21800, text: 'Tracks from every archive sitting neatly side by side' },
      { timestampMs: 22400, endMs: 27800, text: 'No algorithm telling us which melody comes next' },
      { timestampMs: 33200, endMs: 38600, text: 'Warmth inside the low end, graphite on the screen' },
      { timestampMs: 39200, endMs: 44800, text: 'Miles of steel and silence running straight into the dawn' },
      { timestampMs: 45400, endMs: 51200, text: 'Tap a line to rewind back to where the chorus broke' },
      { timestampMs: 52000, endMs: 58600, text: 'Carry all the records home inside a single frame' },
      { timestampMs: 59400, endMs: 65000, text: 'Northbound through the quiet with nothing in the way' },
    ],
  },
  {
    id: 'zero-floor',
    title: 'Zero Floor',
    artist: 'Maren Volkov',
    album: 'Cold Silicon',
    durationSec: 64,
    source: 'local',
    sourceLabel: 'Local Opus',
    formatTag: 'Opus · Lossless DSP',
    lyricsSource: 'Musixmatch · Word Sync',
    coverVariant: 'silicon',
    backdropTone: '#292930',
    synth: {
      bpm: 116,
      // Cm9 -> Abmaj7 -> Fm9 -> G7sus4
      chords: [
        [48, 55, 58, 62],
        [44, 51, 55, 60],
        [41, 48, 51, 55],
        [43, 50, 53, 60],
      ],
      bass: [36, 32, 29, 31],
      melody: [72, 70, null, 67, null, 72, 74, null, 75, null, 72, 70, null, 67, 65, null],
      kickSteps: [0, 3, 8, 10, 14],
      hatSteps: [2, 4, 6, 10, 12, 14, 15],
      padCutoff: 1720,
      pluckWave: 'sine',
    },
    lyrics: [
      { timestampMs: 3600, endMs: 8000, text: 'Sixty-one milliseconds from cold metal to first frame' },
      { timestampMs: 8500, endMs: 13000, text: 'Lock-free buffers turning smoothly underneath the hood' },
      { timestampMs: 13500, endMs: 18000, text: 'Drag a node across the curve and hear the low end bloom' },
      { timestampMs: 18600, endMs: 23200, text: 'Spectrum bars stay honest to the voltage in the mix' },
      { timestampMs: 27800, endMs: 32500, text: 'Zero idle cycles when the transport comes to rest' },
      { timestampMs: 33000, endMs: 37600, text: 'Native code in obsidian, built to outlast trends' },
      { timestampMs: 38200, endMs: 43000, text: 'Open source and local-first, no account to pay' },
      { timestampMs: 43600, endMs: 48600, text: 'Just music on the desktop, nothing else to load' },
      { timestampMs: 53000, endMs: 59800, text: 'Zero floor, pure signal, written for the ear' },
    ],
  },
];

export function formatTime(seconds: number): string {
  const safe = Math.max(0, Math.floor(seconds));
  const mins = Math.floor(safe / 60);
  const secs = safe % 60;
  return `${mins}:${String(secs).padStart(2, '0')}`;
}

export function logFreqPosition(freqHz: number): number {
  const minLog = Math.log2(EQ_FREQUENCIES[0]);
  const maxLog = Math.log2(EQ_FREQUENCIES[EQ_FREQUENCIES.length - 1]);
  const clamped = Math.min(
    EQ_FREQUENCIES[EQ_FREQUENCIES.length - 1],
    Math.max(EQ_FREQUENCIES[0], freqHz),
  );
  return Math.max(0, Math.min(1, (Math.log2(clamped) - minLog) / (maxLog - minLog)));
}
