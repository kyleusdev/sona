import React, { createContext, useCallback, useContext, useEffect, useRef, useState } from 'react';
import { AudioTelemetry, DemoAudioEngine } from '../audio/demoAudioEngine';
import {
  DEMO_TRACKS,
  DemoTrack,
  EQ_PRESETS,
  EqPresetId,
  PLAYBACK_SPEEDS,
} from '../data/demoTracks';

export type RepeatMode = 'off' | 'all' | 'one';
export type VisualizerMode = 'spectrum' | 'waveform' | 'off';
export type ConnectDevice = 'windows' | 'android';

interface PlayerContextValue {
  tracks: DemoTrack[];
  queueIds: string[];
  currentTrack: DemoTrack;
  isPlaying: boolean;
  activeDevice: ConnectDevice;
  currentTimeSec: number;
  durationSec: number;
  volume: number;
  muted: boolean;
  shuffle: boolean;
  repeat: RepeatMode;
  speed: number;
  likedIds: Set<string>;
  eqEnabled: boolean;
  eqPreset: EqPresetId;
  eqBands: number[];
  preampDb: number;
  visualizerMode: VisualizerMode;
  lyricsOffsetMs: number;
  wordHighlightEnabled: boolean;
  /** High-frequency real FFT telemetry ref read directly by canvases at 60fps */
  telemetryRef: React.MutableRefObject<AudioTelemetry>;
  miniBars: [number, number, number, number];

  togglePlayPause: () => void;
  selectTrack: (trackId: string, autoPlay?: boolean) => void;
  nextTrack: () => void;
  previousTrack: () => void;
  seekTo: (seconds: number) => void;
  setVolume: (vol: number) => void;
  toggleMute: () => void;
  toggleShuffle: () => void;
  cycleRepeat: () => void;
  cycleSpeed: () => void;
  toggleLike: (trackId: string) => void;
  moveQueueItem: (fromIdx: number, toIdx: number) => void;
  setEqEnabled: (enabled: boolean) => void;
  selectEqPreset: (preset: Exclude<EqPresetId, 'Custom'>) => void;
  setEqBand: (index: number, db: number) => void;
  setPreampDb: (db: number) => void;
  resetEq: () => void;
  setVisualizerMode: (mode: VisualizerMode) => void;
  adjustLyricsOffset: (deltaMs: number) => void;
  resetLyricsOffset: () => void;
  toggleWordHighlight: () => void;
  handoffTo: (device: ConnectDevice) => void;
}

const EMPTY_TELEMETRY: AudioTelemetry = {
  spectrum: new Array<number>(32).fill(0),
  peaks: new Array<number>(32).fill(0),
  waveform: new Array<number>(64).fill(0),
  miniBars: [0, 0, 0, 0],
  rmsEnergy: 0,
};

const PlayerContext = createContext<PlayerContextValue | null>(null);

export function PlayerProvider({ children }: { children: React.ReactNode }) {
  const engineRef = useRef<DemoAudioEngine | null>(null);
  if (!engineRef.current) {
    engineRef.current = new DemoAudioEngine();
  }

  const telemetryRef = useRef<AudioTelemetry>(EMPTY_TELEMETRY);

  const [queueIds, setQueueIds] = useState<string[]>(() => DEMO_TRACKS.map((t) => t.id));
  const [currentTrackId, setCurrentTrackId] = useState<string>(DEMO_TRACKS[0].id);
  const [isPlaying, setIsPlaying] = useState(false);
  const [activeDevice, setActiveDevice] = useState<ConnectDevice>('windows');
  const [currentTimeSec, setCurrentTimeSec] = useState(14.8);
  const [volume, setVolumeState] = useState(0.72);
  const [muted, setMutedState] = useState(false);
  const [shuffle, setShuffle] = useState(false);
  const [repeat, setRepeat] = useState<RepeatMode>('all');
  const [speedIdx, setSpeedIdx] = useState(1); // 1x
  const [likedIds, setLikedIds] = useState<Set<string>>(() => new Set(['still-signal', 'zero-floor']));

  const [eqEnabled, setEqEnabledState] = useState(true);
  const [eqPreset, setEqPreset] = useState<EqPresetId>('Flat');
  const [eqBands, setEqBandsState] = useState<number[]>(() => [...EQ_PRESETS.Flat.bands]);
  const [preampDb, setPreampDbState] = useState<number>(0);
  const [visualizerMode, setVisualizerMode] = useState<VisualizerMode>('spectrum');

  const [lyricsOffsetMs, setLyricsOffsetMs] = useState(0);
  const [wordHighlightEnabled, setWordHighlightEnabled] = useState(true);
  const [miniBars, setMiniBars] = useState<[number, number, number, number]>([0, 0, 0, 0]);

  const currentTrack =
    DEMO_TRACKS.find((t) => t.id === currentTrackId) ?? DEMO_TRACKS[0];
  const speed = PLAYBACK_SPEEDS[speedIdx];

  // Keep refs for rAF end-of-track transitions without re-binding loop
  const stateRef = useRef({
    currentTrack,
    queueIds,
    shuffle,
    repeat,
    isPlaying,
  });
  stateRef.current = { currentTrack, queueIds, shuffle, repeat, isPlaying };

  // Initialize engine with track 0 positioned at a lyrical preview moment (14.8s)
  useEffect(() => {
    const engine = engineRef.current!;
    engine.loadTrack(DEMO_TRACKS[0], false);
    engine.seek(14.8);
    return () => {
      engine.destroy();
    };
  }, []);

  const loadAndMaybePlay = useCallback((track: DemoTrack, shouldPlay: boolean) => {
    const engine = engineRef.current!;
    setCurrentTrackId(track.id);
    setCurrentTimeSec(0);
    engine.loadTrack(track, shouldPlay);
    setIsPlaying(shouldPlay);
  }, []);

  const nextTrack = useCallback(() => {
    const { queueIds: q, currentTrack: curr, shuffle: shuf, repeat: rep, isPlaying: playing } =
      stateRef.current;
    if (q.length === 0) return;

    if (shuf && q.length > 1) {
      const others = q.filter((id) => id !== curr.id);
      const nextId = others[Math.floor(Math.random() * others.length)];
      const next = DEMO_TRACKS.find((t) => t.id === nextId) ?? DEMO_TRACKS[0];
      loadAndMaybePlay(next, playing);
      return;
    }

    const idx = q.indexOf(curr.id);
    const isLast = idx === q.length - 1;
    if (isLast && rep === 'off') {
      engineRef.current!.pause();
      engineRef.current!.seek(0);
      setIsPlaying(false);
      setCurrentTimeSec(0);
      return;
    }
    const nextIdx = (idx + 1) % q.length;
    const next = DEMO_TRACKS.find((t) => t.id === q[nextIdx]) ?? DEMO_TRACKS[0];
    loadAndMaybePlay(next, playing);
  }, [loadAndMaybePlay]);

  const previousTrack = useCallback(() => {
    const engine = engineRef.current!;
    if (engine.getPosition() > 3.2) {
      engine.seek(0);
      setCurrentTimeSec(0);
      return;
    }
    const { queueIds: q, currentTrack: curr, isPlaying: playing } = stateRef.current;
    const idx = q.indexOf(curr.id);
    const prevIdx = (idx - 1 + q.length) % q.length;
    const prev = DEMO_TRACKS.find((t) => t.id === q[prevIdx]) ?? DEMO_TRACKS[0];
    loadAndMaybePlay(prev, playing);
  }, [loadAndMaybePlay]);

  // 60fps telemetry & playback clock loop
  useEffect(() => {
    let rafId = 0;
    let lastUiCommit = 0;

    const tick = (nowMs: number) => {
      const engine = engineRef.current!;
      const sample = engine.sampleTelemetry();
      telemetryRef.current = sample;

      if (engine.getIsPlaying()) {
        const pos = engine.getPosition();
        const { currentTrack: curr, repeat: rep } = stateRef.current;
        if (pos >= curr.durationSec) {
          if (rep === 'one') {
            engine.seek(0);
            setCurrentTimeSec(0);
          } else {
            nextTrack();
          }
        } else if (nowMs - lastUiCommit >= 33) {
          lastUiCommit = nowMs;
          setCurrentTimeSec(pos);
          setMiniBars(sample.miniBars);
        }
      } else if (nowMs - lastUiCommit >= 120) {
        lastUiCommit = nowMs;
        if (
          sample.miniBars[0] > 0.005 ||
          sample.miniBars[1] > 0.005 ||
          sample.miniBars[2] > 0.005 ||
          sample.miniBars[3] > 0.005
        ) {
          setMiniBars(sample.miniBars);
        }
      }

      rafId = window.requestAnimationFrame(tick);
    };

    rafId = window.requestAnimationFrame(tick);
    return () => window.cancelAnimationFrame(rafId);
  }, [nextTrack]);

  const togglePlayPause = useCallback(() => {
    const engine = engineRef.current!;
    if (engine.getIsPlaying()) {
      engine.pause();
      setIsPlaying(false);
    } else {
      void engine.play();
      setIsPlaying(true);
    }
  }, []);

  const selectTrack = useCallback(
    (trackId: string, autoPlay = true) => {
      const target = DEMO_TRACKS.find((t) => t.id === trackId);
      if (!target) return;
      if (target.id === stateRef.current.currentTrack.id) {
        if (autoPlay && !engineRef.current!.getIsPlaying()) {
          void engineRef.current!.play();
          setIsPlaying(true);
        }
        return;
      }
      loadAndMaybePlay(target, autoPlay);
    },
    [loadAndMaybePlay],
  );

  const seekTo = useCallback((seconds: number) => {
    const clamped = Math.max(0, Math.min(stateRef.current.currentTrack.durationSec, seconds));
    engineRef.current!.seek(clamped);
    setCurrentTimeSec(clamped);
  }, []);

  const setVolume = useCallback((vol: number) => {
    const clamped = Math.max(0, Math.min(1, vol));
    setVolumeState(clamped);
    if (clamped > 0 && muted) {
      setMutedState(false);
      engineRef.current!.setMuted(false);
    }
    engineRef.current!.setVolume(clamped);
  }, [muted]);

  const toggleMute = useCallback(() => {
    setMutedState((prev) => {
      const next = !prev;
      engineRef.current!.setMuted(next);
      return next;
    });
  }, []);

  const toggleShuffle = useCallback(() => {
    setShuffle((prev) => !prev);
  }, []);

  const cycleRepeat = useCallback(() => {
    setRepeat((prev) => (prev === 'off' ? 'all' : prev === 'all' ? 'one' : 'off'));
  }, []);

  const cycleSpeed = useCallback(() => {
    setSpeedIdx((prev) => {
      const next = (prev + 1) % PLAYBACK_SPEEDS.length;
      engineRef.current!.setSpeed(PLAYBACK_SPEEDS[next]);
      return next;
    });
  }, []);

  const toggleLike = useCallback((trackId: string) => {
    setLikedIds((prev) => {
      const next = new Set(prev);
      if (next.has(trackId)) next.delete(trackId);
      else next.add(trackId);
      return next;
    });
  }, []);

  const moveQueueItem = useCallback((fromIdx: number, toIdx: number) => {
    setQueueIds((prev) => {
      if (fromIdx < 0 || toIdx < 0 || fromIdx >= prev.length || toIdx >= prev.length) {
        return prev;
      }
      const next = [...prev];
      const [moved] = next.splice(fromIdx, 1);
      next.splice(toIdx, 0, moved);
      return next;
    });
  }, []);

  const setEqEnabled = useCallback((enabled: boolean) => {
    setEqEnabledState(enabled);
    engineRef.current!.setEqEnabled(enabled);
  }, []);

  const selectEqPreset = useCallback((preset: Exclude<EqPresetId, 'Custom'>) => {
    const config = EQ_PRESETS[preset];
    setEqPreset(preset);
    setEqBandsState([...config.bands]);
    setPreampDbState(config.preampDb);
    engineRef.current!.setEqBands(config.bands);
    engineRef.current!.setPreampDb(config.preampDb);
    if (!eqEnabled) {
      setEqEnabledState(true);
      engineRef.current!.setEqEnabled(true);
    }
  }, [eqEnabled]);

  const setEqBand = useCallback((index: number, db: number) => {
    const snapped = Math.round(Math.max(-12, Math.min(12, db)) * 2) / 2;
    setEqPreset('Custom');
    setEqBandsState((prev) => {
      const next = [...prev];
      next[index] = snapped;
      engineRef.current!.setEqBands(next);
      return next;
    });
    if (!eqEnabled) {
      setEqEnabledState(true);
      engineRef.current!.setEqEnabled(true);
    }
  }, [eqEnabled]);

  const setPreampDb = useCallback((db: number) => {
    const snapped = Math.round(Math.max(-12, Math.min(12, db)) * 2) / 2;
    setPreampDbState(snapped);
    engineRef.current!.setPreampDb(snapped);
  }, []);

  const resetEq = useCallback(() => {
    setEqPreset('Flat');
    const flat = [...EQ_PRESETS.Flat.bands];
    setEqBandsState(flat);
    setPreampDbState(0);
    engineRef.current!.setEqBands(flat);
    engineRef.current!.setPreampDb(0);
  }, []);

  const adjustLyricsOffset = useCallback((deltaMs: number) => {
    setLyricsOffsetMs((prev) => Math.max(-2000, Math.min(2000, prev + deltaMs)));
  }, []);

  const resetLyricsOffset = useCallback(() => {
    setLyricsOffsetMs(0);
  }, []);

  const toggleWordHighlight = useCallback(() => {
    setWordHighlightEnabled((prev) => !prev);
  }, []);

  const handoffTo = useCallback((device: ConnectDevice) => {
    setActiveDevice(device);
  }, []);

  return (
    <PlayerContext.Provider
      value={{
        tracks: DEMO_TRACKS,
        queueIds,
        currentTrack,
        isPlaying,
        activeDevice,
        currentTimeSec,
        durationSec: currentTrack.durationSec,
        volume,
        muted,
        shuffle,
        repeat,
        speed,
        likedIds,
        eqEnabled,
        eqPreset,
        eqBands,
        preampDb,
        visualizerMode,
        lyricsOffsetMs,
        wordHighlightEnabled,
        telemetryRef,
        miniBars,
        togglePlayPause,
        selectTrack,
        nextTrack,
        previousTrack,
        seekTo,
        setVolume,
        toggleMute,
        toggleShuffle,
        cycleRepeat,
        cycleSpeed,
        toggleLike,
        moveQueueItem,
        setEqEnabled,
        selectEqPreset,
        setEqBand,
        setPreampDb,
        resetEq,
        setVisualizerMode,
        adjustLyricsOffset,
        resetLyricsOffset,
        toggleWordHighlight,
        handoffTo,
      }}
    >
      {children}
    </PlayerContext.Provider>
  );
}

export function usePlayer(): PlayerContextValue {
  const ctx = useContext(PlayerContext);
  if (!ctx) throw new Error('usePlayer must be used inside PlayerProvider');
  return ctx;
}
