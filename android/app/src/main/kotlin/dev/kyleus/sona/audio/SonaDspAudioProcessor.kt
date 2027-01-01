package dev.kyleus.sona.audio

import androidx.annotation.OptIn
import androidx.media3.common.C
import androidx.media3.common.audio.AudioProcessor.AudioFormat
import androidx.media3.common.audio.BaseAudioProcessor
import androidx.media3.common.util.UnstableApi
import dev.kyleus.sona.model.EqPreset
import dev.kyleus.sona.model.ReverbPreset
import dev.kyleus.sona.model.SoundSettings
import dev.kyleus.sona.model.SpatialMode
import java.nio.ByteBuffer
import kotlin.math.PI
import kotlin.math.abs
import kotlin.math.cos
import kotlin.math.pow
import kotlin.math.sin
import kotlin.math.sqrt
import kotlin.math.tanh

/**
 * Real-time 64-bit (`Double`) ExoPlayer `AudioProcessor` implementing Sona's complete DSP chain:
 * - Preamp gain
 * - 10-band peaking biquad EQ (`31.25 Hz` .. `16 kHz`, RBJ Audio EQ Cookbook, Direct Form II Transposed)
 * - 8D / 16D circular azimuth spatial panner
 * - Stereo Schroeder comb+allpass Reverb (`Room / Hall / Atmosphere`)
 * - Soft-knee True-Peak Limiter (`-0.25 dBFS`) so boosted bass never clips
 *
 * Bit-exact passthrough with zero CPU cost when all DSP stages are bypassed.
 */
@OptIn(UnstableApi::class)
class SonaDspAudioProcessor : BaseAudioProcessor() {

    @Volatile
    private var settings: SoundSettings = SoundSettings()

    @Volatile
    private var coeffsDirty = true

    private var sampleRate = 48_000.0
    private var channels = 2

    // 10-band biquad filter coefficients (shared across channels) + per-channel state (L/R)
    private val b0 = DoubleArray(BANDS) { 1.0 }
    private val b1 = DoubleArray(BANDS)
    private val b2 = DoubleArray(BANDS)
    private val a1 = DoubleArray(BANDS)
    private val a2 = DoubleArray(BANDS)

    private val z1L = DoubleArray(BANDS)
    private val z2L = DoubleArray(BANDS)
    private val z1R = DoubleArray(BANDS)
    private val z2R = DoubleArray(BANDS)

    private var preampGain = 1.0
    private var spatialPhase = 0.0
    // Smooth 8 ms anti-click fade-in ramp after every flush / track switch / stage toggle
    private var fadeFramesTotal = 384
    private var fadeFramesRemaining = 0
    private var lastStageMask = 0

    // Lightweight zero-allocation stereo Schroeder reverb (4 combs + 2 allpass per channel),
    // scaled dynamically to the active sample rate in onConfigure().
    private val baseCombDelaysL = intArrayOf(1116, 1188, 1277, 1356)
    private val baseCombDelaysR = intArrayOf(1139, 1211, 1300, 1379)
    private val baseAllpassDelays = intArrayOf(556, 441)
    private var combDelaysL = baseCombDelaysL.copyOf()
    private var combDelaysR = baseCombDelaysR.copyOf()
    private var allpassDelays = baseAllpassDelays.copyOf()
    private var combBufL = Array(4) { i -> DoubleArray(baseCombDelaysL[i]) }
    private var combBufR = Array(4) { i -> DoubleArray(baseCombDelaysR[i]) }
    private val combIdxL = IntArray(4)
    private val combIdxR = IntArray(4)
    private val combFilterL = DoubleArray(4)
    private val combFilterR = DoubleArray(4)
    private var apBufL = Array(2) { i -> DoubleArray(baseAllpassDelays[i]) }
    private var apBufR = Array(2) { i -> DoubleArray(baseAllpassDelays[i]) }
    private val apIdxL = IntArray(2)
    private val apIdxR = IntArray(2)

    fun updateSettings(next: SoundSettings) {
        settings = next
        coeffsDirty = true
    }

    override fun onConfigure(inputAudioFormat: AudioFormat): AudioFormat {
        // Safely bypass DSP instead of crashing ExoPlayer if an unusual track uses >2 channels or float PCM
        if (inputAudioFormat.encoding != C.ENCODING_PCM_16BIT || inputAudioFormat.channelCount !in 1..2) {
            return AudioFormat.NOT_SET
        }
        sampleRate = inputAudioFormat.sampleRate.toDouble().coerceAtLeast(8_000.0)
        channels = inputAudioFormat.channelCount
        val scale = (sampleRate / 44_100.0).coerceIn(0.5, 4.5)
        combDelaysL = IntArray(4) { i -> (baseCombDelaysL[i] * scale).toInt().coerceAtLeast(16) }
        combDelaysR = IntArray(4) { i -> (baseCombDelaysR[i] * scale).toInt().coerceAtLeast(16) }
        allpassDelays = IntArray(2) { i -> (baseAllpassDelays[i] * scale).toInt().coerceAtLeast(16) }
        combBufL = Array(4) { i -> DoubleArray(combDelaysL[i]) }
        combBufR = Array(4) { i -> DoubleArray(combDelaysR[i]) }
        apBufL = Array(2) { i -> DoubleArray(allpassDelays[i]) }
        apBufR = Array(2) { i -> DoubleArray(allpassDelays[i]) }
        fadeFramesTotal = (sampleRate * 0.008).toInt().coerceIn(64, 1024)
        coeffsDirty = true
        lastStageMask = 0
        resetDspState()
        return inputAudioFormat
    }

    override fun queueInput(inputBuffer: ByteBuffer) {
        val remaining = inputBuffer.remaining()
        if (remaining == 0) return

        val s = settings
        val needsEq = s.eqEnabled && (s.bands.any { abs(it) > 0.05f } || abs(s.preampDb) > 0.05f)
        val needsSpatial = s.spatialMode != SpatialMode.OFF && channels == 2
        val needsReverb = s.reverbPreset != ReverbPreset.OFF
        val stageMask = (if (needsEq) 1 else 0) or
            (if (needsSpatial) 2 else 0) or
            (if (needsReverb) 4 else 0)
        if (stageMask != lastStageMask) {
            // Flush stale biquad/reverb delay tails and apply a 8 ms anti-click ramp whenever a
            // stage is toggled on or off so toggling never pops.
            resetDspState()
            fadeFramesRemaining = fadeFramesTotal
            lastStageMask = stageMask
        }

        val frameSize = channels * 2
        val usableBytes = (remaining / frameSize) * frameSize
        if (usableBytes == 0) {
            inputBuffer.position(inputBuffer.limit())
            return
        }
        val out = replaceOutputBuffer(usableBytes)

        // Bit-exact zero-overhead passthrough when DSP is off AND anti-click ramp has finished
        if (!needsEq && !needsSpatial && !needsReverb && fadeFramesRemaining <= 0) {
            val origLimit = inputBuffer.limit()
            inputBuffer.limit(inputBuffer.position() + usableBytes)
            out.put(inputBuffer)
            inputBuffer.limit(origLimit)
            inputBuffer.position(origLimit)
            out.flip()
            return
        }

        if (coeffsDirty) {
            recomputeCoefficients(s)
            coeffsDirty = false
        }

        val (revWet, revFeedback, revDamp) = when (s.reverbPreset) {
            ReverbPreset.OFF -> Triple(0.0, 0.0, 0.5)
            ReverbPreset.ROOM -> Triple(0.18, 0.70, 0.42)
            ReverbPreset.HALL -> Triple(0.30, 0.82, 0.30)
            ReverbPreset.ATMOSPHERE -> Triple(0.42, 0.88, 0.22)
        }
        val spatialRateHz = when (s.spatialMode) {
            SpatialMode.OFF -> 0.0
            SpatialMode.AUDIO_8D -> 0.13
            SpatialMode.AUDIO_16D -> 0.26
        }
        val spatialInc = 2.0 * PI * spatialRateHz / sampleRate
        val invScale = 1.0 / 32768.0

        if (channels == 2) {
            val frames = usableBytes / 4
            for (f in 0 until frames) {
                var l = inputBuffer.short.toDouble() * invScale
                var r = inputBuffer.short.toDouble() * invScale

                if (needsEq) {
                    l *= preampGain
                    r *= preampGain
                    for (b in 0 until BANDS) {
                        val b0v = b0[b]
                        val b1v = b1[b]
                        val b2v = b2[b]
                        val a1v = a1[b]
                        val a2v = a2[b]

                        val yl = b0v * l + z1L[b]
                        if (yl.isFinite()) {
                            z1L[b] = b1v * l - a1v * yl + z2L[b]
                            z2L[b] = b2v * l - a2v * yl
                            l = yl
                        } else {
                            z1L[b] = 0.0
                            z2L[b] = 0.0
                            l = 0.0
                        }

                        val yr = b0v * r + z1R[b]
                        if (yr.isFinite()) {
                            z1R[b] = b1v * r - a1v * yr + z2R[b]
                            z2R[b] = b2v * r - a2v * yr
                            r = yr
                        } else {
                            z1R[b] = 0.0
                            z2R[b] = 0.0
                            r = 0.0
                        }
                    }
                }

                if (needsSpatial) {
                    spatialPhase += spatialInc
                    if (spatialPhase >= 2.0 * PI) spatialPhase -= 2.0 * PI
                    val pan = sin(spatialPhase) // -1..+1
                    val depth = 0.86 + 0.14 * cos(spatialPhase)
                    val angle = (pan * 0.65 + 1.0) * (PI * 0.25)
                    val gL = cos(angle) * sqrt(2.0) * depth
                    val gR = sin(angle) * sqrt(2.0) * depth
                    val mid = (l + r) * 0.5
                    val side = (l - r) * 0.5
                    l = (mid + side * 0.85) * gL
                    r = (mid - side * 0.85) * gR
                }

                if (needsReverb) {
                    val monoIn = (l + r) * 0.5 * 0.28
                    var wetL = 0.0
                    var wetR = 0.0
                    for (c in 0 until 4) {
                        val lenL = combDelaysL[c]
                        val iL = combIdxL[c]
                        val outL = combBufL[c][iL]
                        combFilterL[c] = flushDenormal(outL * (1.0 - revDamp) + combFilterL[c] * revDamp)
                        combBufL[c][iL] = flushDenormal(monoIn + combFilterL[c] * revFeedback)
                        combIdxL[c] = if (iL + 1 >= lenL) 0 else iL + 1
                        wetL += outL

                        val lenR = combDelaysR[c]
                        val iR = combIdxR[c]
                        val outR = combBufR[c][iR]
                        combFilterR[c] = flushDenormal(outR * (1.0 - revDamp) + combFilterR[c] * revDamp)
                        combBufR[c][iR] = flushDenormal(monoIn + combFilterR[c] * revFeedback)
                        combIdxR[c] = if (iR + 1 >= lenR) 0 else iR + 1
                        wetR += outR
                    }
                    for (a in 0 until 2) {
                        val len = allpassDelays[a]
                        val iL = apIdxL[a]
                        val bOutL = apBufL[a][iL]
                        val yL = -wetL + bOutL
                        apBufL[a][iL] = flushDenormal(wetL + bOutL * 0.5)
                        apIdxL[a] = if (iL + 1 >= len) 0 else iL + 1
                        wetL = yL

                        val iR = apIdxR[a]
                        val bOutR = apBufR[a][iR]
                        val yR = -wetR + bOutR
                        apBufR[a][iR] = flushDenormal(wetR + bOutR * 0.5)
                        apIdxR[a] = if (iR + 1 >= len) 0 else iR + 1
                        wetR = yR
                    }
                    val dry = 1.0 - revWet * 0.35
                    l = l * dry + wetL * revWet
                    r = r * dry + wetR * revWet
                }

                if (fadeFramesRemaining > 0) {
                    val done = fadeFramesTotal - fadeFramesRemaining
                    val ramp = 0.5 - 0.5 * cos(PI * done.toDouble() / fadeFramesTotal.coerceAtLeast(1).toDouble())
                    l *= ramp
                    r *= ramp
                    fadeFramesRemaining--
                }

                out.putShort(softLimitToPcm16(l))
                out.putShort(softLimitToPcm16(r))
            }
        } else {
            val samples = usableBytes / 2
            for (i in 0 until samples) {
                var x = inputBuffer.short.toDouble() * invScale
                if (needsEq) {
                    x *= preampGain
                    for (b in 0 until BANDS) {
                        val y = b0[b] * x + z1L[b]
                        if (y.isFinite()) {
                            z1L[b] = b1[b] * x - a1[b] * y + z2L[b]
                            z2L[b] = b2[b] * x - a2[b] * y
                            x = y
                        } else {
                            z1L[b] = 0.0
                            z2L[b] = 0.0
                            x = 0.0
                        }
                    }
                }
                if (needsReverb) {
                    val monoIn = x * 0.28
                    var wet = 0.0
                    for (c in 0 until 4) {
                        val len = combDelaysL[c]
                        val idx = combIdxL[c]
                        val outC = combBufL[c][idx]
                        combFilterL[c] = flushDenormal(outC * (1.0 - revDamp) + combFilterL[c] * revDamp)
                        combBufL[c][idx] = flushDenormal(monoIn + combFilterL[c] * revFeedback)
                        combIdxL[c] = if (idx + 1 >= len) 0 else idx + 1
                        wet += outC
                    }
                    for (a in 0 until 2) {
                        val len = allpassDelays[a]
                        val idx = apIdxL[a]
                        val bOut = apBufL[a][idx]
                        val y = -wet + bOut
                        apBufL[a][idx] = flushDenormal(wet + bOut * 0.5)
                        apIdxL[a] = if (idx + 1 >= len) 0 else idx + 1
                        wet = y
                    }
                    val dry = 1.0 - revWet * 0.35
                    x = x * dry + wet * revWet
                }
                if (fadeFramesRemaining > 0) {
                    val done = fadeFramesTotal - fadeFramesRemaining
                    val ramp = 0.5 - 0.5 * cos(PI * done.toDouble() / fadeFramesTotal.coerceAtLeast(1).toDouble())
                    x *= ramp
                    fadeFramesRemaining--
                }
                out.putShort(softLimitToPcm16(x))
            }
        }

        // Consume any trailing non-frame-aligned byte so DefaultAudioSink never stalls
        if (inputBuffer.hasRemaining()) {
            inputBuffer.position(inputBuffer.limit())
        }
        out.flip()
    }

    override fun onFlush() {
        resetDspState()
        fadeFramesTotal = (sampleRate * 0.008).toInt().coerceIn(64, 1024)
        fadeFramesRemaining = fadeFramesTotal
    }

    override fun onReset() {
        resetDspState()
    }

    private fun resetDspState() {
        z1L.fill(0.0)
        z2L.fill(0.0)
        z1R.fill(0.0)
        z2R.fill(0.0)
        combBufL.forEach { it.fill(0.0) }
        combBufR.forEach { it.fill(0.0) }
        combIdxL.fill(0)
        combIdxR.fill(0)
        combFilterL.fill(0.0)
        combFilterR.fill(0.0)
        apBufL.forEach { it.fill(0.0) }
        apBufR.forEach { it.fill(0.0) }
        apIdxL.fill(0)
        apIdxR.fill(0)
    }

    private fun recomputeCoefficients(s: SoundSettings) {
        preampGain = 10.0.pow(s.preampDb.toDouble().coerceIn(-12.0, 12.0) / 20.0)
        val nyquist = sampleRate * 0.48
        val q = 1.41421356 // 1-octave bandwidth

        for (i in 0 until BANDS) {
            val gainDb = (s.bands.getOrNull(i) ?: 0f).toDouble().coerceIn(-12.0, 12.0)
            val freq = EqPreset.FREQ_HZ[i].coerceAtMost(nyquist)
            if (abs(gainDb) < 0.05) {
                b0[i] = 1.0
                b1[i] = 0.0
                b2[i] = 0.0
                a1[i] = 0.0
                a2[i] = 0.0
                continue
            }
            val a = 10.0.pow(gainDb / 40.0)
            val w0 = 2.0 * PI * freq / sampleRate
            val sinW0 = sin(w0)
            val cosW0 = cos(w0)
            val alpha = sinW0 / (2.0 * q)

            val rawB0 = 1.0 + alpha * a
            val rawB1 = -2.0 * cosW0
            val rawB2 = 1.0 - alpha * a
            val rawA0 = 1.0 + alpha / a
            val rawA1 = -2.0 * cosW0
            val rawA2 = 1.0 - alpha / a

            b0[i] = rawB0 / rawA0
            b1[i] = rawB1 / rawA0
            b2[i] = rawB2 / rawA0
            a1[i] = rawA1 / rawA0
            a2[i] = rawA2 / rawA0
        }
    }

    companion object {
        private const val BANDS = 10
        private const val CEILING = 0.9716 // -0.25 dBFS true-peak ceiling
        private const val KNEE = 0.88

        fun flushDenormal(v: Double): Double =
            if (!v.isFinite() || abs(v) < 1e-18) 0.0 else v

        fun softLimitToPcm16(sample: Double): Short {
            if (!sample.isFinite()) return 0
            val mag = abs(sample)
            val limited = if (mag <= KNEE) {
                sample
            } else {
                val excess = (mag - KNEE) / (CEILING - KNEE)
                val shaped = KNEE + (CEILING - KNEE) * tanh(excess)
                if (sample >= 0.0) shaped else -shaped
            }
            val scaled = (limited * 32767.0).toInt().coerceIn(-32768, 32767)
            return scaled.toShort()
        }
    }
}
