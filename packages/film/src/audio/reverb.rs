// بِسْمِ اللَّهِ الرَّحْمَنِ الرَّحِيم
// This file is part of montrs.
// Copyright (C) 2026-Present Afsall Inc.
// SPDX-License-Identifier: Apache-2.0 OR MIT
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
// http://www.apache.org/licenses/LICENSE-2.0
// Unless required by applicable law or agreed to in writing, software
// distributed under the License is distributed on an "AS IS" BASIS,
// WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
// See the License for the specific language governing permissions and
// limitations under the License.
// Alternatively, this file is available under the MIT License:
// Permission is hereby granted, free of charge, to any person obtaining a copy
// of this software and associated documentation files (the "Software"), to deal
// in the Software without restriction, including without limitation the rights
// to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
// copies of the Software, and to permit persons to whom the Software is
// furnished to do so, subject to the following conditions:
// The above copyright notice and this permission notice shall be included in all
// copies or substantial portions of the Software.
// THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
// IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
// FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
// AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
// LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
// OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
// SOFTWARE.

//! Deterministic reverbs.
//!
//! Two independent implementations are provided:
//!
//! - [`FdnReverb`] — a 16 line Householder feedback delay network with input
//!   diffusion and per-line damping.
//! - [`ConvolutionReverb`] — a stereo convolution reverb driven by a
//!   synthetic, seeded impulse response.
//!
//! Both are pure functions of their parameters and their input: the filter
//! state is created inside [`FdnReverb::process`], so calling it twice with
//! the same input returns bit-identical output.

use crate::audio::{buffer::AudioBuffer, error::AudioError};
use montrs_math::Pcg32;

/// Number of delay lines in the feedback delay network.
pub const FDN_LINES: usize = 16;

/// Base delay lengths in milliseconds at `size = 1.0`.
const BASE_LENGTHS_MS: [f64; FDN_LINES] = [
    29.7, 34.1, 37.9, 41.3, 45.7, 49.9, 54.1, 58.3, 62.9, 67.1, 71.3, 75.7,
    79.9, 84.3, 88.7, 93.1,
];

/// Longest impulse response the synthetic generator will build, in seconds.
pub const MAX_IR_SECONDS: f64 = 4.0;

fn is_prime(n: usize) -> bool {
    if n < 2 {
        return false;
    }
    if n.is_multiple_of(2) {
        return n == 2;
    }
    let mut d = 3;
    while d * d <= n {
        if n.is_multiple_of(d) {
            return false;
        }
        d += 2;
    }
    true
}

fn distinct_primes(targets: &[f64]) -> Vec<usize> {
    let mut used: Vec<usize> = Vec::with_capacity(targets.len());
    for target in targets {
        let mut n = target.round().max(2.0) as usize;
        while used.contains(&n) || !is_prime(n) {
            n += 1;
        }
        used.push(n);
    }
    used
}

struct Delay {
    buffer: Vec<f64>,
    index: usize,
}

impl Delay {
    fn new(length: usize) -> Self {
        Self {
            buffer: vec![0.0; length.max(1)],
            index: 0,
        }
    }

    fn read(&self) -> f64 {
        self.buffer[self.index]
    }

    fn write(&mut self, value: f64) {
        self.buffer[self.index] = value;
        self.index = (self.index + 1) % self.buffer.len();
    }
}

struct Allpass {
    delay: Delay,
    gain: f64,
}

impl Allpass {
    fn new(length: usize, gain: f64) -> Self {
        Self {
            delay: Delay::new(length),
            gain,
        }
    }

    fn tick(&mut self, input: f64) -> f64 {
        let delayed = self.delay.read();
        let out = -self.gain * input + delayed;
        self.delay.write(input + self.gain * out);
        out
    }
}

/// Parameters of the Householder feedback delay network.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FdnParams {
    /// Reverberation time: seconds for the tail to decay by 60 dB.
    pub rt60_s: f64,
    /// High frequency damping in `[0, 1)`; `0` is a bright tail.
    pub damping: f64,
    /// Delay applied to the reverb input, in seconds.
    pub predelay_s: f64,
    /// Scale applied to every delay length; larger is a bigger room.
    pub size: f64,
    /// Level of the reverberated signal.
    pub wet: f64,
    /// Level of the unprocessed signal.
    pub dry: f64,
}

impl Default for FdnParams {
    fn default() -> Self {
        Self {
            rt60_s: 1.2,
            damping: 0.35,
            predelay_s: 0.01,
            size: 1.0,
            wet: 0.25,
            dry: 1.0,
        }
    }
}

impl FdnParams {
    /// Validate every field, returning a descriptive error when one is out
    /// of domain.
    pub fn validate(&self) -> Result<(), AudioError> {
        let finite = self.rt60_s.is_finite()
            && self.damping.is_finite()
            && self.predelay_s.is_finite()
            && self.size.is_finite()
            && self.wet.is_finite()
            && self.dry.is_finite();
        if !finite {
            return Err(AudioError::InvalidParameter(
                "FDN parameters must be finite".to_string(),
            ));
        }
        if self.rt60_s <= 0.0 || self.rt60_s > 30.0 {
            return Err(AudioError::InvalidParameter(format!(
                "rt60 must be in (0, 30] seconds, got {}",
                self.rt60_s
            )));
        }
        if !(0.0..1.0).contains(&self.damping) {
            return Err(AudioError::InvalidParameter(format!(
                "damping must be in [0, 1), got {}",
                self.damping
            )));
        }
        if self.predelay_s < 0.0 || self.predelay_s > 0.5 {
            return Err(AudioError::InvalidParameter(format!(
                "predelay must be in [0, 0.5] seconds, got {}",
                self.predelay_s
            )));
        }
        if self.size < 0.1 || self.size > 4.0 {
            return Err(AudioError::InvalidParameter(format!(
                "size must be in [0.1, 4.0], got {}",
                self.size
            )));
        }
        if self.wet < 0.0 || self.dry < 0.0 {
            return Err(AudioError::InvalidParameter(
                "wet and dry must be non-negative".to_string(),
            ));
        }
        Ok(())
    }
}

/// A 16 line Householder feedback delay network.
///
/// The feedback matrix is `I - 2/N * J` (a Householder reflection), which is
/// orthogonal and costs one sum plus one multiply per line.
#[derive(Clone, Debug, PartialEq)]
pub struct FdnReverb {
    sample_rate: u32,
    params: FdnParams,
    delays: Vec<usize>,
    gains: Vec<f64>,
    predelay: usize,
    diffuser_lengths: [usize; 4],
}

impl FdnReverb {
    /// Build a reverb for `sample_rate`.
    pub fn new(
        sample_rate: u32,
        params: FdnParams,
    ) -> Result<Self, AudioError> {
        if sample_rate == 0 {
            return Err(AudioError::InvalidSampleRate(0));
        }
        params.validate()?;
        let scale = params.size * sample_rate as f64 / 48_000.0;
        let targets: Vec<f64> = BASE_LENGTHS_MS
            .iter()
            .map(|ms| ms / 1000.0 * sample_rate as f64 * params.size)
            .collect();
        let delays = distinct_primes(&targets);
        let gains = delays
            .iter()
            .map(|len| {
                let seconds = *len as f64 / sample_rate as f64;
                10f64.powf(-3.0 * seconds / params.rt60_s)
            })
            .collect();
        let predelay =
            (params.predelay_s * sample_rate as f64).round() as usize;
        let diffuser_lengths = [
            (0.001_7 * sample_rate as f64 * scale).round().max(1.0) as usize,
            (0.002_3 * sample_rate as f64 * scale).round().max(1.0) as usize,
            (0.003_1 * sample_rate as f64 * scale).round().max(1.0) as usize,
            (0.004_3 * sample_rate as f64 * scale).round().max(1.0) as usize,
        ];
        Ok(Self {
            sample_rate,
            params,
            delays,
            gains,
            predelay,
            diffuser_lengths,
        })
    }

    /// Sample rate this reverb was built for.
    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    /// Parameters this reverb was built from.
    pub fn params(&self) -> FdnParams {
        self.params
    }

    /// Delay line lengths in samples, in line order.
    pub fn delay_lengths(&self) -> &[usize] {
        &self.delays
    }

    /// Render `input` through the network.
    ///
    /// Mono input is treated as centred; stereo input keeps its channels.
    /// The output always has two channels and the same number of frames as
    /// the input.
    pub fn process(
        &self,
        input: &AudioBuffer,
    ) -> Result<AudioBuffer, AudioError> {
        let frames = input.frames();
        let left = input.channel(0).unwrap_or(&[]);
        let right = input.channel(1).unwrap_or(left);
        let n = FDN_LINES as f64;
        let in_gain = 1.0 / n.sqrt();
        let out_gain = 1.0 / n.sqrt();

        let mut lines: Vec<Delay> =
            self.delays.iter().map(|len| Delay::new(*len)).collect();
        let mut lowpass = [0.0_f64; FDN_LINES];
        let mut diffusers = [
            Allpass::new(self.diffuser_lengths[0], 0.6),
            Allpass::new(self.diffuser_lengths[1], 0.6),
            Allpass::new(self.diffuser_lengths[2], 0.6),
            Allpass::new(self.diffuser_lengths[3], 0.6),
        ];
        let mut pre = Delay::new(self.predelay.max(1));
        let damping = self.params.damping;

        let mut out_l = Vec::with_capacity(frames);
        let mut out_r = Vec::with_capacity(frames);

        for frame in 0..frames {
            let x_l = left.get(frame).copied().unwrap_or(0.0) as f64;
            let x_r = right.get(frame).copied().unwrap_or(0.0) as f64;
            let delayed = pre.read();
            pre.write((x_l + x_r) * 0.5);
            let d_l = diffusers[0].tick(delayed);
            let d_l = diffusers[1].tick(d_l);
            let d_r = diffusers[2].tick(delayed);
            let d_r = diffusers[3].tick(d_r);

            let mut outputs = [0.0_f64; FDN_LINES];
            let mut sum = 0.0;
            for (index, line) in lines.iter().enumerate() {
                let value = line.read();
                outputs[index] = value;
                sum += value;
            }

            let mut wet_l = 0.0;
            let mut wet_r = 0.0;
            for (index, value) in outputs.iter().enumerate() {
                let sign = if index % 2 == 0 { 1.0 } else { -1.0 };
                wet_l += sign * value;
                wet_r -= sign * value;
                let inject = if index % 2 == 0 { d_l } else { d_r };
                let feedback = (value - 2.0 / n * sum) * self.gains[index];
                lowpass[index] =
                    (1.0 - damping) * feedback + damping * lowpass[index];
                let write = inject * in_gain + lowpass[index];
                if let Some(line) = lines.get_mut(index) {
                    line.write(write);
                }
            }

            out_l.push(
                (x_l * self.params.dry + wet_l * out_gain * self.params.wet)
                    as f32,
            );
            out_r.push(
                (x_r * self.params.dry + wet_r * out_gain * self.params.wet)
                    as f32,
            );
        }

        AudioBuffer::stereo(self.sample_rate, out_l, out_r)
    }
}

/// Parameters of the synthetic impulse response.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct IrParams {
    /// Length of the response in seconds (at most [`MAX_IR_SECONDS`]).
    pub seconds: f64,
    /// Reverberation time in seconds.
    pub rt60_s: f64,
    /// High frequency damping in `[0, 1)`.
    pub damping: f64,
    /// Silence before the first reflection, in seconds.
    pub predelay_s: f64,
    /// Number of discrete early reflections.
    pub early_reflections: usize,
    /// Seed of the noise source; equal seeds give identical responses.
    pub seed: u64,
}

impl Default for IrParams {
    fn default() -> Self {
        Self {
            seconds: 0.6,
            rt60_s: 0.8,
            damping: 0.4,
            predelay_s: 0.004,
            early_reflections: 6,
            seed: 0x5EED_F11A,
        }
    }
}

impl IrParams {
    /// Validate every field.
    pub fn validate(&self) -> Result<(), AudioError> {
        if !(self.seconds.is_finite() && self.rt60_s.is_finite()) {
            return Err(AudioError::InvalidParameter(
                "impulse response parameters must be finite".to_string(),
            ));
        }
        if self.seconds <= 0.0 || self.seconds > MAX_IR_SECONDS {
            return Err(AudioError::InvalidParameter(format!(
                "seconds must be in (0, {MAX_IR_SECONDS}], got {}",
                self.seconds
            )));
        }
        if self.rt60_s <= 0.0 || self.rt60_s > 30.0 {
            return Err(AudioError::InvalidParameter(format!(
                "rt60 must be in (0, 30], got {}",
                self.rt60_s
            )));
        }
        if !(0.0..1.0).contains(&self.damping) {
            return Err(AudioError::InvalidParameter(format!(
                "damping must be in [0, 1), got {}",
                self.damping
            )));
        }
        if self.predelay_s < 0.0 || self.predelay_s >= self.seconds {
            return Err(AudioError::InvalidParameter(format!(
                "predelay must be in [0, seconds), got {}",
                self.predelay_s
            )));
        }
        if self.early_reflections > 64 {
            return Err(AudioError::InvalidParameter(format!(
                "at most 64 early reflections are supported, got {}",
                self.early_reflections
            )));
        }
        Ok(())
    }
}

/// Build a deterministic stereo impulse response.
///
/// The tail is seeded white noise shaped by an exponential decay and a
/// time-varying one-pole lowpass, prefixed by `early_reflections` discrete
/// taps. The pair is normalised so the summed energy of both channels is
/// exactly one.
pub fn synthetic_impulse_response(
    sample_rate: u32,
    params: &IrParams,
) -> Result<(Vec<f32>, Vec<f32>), AudioError> {
    if sample_rate == 0 {
        return Err(AudioError::InvalidSampleRate(0));
    }
    params.validate()?;
    let rate = sample_rate as f64;
    let frames = (params.seconds * rate).round().max(1.0) as usize;
    let predelay = (params.predelay_s * rate).round() as usize;

    let mut channels: Vec<Vec<f64>> = Vec::with_capacity(2);
    for side in 0..2u64 {
        let mut rng = Pcg32::new(params.seed, side + 1);
        let mut tap_rng = Pcg32::new(params.seed, 100 + side);
        let mut channel = vec![0.0_f64; frames];
        let mut lowpass = 0.0_f64;
        for (index, slot) in channel.iter_mut().enumerate() {
            let t = index as f64 / rate;
            let white = rng.next_f64() * 2.0 - 1.0;
            let coefficient = (params.damping
                * (1.0 - (-t / (params.rt60_s * 0.5)).exp()))
            .clamp(0.0, 0.98);
            lowpass = (1.0 - coefficient) * white + coefficient * lowpass;
            let envelope = 10f64.powf(-3.0 * t / params.rt60_s);
            *slot = lowpass * envelope;
        }
        // Discrete early reflections, denser for the right channel so the
        // two sides stay decorrelated.
        let count = params.early_reflections.max(1);
        for k in 0..params.early_reflections {
            let jitter = tap_rng.next_f64();
            let span = 0.005 + 0.075 * (k as f64 + jitter) / count as f64;
            let position =
                predelay + (span * rate).round() as usize + side as usize;
            if let Some(slot) = channel.get_mut(position) {
                let amplitude = 0.7
                    * 0.85_f64.powi(k as i32)
                    * if k % 2 == 0 { 1.0 } else { -1.0 };
                *slot += amplitude;
            }
        }
        channels.push(channel);
    }

    let energy: f64 = channels.iter().flatten().map(|v| v * v).sum();
    let scale = if energy > 0.0 {
        1.0 / energy.sqrt()
    } else {
        1.0
    };
    let mut out: Vec<Vec<f32>> = channels
        .into_iter()
        .map(|channel| {
            channel.into_iter().map(|v| (v * scale) as f32).collect()
        })
        .collect();
    let right = out.pop().unwrap_or_default();
    let left = out.pop().unwrap_or_default();
    Ok((left, right))
}

/// Direct (time domain) convolution of a signal with a kernel.
///
/// The result has `signal.len() + kernel.len() - 1` samples; an empty
/// operand yields an empty result.
pub fn convolve(signal: &[f32], kernel: &[f32]) -> Vec<f32> {
    if signal.is_empty() || kernel.is_empty() {
        return Vec::new();
    }
    let mut out = vec![0.0_f32; signal.len() + kernel.len() - 1];
    for (i, sample) in signal.iter().enumerate() {
        if *sample == 0.0 {
            continue;
        }
        for (j, tap) in kernel.iter().enumerate() {
            out[i + j] += sample * tap;
        }
    }
    out
}

/// A stereo convolution reverb.
#[derive(Clone, Debug, PartialEq)]
pub struct ConvolutionReverb {
    sample_rate: u32,
    ir_left: Vec<f32>,
    ir_right: Vec<f32>,
    wet: f64,
    dry: f64,
}

impl ConvolutionReverb {
    /// Build a reverb from explicit impulse responses.
    ///
    /// Both responses must be non-empty and the wet/dry levels must be
    /// finite and non-negative.
    pub fn new(
        sample_rate: u32,
        ir_left: Vec<f32>,
        ir_right: Vec<f32>,
        wet: f64,
        dry: f64,
    ) -> Result<Self, AudioError> {
        if sample_rate == 0 {
            return Err(AudioError::InvalidSampleRate(0));
        }
        if ir_left.is_empty() || ir_right.is_empty() {
            return Err(AudioError::InvalidParameter(
                "impulse responses must not be empty".to_string(),
            ));
        }
        if !wet.is_finite() || !dry.is_finite() || wet < 0.0 || dry < 0.0 {
            return Err(AudioError::InvalidParameter(
                "wet and dry must be finite and non-negative".to_string(),
            ));
        }
        Ok(Self {
            sample_rate,
            ir_left,
            ir_right,
            wet,
            dry,
        })
    }

    /// Build a reverb from a synthetic impulse response.
    pub fn from_params(
        sample_rate: u32,
        params: &IrParams,
        wet: f64,
        dry: f64,
    ) -> Result<Self, AudioError> {
        let (left, right) = synthetic_impulse_response(sample_rate, params)?;
        Self::new(sample_rate, left, right, wet, dry)
    }

    /// The left impulse response.
    pub fn impulse_left(&self) -> &[f32] {
        &self.ir_left
    }

    /// The right impulse response.
    pub fn impulse_right(&self) -> &[f32] {
        &self.ir_right
    }

    /// Render `input` through the convolution reverb.
    ///
    /// The output is two channels wide and as long as the input; the tail
    /// that would extend past the input is dropped.
    pub fn process(
        &self,
        input: &AudioBuffer,
    ) -> Result<AudioBuffer, AudioError> {
        let frames = input.frames();
        let left = input.channel(0).unwrap_or(&[]);
        let right = input.channel(1).unwrap_or(left);
        let wet_l = convolve(left, &self.ir_left);
        let wet_r = convolve(right, &self.ir_right);
        let mut out_l = Vec::with_capacity(frames);
        let mut out_r = Vec::with_capacity(frames);
        for frame in 0..frames {
            let x_l = left.get(frame).copied().unwrap_or(0.0) as f64;
            let x_r = right.get(frame).copied().unwrap_or(0.0) as f64;
            let w_l = wet_l.get(frame).copied().unwrap_or(0.0) as f64;
            let w_r = wet_r.get(frame).copied().unwrap_or(0.0) as f64;
            out_l.push((x_l * self.dry + w_l * self.wet) as f32);
            out_r.push((x_r * self.dry + w_r * self.wet) as f32);
        }
        AudioBuffer::stereo(self.sample_rate, out_l, out_r)
    }
}

/// Either reverb implementation, for callers that hold one abstractly.
#[derive(Clone, Debug, PartialEq)]
pub enum Reverb {
    /// Householder feedback delay network.
    Fdn(FdnReverb),
    /// Stereo convolution reverb.
    Convolution(ConvolutionReverb),
}

impl Reverb {
    /// Render `input` through the wrapped reverb.
    pub fn process(
        &self,
        input: &AudioBuffer,
    ) -> Result<AudioBuffer, AudioError> {
        match self {
            Reverb::Fdn(reverb) => reverb.process(input),
            Reverb::Convolution(reverb) => reverb.process(input),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn impulse(rate: u32, frames: usize) -> AudioBuffer {
        let mut samples = vec![0.0_f32; frames];
        samples[0] = 1.0;
        AudioBuffer::mono(rate, samples).expect("valid")
    }

    #[test]
    fn primes_are_distinct() {
        let primes = distinct_primes(&[100.0, 100.0, 101.0, 1439.0]);
        assert_eq!(primes.len(), 4);
        for (index, prime) in primes.iter().enumerate() {
            assert!(is_prime(*prime));
            assert!(!primes[..index].contains(prime));
        }
    }

    #[test]
    fn fdn_rejects_bad_parameters() {
        let bad = FdnParams {
            rt60_s: 0.0,
            ..FdnParams::default()
        };
        assert!(FdnReverb::new(48_000, bad).is_err());
        let bad = FdnParams {
            damping: 1.0,
            ..FdnParams::default()
        };
        assert!(FdnReverb::new(48_000, bad).is_err());
        assert!(FdnReverb::new(0, FdnParams::default()).is_err());
    }

    #[test]
    fn fdn_tail_decays_and_is_reproducible() {
        let reverb =
            FdnReverb::new(8_000, FdnParams::default()).expect("valid");
        let out = reverb.process(&impulse(8_000, 4_000)).expect("renders");
        let left = out.channel(0).expect("left").to_vec();
        let head: f64 =
            left[100..600].iter().map(|v| (*v as f64).powi(2)).sum();
        let tail: f64 =
            left[3_400..4_000].iter().map(|v| (*v as f64).powi(2)).sum();
        assert!(head > 0.0, "early tail must carry energy");
        assert!(tail < head * 0.05, "tail must decay: {tail} vs {head}");
        let again = reverb.process(&impulse(8_000, 4_000)).expect("renders");
        assert_eq!(out, again);
    }

    #[test]
    fn fdn_dry_only_is_transparent() {
        let params = FdnParams {
            wet: 0.0,
            dry: 1.0,
            ..FdnParams::default()
        };
        let reverb = FdnReverb::new(8_000, params).expect("valid");
        let mut input = impulse(8_000, 64);
        input.channel_mut(0).expect("channel")[5] = -0.5;
        let out = reverb.process(&input).expect("renders");
        assert_eq!(out.channel(0), input.channel(0));
        assert_eq!(out.channel(1), input.channel(0));
    }

    #[test]
    fn impulse_response_is_deterministic_and_normalised() {
        let params = IrParams {
            seconds: 0.05,
            ..IrParams::default()
        };
        let (left, right) =
            synthetic_impulse_response(8_000, &params).expect("generates");
        let (left2, right2) =
            synthetic_impulse_response(8_000, &params).expect("generates");
        assert_eq!(left, left2);
        assert_eq!(right, right2);
        assert_ne!(left, right);
        let energy: f64 = left
            .iter()
            .chain(right.iter())
            .map(|v| (*v as f64).powi(2))
            .sum();
        assert!((energy - 1.0).abs() < 1e-6, "energy {energy}");
    }

    #[test]
    fn impulse_response_rejects_bad_parameters() {
        let bad = IrParams {
            seconds: 0.0,
            ..IrParams::default()
        };
        assert!(synthetic_impulse_response(8_000, &bad).is_err());
        let bad = IrParams {
            predelay_s: 1.0,
            ..IrParams::default()
        };
        assert!(synthetic_impulse_response(8_000, &bad).is_err());
        assert!(synthetic_impulse_response(0, &IrParams::default()).is_err());
    }

    #[test]
    fn convolution_with_unit_impulse_is_identity() {
        let signal = vec![1.0_f32, -2.0, 3.0, 0.25];
        let out = convolve(&signal, &[1.0]);
        assert_eq!(out, signal);
        let delayed = convolve(&signal, &[0.0, 1.0]);
        assert_eq!(&delayed[1..5], &signal[..]);
        assert!(convolve(&[], &[1.0]).is_empty());
    }

    #[test]
    fn convolution_reverb_delays_signal() {
        let reverb = ConvolutionReverb::new(
            8_000,
            vec![0.0, 1.0],
            vec![0.0, 1.0],
            1.0,
            0.0,
        )
        .expect("valid");
        let mut samples = vec![0.0_f32; 8];
        samples[0] = 1.0;
        let input = AudioBuffer::mono(8_000, samples).expect("valid");
        let out = reverb.process(&input).expect("renders");
        assert_eq!(
            out.channel(0),
            Some(&[0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0][..])
        );
        assert!(
            ConvolutionReverb::new(8_000, vec![], vec![1.0], 1.0, 1.0).is_err()
        );
    }

    #[test]
    fn reverb_enum_dispatches() {
        let reverb = Reverb::Fdn(
            FdnReverb::new(8_000, FdnParams::default()).expect("valid"),
        );
        let out = reverb.process(&impulse(8_000, 128)).expect("renders");
        assert_eq!(out.channel_count(), 2);
    }
}
