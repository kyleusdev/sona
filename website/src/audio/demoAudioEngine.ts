import { DemoTrack, EQ_FREQUENCIES } from '../data/demoTracks';

export interface AudioTelemetry {
  spectrum: number[];
  peaks: number[];
  waveform: number[];
  miniBars: [number, number, number, number];
  rmsEnergy: number;
}

const SPECTRUM_BARS = 32;
const WAVEFORM_POINTS = 64;

function midiToHz(midi: number): number {
  return 440 * Math.pow(2, (midi - 69) / 12);
}

function dbToGain(db: number): number {
  return Math.pow(10, db / 20);
}

/**
 * Pure Web Audio API real-time synthesizer + 10-band peaking biquad EQ + FFT analyser.
 * Powers the interactive Sona demo with real playable audio, click-free parameter smoothing,
 * real EQ sculpting (32 Hz – 16 kHz), logarithmic volume scaling, and honest AnalyserNode FFT output.
 */
export class DemoAudioEngine {
  private ctx: AudioContext | null = null;
  private synthBus: GainNode | null = null;
  private delayNode: DelayNode | null = null;
  private delayFeedback: GainNode | null = null;
  private delayWet: GainNode | null = null;
  private preampNode: GainNode | null = null;
  private eqNodes: BiquadFilterNode[] = [];
  private volumeNode: GainNode | null = null;
  private playGateNode: GainNode | null = null;
  private analyser: AnalyserNode | null = null;
  private noiseBuffer: AudioBuffer | null = null;

  private freqData: Uint8Array<ArrayBuffer> = new Uint8Array(new ArrayBuffer(512));
  private timeData: Uint8Array<ArrayBuffer> = new Uint8Array(new ArrayBuffer(1024));

  private currentTrack: DemoTrack | null = null;
  private isPlaying = false;
  private volume = 0.72;
  private muted = false;
  private speed = 1.0;
  private eqEnabled = true;
  private eqBands: number[] = [0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
  private preampDb = 0;

  // Timeline clock (supports seeking, speed changes, and exact lyric synchronization)
  private trackPosSec = 0;
  private lastClockPerfMs = 0;
  private schedulerTimer: number | null = null;
  private nextStepTime = 0;
  private stepCounter = 0;

  // Smoothed visualizer state (matching Sona's src/audio/visualizer.rs attack/decay feel)
  private smoothedSpectrum = new Array<number>(SPECTRUM_BARS).fill(0);
  private peakHold = new Array<number>(SPECTRUM_BARS).fill(0);
  private smoothedMini: [number, number, number, number] = [0, 0, 0, 0];
  private smoothedRms = 0;

  private ensureContext(): AudioContext | null {
    if (typeof window === 'undefined') return null;
    if (this.ctx) return this.ctx;

    const AudioCtx =
      window.AudioContext ||
      (window as unknown as { webkitAudioContext: typeof AudioContext }).webkitAudioContext;
    if (!AudioCtx) return null;

    const ctx = new AudioCtx();
    this.ctx = ctx;

    this.synthBus = ctx.createGain();
    this.synthBus.gain.value = 0.72;

    // Subtle stereo-like feedback echo for warm ambient depth
    this.delayNode = ctx.createDelay(1.0);
    this.delayNode.delayTime.value = 0.34;
    this.delayFeedback = ctx.createGain();
    this.delayFeedback.gain.value = 0.28;
    const delayFilter = ctx.createBiquadFilter();
    delayFilter.type = 'lowpass';
    delayFilter.frequency.value = 2100;
    this.delayWet = ctx.createGain();
    this.delayWet.gain.value = 0.24;

    this.synthBus.connect(this.delayNode);
    this.delayNode.connect(delayFilter);
    delayFilter.connect(this.delayFeedback);
    this.delayFeedback.connect(this.delayNode);
    delayFilter.connect(this.delayWet);

    // Preamp -> 10-band Peaking Biquad EQ (exact ISO frequencies from src/audio/eq.rs)
    this.preampNode = ctx.createGain();
    this.synthBus.connect(this.preampNode);
    this.delayWet.connect(this.preampNode);

    let chainHead: AudioNode = this.preampNode;
    this.eqNodes = EQ_FREQUENCIES.map((freq) => {
      const filter = ctx.createBiquadFilter();
      filter.type = 'peaking';
      filter.frequency.value = freq;
      filter.Q.value = 1.41;
      filter.gain.value = 0;
      chainHead.connect(filter);
      chainHead = filter;
      return filter;
    });

    // Soft limiter / compressor so heavy +12 dB EQ boosts stay clean and never clip harshly
    const comp = ctx.createDynamicsCompressor();
    comp.threshold.value = -8;
    comp.knee.value = 14;
    comp.ratio.value = 4;
    comp.attack.value = 0.005;
    comp.release.value = 0.14;
    chainHead.connect(comp);

    // Volume (perceptual logarithmic curve) -> Play gate -> Analyser -> Destination
    this.volumeNode = ctx.createGain();
    this.playGateNode = ctx.createGain();
    this.playGateNode.gain.value = 0;

    this.analyser = ctx.createAnalyser();
    this.analyser.fftSize = 1024;
    this.analyser.smoothingTimeConstant = 0.72;
    this.freqData = new Uint8Array(new ArrayBuffer(this.analyser.frequencyBinCount));
    this.timeData = new Uint8Array(new ArrayBuffer(this.analyser.fftSize));

    comp.connect(this.volumeNode);
    this.volumeNode.connect(this.playGateNode);
    this.playGateNode.connect(this.analyser);
    this.analyser.connect(ctx.destination);

    // Pre-generate short white-noise buffer for soft brushed hi-hats
    const len = Math.floor(ctx.sampleRate * 0.08);
    const buf = ctx.createBuffer(1, len, ctx.sampleRate);
    const ch = buf.getChannelData(0);
    for (let i = 0; i < len; i++) {
      ch[i] = (Math.random() * 2 - 1) * Math.exp(-i / (len * 0.25));
    }
    this.noiseBuffer = buf;

    this.applyVolumeImmediate();
    this.applyEqParameters();
    return ctx;
  }

  public loadTrack(track: DemoTrack, autoPlay: boolean): void {
    this.currentTrack = track;
    this.trackPosSec = 0;
    this.stepCounter = 0;
    this.lastClockPerfMs = performance.now();
    if (this.delayNode && this.ctx) {
      const beatSec = 60 / track.synth.bpm;
      this.delayNode.delayTime.setTargetAtTime(beatSec * 0.75, this.ctx.currentTime, 0.05);
    }
    if (autoPlay) {
      void this.play();
    } else if (this.isPlaying) {
      this.pause();
    }
  }

  public async play(): Promise<void> {
    if (!this.currentTrack) return;
    const ctx = this.ensureContext();
    if (!ctx) return;

    if (ctx.state === 'suspended') {
      try {
        await ctx.resume();
      } catch {
        // Ignore if browser blocked autoplay before user gesture
      }
    }

    this.isPlaying = true;
    this.lastClockPerfMs = performance.now();
    this.syncStepCounterFromPos();
    this.nextStepTime = ctx.currentTime + 0.03;

    if (this.playGateNode) {
      const now = ctx.currentTime;
      this.playGateNode.gain.cancelScheduledValues(now);
      this.playGateNode.gain.setTargetAtTime(1.0, now, 0.025);
    }

    this.startScheduler();
  }

  public pause(): void {
    if (!this.isPlaying) return;
    this.advanceClock();
    this.isPlaying = false;
    this.stopScheduler();

    if (this.ctx && this.playGateNode) {
      const now = this.ctx.currentTime;
      this.playGateNode.gain.cancelScheduledValues(now);
      this.playGateNode.gain.setTargetAtTime(0.0, now, 0.02);
    }
  }

  public seek(seconds: number): void {
    if (!this.currentTrack) return;
    this.trackPosSec = Math.max(0, Math.min(this.currentTrack.durationSec, seconds));
    this.lastClockPerfMs = performance.now();
    this.syncStepCounterFromPos();
    if (this.ctx && this.isPlaying) {
      this.nextStepTime = this.ctx.currentTime + 0.02;
    }
  }

  public getPosition(): number {
    if (this.isPlaying) {
      this.advanceClock();
    }
    return this.trackPosSec;
  }

  public getIsPlaying(): boolean {
    return this.isPlaying;
  }

  public setVolume(vol: number): void {
    this.volume = Math.max(0, Math.min(1, vol));
    this.applyVolumeImmediate();
  }

  public setMuted(muted: boolean): void {
    this.muted = muted;
    this.applyVolumeImmediate();
  }

  public setSpeed(speed: number): void {
    if (this.isPlaying) {
      this.advanceClock();
    }
    this.speed = Math.max(0.5, Math.min(2.0, speed));
    this.lastClockPerfMs = performance.now();
  }

  public setEqEnabled(enabled: boolean): void {
    this.eqEnabled = enabled;
    this.applyEqParameters();
  }

  public setEqBands(bands: number[]): void {
    this.eqBands = bands.slice(0, EQ_FREQUENCIES.length);
    this.applyEqParameters();
  }

  public setPreampDb(db: number): void {
    this.preampDb = Math.max(-12, Math.min(12, db));
    this.applyEqParameters();
  }

  public destroy(): void {
    this.stopScheduler();
    if (this.ctx) {
      void this.ctx.close();
      this.ctx = null;
    }
  }

  private applyVolumeImmediate(): void {
    if (!this.ctx || !this.volumeNode) return;
    // Perceptual logarithmic gain curve matching Sona's Rust AudioEngine
    const effective = this.muted ? 0 : Math.pow(this.volume, 2.15);
    this.volumeNode.gain.setTargetAtTime(effective, this.ctx.currentTime, 0.018);
  }

  private applyEqParameters(): void {
    if (!this.ctx || !this.preampNode) return;
    const now = this.ctx.currentTime;
    const preampGain = this.eqEnabled ? dbToGain(this.preampDb) : 1.0;
    this.preampNode.gain.setTargetAtTime(preampGain, now, 0.02);

    this.eqNodes.forEach((node, idx) => {
      const db = this.eqEnabled ? (this.eqBands[idx] ?? 0) : 0;
      node.gain.setTargetAtTime(db, now, 0.02);
    });
  }

  private advanceClock(): void {
    const now = performance.now();
    const dtSec = Math.max(0, (now - this.lastClockPerfMs) / 1000);
    this.lastClockPerfMs = now;
    this.trackPosSec += dtSec * this.speed;
  }

  private syncStepCounterFromPos(): void {
    if (!this.currentTrack) return;
    const sixteenthSec = 60 / this.currentTrack.synth.bpm / 4;
    this.stepCounter = Math.floor(this.trackPosSec / sixteenthSec);
  }

  private startScheduler(): void {
    this.stopScheduler();
    this.schedulerTimer = window.setInterval(() => this.schedulerTick(), 28);
  }

  private stopScheduler(): void {
    if (this.schedulerTimer !== null) {
      window.clearInterval(this.schedulerTimer);
      this.schedulerTimer = null;
    }
  }

  private schedulerTick(): void {
    if (!this.isPlaying || !this.ctx || !this.currentTrack) return;
    const lookaheadSec = 0.14;
    const effectiveBpm = this.currentTrack.synth.bpm * this.speed;
    const stepDur = 60 / effectiveBpm / 4; // 16th note

    while (this.nextStepTime < this.ctx.currentTime + lookaheadSec) {
      this.scheduleStep(this.stepCounter, this.nextStepTime, stepDur, this.currentTrack);
      this.nextStepTime += stepDur;
      this.stepCounter += 1;
    }
  }

  private scheduleStep(step: number, time: number, stepDur: number, track: DemoTrack): void {
    if (!this.ctx || !this.synthBus) return;
    const { synth } = track;
    const stepInBar = step % 16;
    const barIndex = Math.floor(step / 16);
    const chordIdx = Math.floor(barIndex / 2) % synth.chords.length;
    const phraseBar = barIndex % 8;

    // 1. Warm Rhodes/pad chord on the downbeat of every 2-bar chord change
    if (step % 32 === 0) {
      const chord = synth.chords[chordIdx];
      const chordDur = stepDur * 31;
      this.triggerPadChord(chord, time, chordDur, synth.padCutoff);
    }

    // 2. Deep warm sub-bass on beat 1 and gentle syncopated push on step 10
    if (stepInBar === 0 || stepInBar === 10) {
      const bassMidi = synth.bass[chordIdx];
      const dur = stepInBar === 0 ? stepDur * 9.5 : stepDur * 5.2;
      const gain = stepInBar === 0 ? 0.24 : 0.16;
      this.triggerBass(midiToHz(bassMidi), time, dur, gain);
    }

    // 3. Soft warm kick
    if (synth.kickSteps.includes(stepInBar)) {
      this.triggerKick(time, stepInBar === 0 ? 0.34 : 0.22);
    }

    // 4. Brushed lo-fi hi-hat
    if (synth.hatSteps.includes(stepInBar)) {
      this.triggerHat(time, stepInBar % 4 === 2 ? 0.065 : 0.038);
    }

    // 5. Delicate melodic pluck (slightly sparser on phrase bar 3 & 7 for musical breathing)
    const melodyNote = synth.melody[stepInBar];
    if (melodyNote !== null && (phraseBar !== 7 || stepInBar < 8)) {
      const transpose = chordIdx === 1 ? -2 : chordIdx === 2 ? -5 : 0;
      const freq = midiToHz(melodyNote + transpose);
      this.triggerPluck(freq, time, stepDur * 4.5, synth.pluckWave);
    }
  }

  private triggerPadChord(notes: number[], time: number, dur: number, cutoff: number): void {
    if (!this.ctx || !this.synthBus) return;
    const ctx = this.ctx;
    const filter = ctx.createBiquadFilter();
    filter.type = 'lowpass';
    filter.frequency.setValueAtTime(cutoff * 0.65, time);
    filter.frequency.exponentialRampToValueAtTime(cutoff * 1.15, time + dur * 0.35);
    filter.frequency.exponentialRampToValueAtTime(cutoff * 0.58, time + dur);
    filter.Q.value = 0.8;

    const env = ctx.createGain();
    env.gain.setValueAtTime(0.0001, time);
    env.gain.linearRampToValueAtTime(0.075, time + Math.min(0.45, dur * 0.2));
    env.gain.setValueAtTime(0.065, time + dur * 0.72);
    env.gain.exponentialRampToValueAtTime(0.0001, time + dur + 0.12);

    filter.connect(env);
    env.connect(this.synthBus);

    notes.forEach((midi, i) => {
      const osc = ctx.createOscillator();
      osc.type = i % 2 === 0 ? 'triangle' : 'sawtooth';
      osc.frequency.setValueAtTime(midiToHz(midi), time);
      osc.detune.setValueAtTime(i % 2 === 0 ? -4 : 5, time);

      const voiceGain = ctx.createGain();
      voiceGain.gain.value = osc.type === 'sawtooth' ? 0.32 : 0.78;
      osc.connect(voiceGain);
      voiceGain.connect(filter);

      osc.start(time);
      osc.stop(time + dur + 0.15);
    });
  }

  private triggerBass(freq: number, time: number, dur: number, level: number): void {
    if (!this.ctx || !this.synthBus) return;
    const ctx = this.ctx;
    const osc = ctx.createOscillator();
    osc.type = 'triangle';
    osc.frequency.setValueAtTime(freq, time);

    const sub = ctx.createOscillator();
    sub.type = 'sine';
    sub.frequency.setValueAtTime(freq, time);

    const filter = ctx.createBiquadFilter();
    filter.type = 'lowpass';
    filter.frequency.setValueAtTime(280, time);
    filter.frequency.exponentialRampToValueAtTime(140, time + dur);

    const env = ctx.createGain();
    env.gain.setValueAtTime(0.0001, time);
    env.gain.linearRampToValueAtTime(level, time + 0.025);
    env.gain.exponentialRampToValueAtTime(0.0001, time + dur);

    osc.connect(filter);
    sub.connect(filter);
    filter.connect(env);
    env.connect(this.synthBus);

    osc.start(time);
    sub.start(time);
    osc.stop(time + dur + 0.04);
    sub.stop(time + dur + 0.04);
  }

  private triggerKick(time: number, level: number): void {
    if (!this.ctx || !this.synthBus) return;
    const ctx = this.ctx;
    const osc = ctx.createOscillator();
    osc.type = 'sine';
    osc.frequency.setValueAtTime(108, time);
    osc.frequency.exponentialRampToValueAtTime(42, time + 0.085);

    const env = ctx.createGain();
    env.gain.setValueAtTime(0.0001, time);
    env.gain.linearRampToValueAtTime(level, time + 0.006);
    env.gain.exponentialRampToValueAtTime(0.0001, time + 0.24);

    osc.connect(env);
    env.connect(this.synthBus);

    osc.start(time);
    osc.stop(time + 0.26);
  }

  private triggerHat(time: number, level: number): void {
    if (!this.ctx || !this.synthBus || !this.noiseBuffer) return;
    const ctx = this.ctx;
    const src = ctx.createBufferSource();
    src.buffer = this.noiseBuffer;

    const hp = ctx.createBiquadFilter();
    hp.type = 'highpass';
    hp.frequency.setValueAtTime(6800, time);

    const env = ctx.createGain();
    env.gain.setValueAtTime(level, time);
    env.gain.exponentialRampToValueAtTime(0.0001, time + 0.055);

    src.connect(hp);
    hp.connect(env);
    env.connect(this.synthBus);

    src.start(time);
    src.stop(time + 0.07);
  }

  private triggerPluck(freq: number, time: number, dur: number, wave: OscillatorType): void {
    if (!this.ctx || !this.synthBus) return;
    const ctx = this.ctx;
    const osc = ctx.createOscillator();
    osc.type = wave;
    osc.frequency.setValueAtTime(freq, time);

    const filter = ctx.createBiquadFilter();
    filter.type = 'lowpass';
    filter.frequency.setValueAtTime(3400, time);
    filter.frequency.exponentialRampToValueAtTime(720, time + dur);

    const env = ctx.createGain();
    env.gain.setValueAtTime(0.0001, time);
    env.gain.linearRampToValueAtTime(0.095, time + 0.012);
    env.gain.exponentialRampToValueAtTime(0.0001, time + dur);

    osc.connect(filter);
    filter.connect(env);
    env.connect(this.synthBus);

    osc.start(time);
    osc.stop(time + dur + 0.05);
  }

  /**
   * Reads real FFT frequency bins and PCM time-domain samples from the Web Audio AnalyserNode,
   * mapped onto a logarithmic 32 Hz – 16 kHz axis with smooth ballistics and peak-hold caps.
   */
  public sampleTelemetry(): AudioTelemetry {
    const waveform = new Array<number>(WAVEFORM_POINTS).fill(0);

    if (!this.analyser || !this.ctx || !this.isPlaying) {
      // Smoothly decay everything down to a calm flat zero baseline when paused
      for (let i = 0; i < SPECTRUM_BARS; i++) {
        this.smoothedSpectrum[i] *= 0.84;
        this.peakHold[i] = Math.max(0, this.peakHold[i] - 0.018);
      }
      for (let i = 0; i < 4; i++) {
        this.smoothedMini[i] *= 0.82;
      }
      this.smoothedRms *= 0.88;

      return {
        spectrum: [...this.smoothedSpectrum],
        peaks: [...this.peakHold],
        waveform,
        miniBars: [...this.smoothedMini] as [number, number, number, number],
        rmsEnergy: this.smoothedRms,
      };
    }

    this.analyser.getByteFrequencyData(this.freqData);
    this.analyser.getByteTimeDomainData(this.timeData);

    const sampleRate = this.ctx.sampleRate;
    const binHz = sampleRate / this.analyser.fftSize;
    const binCount = this.freqData.length;

    const minLog = Math.log2(32);
    const maxLog = Math.log2(16000);

    for (let i = 0; i < SPECTRUM_BARS; i++) {
      const f0 = Math.pow(2, minLog + (i / SPECTRUM_BARS) * (maxLog - minLog));
      const f1 = Math.pow(2, minLog + ((i + 1) / SPECTRUM_BARS) * (maxLog - minLog));
      const b0 = Math.max(0, Math.min(binCount - 1, Math.floor(f0 / binHz)));
      const b1 = Math.max(b0, Math.min(binCount - 1, Math.ceil(f1 / binHz)));

      let maxVal = 0;
      for (let b = b0; b <= b1; b++) {
        const norm = this.freqData[b] / 255;
        if (norm > maxVal) maxVal = norm;
      }
      // Subtle high-frequency tilt compensation so upper octaves remain visible
      const tilt = 1 + (i / SPECTRUM_BARS) * 0.45;
      const target = Math.min(1, Math.pow(maxVal * tilt, 1.15));

      const prev = this.smoothedSpectrum[i];
      const next = target > prev ? prev + (target - prev) * 0.48 : prev + (target - prev) * 0.16;
      this.smoothedSpectrum[i] = next;

      if (next >= this.peakHold[i]) {
        this.peakHold[i] = next;
      } else {
        this.peakHold[i] = Math.max(next, this.peakHold[i] - 0.009);
      }
    }

    // 4-band mini bars (Sub/Bass, Low-Mid, Mid, Treble)
    const ranges: [number, number][] = [
      [0, 6],
      [6, 13],
      [13, 22],
      [22, 32],
    ];
    for (let b = 0; b < 4; b++) {
      const [start, end] = ranges[b];
      let sum = 0;
      for (let k = start; k < end; k++) sum += this.smoothedSpectrum[k];
      const avg = sum / (end - start);
      this.smoothedMini[b] = this.smoothedMini[b] * 0.65 + Math.min(1, avg * 1.45) * 0.35;
    }

    // Real-time PCM waveform + RMS energy
    let sumSq = 0;
    const stride = this.timeData.length / WAVEFORM_POINTS;
    for (let i = 0; i < WAVEFORM_POINTS; i++) {
      const raw = (this.timeData[Math.floor(i * stride)] - 128) / 128;
      waveform[i] = raw * 1.65;
      sumSq += raw * raw;
    }
    const rms = Math.min(1, Math.sqrt(sumSq / WAVEFORM_POINTS) * 3.4);
    this.smoothedRms = this.smoothedRms * 0.82 + rms * 0.18;

    return {
      spectrum: [...this.smoothedSpectrum],
      peaks: [...this.peakHold],
      waveform,
      miniBars: [...this.smoothedMini] as [number, number, number, number],
      rmsEnergy: this.smoothedRms,
    };
  }
}
