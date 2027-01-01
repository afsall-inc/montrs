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

//! Spectral and time-domain analysis.
//!
//! Everything here is a pure function of the samples it is given: an
//! in-place radix-2 FFT, a windowed spectrum, a short-time Fourier
//! transform, spectral-flux onset detection, level metering, a YIN-lite
//! fundamental estimator and sinusoidal partial tracking.

use crate::audio::{buffer::linear_to_db, error::AudioError};
use std::f64::consts::PI;

/// Analysis window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Window {
    /// No shaping.
    Rectangular,
    /// Raised cosine.
    Hann,
    /// Hamming.
    Hamming,
    /// Three-term Blackman.
    Blackman,
}

impl Window {
    /// Window coefficient at `index` for a window of `length` samples.
    pub fn coefficient(self, index: usize, length: usize) -> f64 {
        if length <= 1 {
            return 1.0;
        }
        let phase = 2.0 * PI * index as f64 / (length - 1) as f64;
        match self {
            Window::Rectangular => 1.0,
            Window::Hann => 0.5 - 0.5 * phase.cos(),
            Window::Hamming => 0.54 - 0.46 * phase.cos(),
            Window::Blackman => {
                0.42 - 0.5 * phase.cos() + 0.08 * (2.0 * phase).cos()
            }
        }
    }

    /// Multiply `samples` by the window.
    pub fn apply(self, samples: &[f32]) -> Vec<f64> {
        let length = samples.len();
        samples
            .iter()
            .enumerate()
            .map(|(index, value)| {
                *value as f64 * self.coefficient(index, length)
            })
            .collect()
    }

    /// Mean window coefficient; used to normalise magnitudes back to
    /// amplitude.
    pub fn coherent_gain(self, length: usize) -> f64 {
        if length == 0 {
            return 1.0;
        }
        let sum: f64 = (0..length)
            .map(|index| self.coefficient(index, length))
            .sum();
        sum / length as f64
    }
}

/// In-place radix-2 forward FFT.
///
/// `re` and `im` must have the same power-of-two length.
pub fn fft_in_place(re: &mut [f64], im: &mut [f64]) -> Result<(), AudioError> {
    let n = re.len();
    if n == 0 || im.len() != n || !n.is_power_of_two() {
        return Err(AudioError::InvalidParameter(format!(
            "FFT needs equal, non-empty, power-of-two buffers, got {} and {}",
            n,
            im.len()
        )));
    }
    // Bit reversal permutation.
    let mut j = 0usize;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j ^= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let mut len = 2;
    while len <= n {
        let half = len / 2;
        let angle = -2.0 * PI / len as f64;
        for start in (0..n).step_by(len) {
            for k in 0..half {
                let theta = angle * k as f64;
                let wr = theta.cos();
                let wi = theta.sin();
                let a = start + k;
                let b = a + half;
                let tr = re[b] * wr - im[b] * wi;
                let ti = re[b] * wi + im[b] * wr;
                re[b] = re[a] - tr;
                im[b] = im[a] - ti;
                re[a] += tr;
                im[a] += ti;
            }
        }
        len <<= 1;
    }
    Ok(())
}

/// In-place radix-2 inverse FFT (unnormalised by convention, then scaled by
/// `1/n`).
pub fn ifft_in_place(re: &mut [f64], im: &mut [f64]) -> Result<(), AudioError> {
    for value in im.iter_mut() {
        *value = -*value;
    }
    fft_in_place(re, im)?;
    let n = re.len() as f64;
    for value in re.iter_mut() {
        *value /= n;
    }
    for value in im.iter_mut() {
        *value = -(*value / n);
    }
    Ok(())
}

/// A single-sided magnitude spectrum.
#[derive(Clone, Debug, PartialEq)]
pub struct Spectrum {
    /// Width of one bin in hertz.
    pub bin_hz: f64,
    /// Magnitudes, `0..=fft_size / 2`.
    pub magnitudes: Vec<f64>,
    /// Phases in radians, same length as `magnitudes`.
    pub phases: Vec<f64>,
    /// Size of the transform that produced this spectrum.
    pub fft_size: usize,
}

impl Spectrum {
    /// Number of bins.
    pub fn bin_count(&self) -> usize {
        self.magnitudes.len()
    }

    /// Bin index closest to `hz` (clamped to the available range).
    pub fn bin_of(&self, hz: f64) -> usize {
        if self.bin_hz <= 0.0 || hz <= 0.0 {
            return 0;
        }
        let index = (hz / self.bin_hz).round() as usize;
        index.min(self.magnitudes.len().saturating_sub(1))
    }

    /// Bin with the largest magnitude.
    pub fn peak_bin(&self) -> Option<usize> {
        self.magnitudes
            .iter()
            .enumerate()
            .max_by(|a, b| a.1.total_cmp(b.1))
            .map(|(index, _)| index)
    }

    /// Magnitude of the bin closest to `hz`.
    pub fn magnitude_at(&self, hz: f64) -> f64 {
        self.magnitudes.get(self.bin_of(hz)).copied().unwrap_or(0.0)
    }

    /// Sum of the squared magnitudes.
    pub fn energy(&self) -> f64 {
        self.magnitudes.iter().map(|m| m * m).sum()
    }
}

fn frame_spectrum(
    samples: &[f32],
    sample_rate: u32,
    fft_size: usize,
    window: Window,
) -> Result<Spectrum, AudioError> {
    if sample_rate == 0 {
        return Err(AudioError::InvalidSampleRate(0));
    }
    if fft_size == 0 || !fft_size.is_power_of_two() {
        return Err(AudioError::InvalidParameter(format!(
            "fft_size must be a power of two, got {fft_size}"
        )));
    }
    let mut re = vec![0.0_f64; fft_size];
    let mut im = vec![0.0_f64; fft_size];
    for (index, slot) in re.iter_mut().enumerate() {
        let value = samples.get(index).copied().unwrap_or(0.0) as f64;
        *slot = value * window.coefficient(index, fft_size);
    }
    fft_in_place(&mut re, &mut im)?;
    let bins = fft_size / 2 + 1;
    let mut magnitudes = Vec::with_capacity(bins);
    let mut phases = Vec::with_capacity(bins);
    for index in 0..bins {
        let (r, i) = (re[index], im[index]);
        magnitudes.push((r * r + i * i).sqrt());
        phases.push(i.atan2(r));
    }
    Ok(Spectrum {
        bin_hz: sample_rate as f64 / fft_size as f64,
        magnitudes,
        phases,
        fft_size,
    })
}

/// Spectrum of the first `fft_size` samples (zero padded when the input is
/// shorter).
pub fn spectrum(
    samples: &[f32],
    sample_rate: u32,
    fft_size: usize,
    window: Window,
) -> Result<Spectrum, AudioError> {
    frame_spectrum(samples, sample_rate, fft_size, window)
}

/// Short-time Fourier transform.
///
/// Frames start every `hop` samples. When the input is shorter than
/// `fft_size` a single zero-padded frame is returned.
pub fn stft(
    samples: &[f32],
    sample_rate: u32,
    fft_size: usize,
    hop: usize,
    window: Window,
) -> Result<Vec<Spectrum>, AudioError> {
    if hop == 0 {
        return Err(AudioError::InvalidParameter(
            "hop must be at least one sample".to_string(),
        ));
    }
    if samples.len() < fft_size {
        return Ok(vec![frame_spectrum(
            samples,
            sample_rate,
            fft_size,
            window,
        )?]);
    }
    let mut out = Vec::new();
    let mut start = 0usize;
    while start + fft_size <= samples.len() {
        out.push(frame_spectrum(
            &samples[start..start + fft_size],
            sample_rate,
            fft_size,
            window,
        )?);
        start += hop;
    }
    Ok(out)
}

/// Level report of a sample run.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LevelMeter {
    /// Largest absolute sample value.
    pub peak: f64,
    /// Root mean square.
    pub rms: f64,
    /// Peak in dBFS, floored at [`SILENCE_DB`].
    pub peak_db: f64,
    /// RMS in dBFS, floored at [`SILENCE_DB`].
    pub rms_db: f64,
    /// Peak minus RMS in decibels.
    pub crest_db: f64,
}

/// Meter a run of samples.
pub fn meter(samples: &[f32]) -> LevelMeter {
    let peak = samples
        .iter()
        .fold(0.0_f64, |acc, v| acc.max((*v as f64).abs()));
    let rms = if samples.is_empty() {
        0.0
    } else {
        let sum: f64 = samples
            .iter()
            .map(|v| {
                let v = *v as f64;
                v * v
            })
            .sum();
        (sum / samples.len() as f64).sqrt()
    };
    let peak_db = linear_to_db(peak);
    let rms_db = linear_to_db(rms);
    LevelMeter {
        peak,
        rms,
        peak_db,
        rms_db,
        crest_db: peak_db - rms_db,
    }
}

fn envelope(
    samples: &[f32],
    window: usize,
    root_mean_square: bool,
) -> Result<Vec<f32>, AudioError> {
    if window == 0 {
        return Err(AudioError::InvalidParameter(
            "envelope window must be at least one sample".to_string(),
        ));
    }
    let mut out = Vec::with_capacity(samples.len() / window + 1);
    for block in samples.chunks(window) {
        let peak = block
            .iter()
            .fold(0.0_f64, |acc, v| acc.max((*v as f64).abs()));
        let value = if root_mean_square {
            let sum: f64 = block
                .iter()
                .map(|v| {
                    let v = *v as f64;
                    v * v
                })
                .sum();
            (sum / block.len() as f64).sqrt()
        } else {
            peak
        };
        out.push(value as f32);
    }
    Ok(out)
}

/// Non-overlapping block peak envelope.
pub fn peak_envelope(
    samples: &[f32],
    window: usize,
) -> Result<Vec<f32>, AudioError> {
    envelope(samples, window, false)
}

/// Non-overlapping block RMS envelope.
pub fn rms_envelope(
    samples: &[f32],
    window: usize,
) -> Result<Vec<f32>, AudioError> {
    envelope(samples, window, true)
}

/// Onset detection parameters.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OnsetParams {
    /// Transform size.
    pub fft_size: usize,
    /// Hop between frames.
    pub hop: usize,
    /// Minimum normalised flux, in `(0, 1]`.
    pub threshold: f64,
    /// Minimum number of frames between two onsets.
    pub min_gap_frames: usize,
}

impl Default for OnsetParams {
    fn default() -> Self {
        Self {
            fft_size: 512,
            hop: 128,
            threshold: 0.15,
            min_gap_frames: 2,
        }
    }
}

/// A detected onset.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Onset {
    /// Index of the analysis frame.
    pub frame: usize,
    /// Time of the frame start in seconds.
    pub time_s: f64,
    /// Normalised spectral flux at the frame.
    pub strength: f64,
}

/// Detect onsets from positive spectral flux.
pub fn detect_onsets(
    samples: &[f32],
    sample_rate: u32,
    params: &OnsetParams,
) -> Result<Vec<Onset>, AudioError> {
    if !(params.threshold.is_finite()
        && params.threshold > 0.0
        && params.threshold <= 1.0)
    {
        return Err(AudioError::InvalidParameter(format!(
            "onset threshold must be in (0, 1], got {}",
            params.threshold
        )));
    }
    let frames = stft(
        samples,
        sample_rate,
        params.fft_size,
        params.hop,
        Window::Hann,
    )?;
    let mut flux = vec![0.0_f64; frames.len()];
    for index in 1..frames.len() {
        let previous = &frames[index - 1].magnitudes;
        let current = &frames[index].magnitudes;
        let mut sum = 0.0;
        for (a, b) in current.iter().zip(previous) {
            let delta = (1.0 + 1000.0 * a).ln() - (1.0 + 1000.0 * b).ln();
            if delta > 0.0 {
                sum += delta;
            }
        }
        flux[index] = sum;
    }
    let max = flux.iter().fold(0.0_f64, |acc, v| acc.max(*v));
    if max <= 0.0 {
        return Ok(Vec::new());
    }
    let normalised: Vec<f64> = flux.iter().map(|v| v / max).collect();

    let mut onsets = Vec::new();
    let mut last: Option<usize> = None;
    for index in 1..normalised.len() {
        let value = normalised[index];
        if value < params.threshold {
            continue;
        }
        let before = normalised.get(index - 1).copied().unwrap_or(0.0);
        let after = normalised.get(index + 1).copied().unwrap_or(0.0);
        if value < before || value < after {
            continue;
        }
        if let Some(previous) = last
            && index - previous < params.min_gap_frames.max(1)
        {
            continue;
        }
        last = Some(index);
        onsets.push(Onset {
            frame: index,
            time_s: index as f64 * params.hop as f64 / sample_rate as f64,
            strength: value,
        });
    }
    Ok(onsets)
}

/// YIN-lite pitch estimation parameters.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct YinParams {
    /// Lowest fundamental to search for, in hertz.
    pub fmin_hz: f64,
    /// Highest fundamental to search for, in hertz.
    pub fmax_hz: f64,
    /// Cumulative-mean-normalised difference threshold in `(0, 1)`.
    pub threshold: f64,
}

impl Default for YinParams {
    fn default() -> Self {
        Self {
            fmin_hz: 55.0,
            fmax_hz: 1_000.0,
            threshold: 0.1,
        }
    }
}

/// A fundamental frequency estimate.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PitchEstimate {
    /// Estimated fundamental in hertz.
    pub f0_hz: f64,
    /// Estimated period in samples (fractional).
    pub period_samples: f64,
    /// `1 - d'(tau)` of the best lag; closer to one is more periodic.
    pub confidence: f64,
}

/// Estimate the fundamental frequency of a single frame.
///
/// Returns `Ok(None)` when the buffer is too short for the requested range
/// or when no lag falls below `threshold`.
pub fn yin_pitch(
    samples: &[f32],
    sample_rate: u32,
    params: &YinParams,
) -> Result<Option<PitchEstimate>, AudioError> {
    if sample_rate == 0 {
        return Err(AudioError::InvalidSampleRate(0));
    }
    if !(params.fmin_hz.is_finite() && params.fmax_hz.is_finite())
        || params.fmin_hz <= 0.0
        || params.fmax_hz <= params.fmin_hz
    {
        return Err(AudioError::InvalidParameter(format!(
            "need 0 < fmin < fmax, got {} and {}",
            params.fmin_hz, params.fmax_hz
        )));
    }
    if !(params.threshold.is_finite()
        && params.threshold > 0.0
        && params.threshold < 1.0)
    {
        return Err(AudioError::InvalidParameter(format!(
            "yin threshold must be in (0, 1), got {}",
            params.threshold
        )));
    }
    let nyquist = sample_rate as f64 / 2.0;
    if params.fmax_hz >= nyquist {
        return Err(AudioError::InvalidParameter(format!(
            "fmax {} must be below the Nyquist frequency {nyquist}",
            params.fmax_hz
        )));
    }
    let rate = sample_rate as f64;
    let tau_min = (rate / params.fmax_hz).ceil().max(2.0) as usize;
    let tau_max =
        ((rate / params.fmin_hz).floor() as usize).min(samples.len() / 2);
    if tau_max <= tau_min + 2 {
        return Ok(None);
    }
    let window = samples.len() - tau_max;

    let mut difference = vec![0.0_f64; tau_max + 1];
    for (tau, slot) in difference.iter_mut().enumerate() {
        let mut sum = 0.0;
        for j in 0..window {
            let a = samples[j] as f64;
            let b = samples[j + tau] as f64;
            sum += (a - b) * (a - b);
        }
        *slot = sum;
    }

    let mut normalised = vec![1.0_f64; tau_max + 1];
    let mut running = 0.0;
    for tau in 1..=tau_max {
        running += difference[tau];
        normalised[tau] = if running > 0.0 {
            difference[tau] * tau as f64 / running
        } else {
            1.0
        };
    }

    let mut chosen: Option<usize> = None;
    let mut tau = tau_min;
    while tau <= tau_max {
        if normalised[tau] < params.threshold {
            while tau < tau_max && normalised[tau + 1] < normalised[tau] {
                tau += 1;
            }
            chosen = Some(tau);
            break;
        }
        tau += 1;
    }
    let Some(best) = chosen else {
        return Ok(None);
    };

    // Parabolic refinement around the minimum.
    let mut period = best as f64;
    if best >= 1 && best < tau_max {
        let (a, b, c) =
            (normalised[best - 1], normalised[best], normalised[best + 1]);
        let denominator = a - 2.0 * b + c;
        if denominator.abs() > f64::EPSILON {
            period = best as f64 + 0.5 * (a - c) / denominator;
        }
    }
    if period <= 0.0 || !period.is_finite() {
        return Ok(None);
    }
    let confidence = (1.0 - normalised[best]).clamp(0.0, 1.0);
    Ok(Some(PitchEstimate {
        f0_hz: rate / period,
        period_samples: period,
        confidence,
    }))
}

/// One sinusoidal peak in one analysis frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Partial {
    /// Frame index.
    pub frame: usize,
    /// Interpolated bin position.
    pub bin: f64,
    /// Frequency in hertz.
    pub freq_hz: f64,
    /// Estimated sinusoid amplitude.
    pub amplitude: f64,
}

/// A partial followed across consecutive frames.
#[derive(Clone, Debug, PartialEq)]
pub struct PartialTrack {
    /// Stable id, assigned in creation order.
    pub id: usize,
    /// Detections, ordered by frame.
    pub partials: Vec<Partial>,
}

impl PartialTrack {
    /// First frame of the track.
    pub fn first_frame(&self) -> Option<usize> {
        self.partials.first().map(|p| p.frame)
    }

    /// Last frame of the track.
    pub fn last_frame(&self) -> Option<usize> {
        self.partials.last().map(|p| p.frame)
    }

    /// Frequency of the first detection.
    pub fn start_freq_hz(&self) -> Option<f64> {
        self.partials.first().map(|p| p.freq_hz)
    }
}

/// Partial tracking parameters.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TrackParams {
    /// Transform size.
    pub fft_size: usize,
    /// Hop between frames.
    pub hop: usize,
    /// Maximum number of peaks considered per frame.
    pub max_partials: usize,
    /// Minimum sinusoid amplitude of a peak.
    pub min_amplitude: f64,
    /// Maximum frequency drift between frames, in bins.
    pub tolerance_bins: f64,
    /// Maximum number of frames a track may skip.
    pub max_gap_frames: usize,
    /// Tracks shorter than this are discarded.
    pub min_frames: usize,
}

impl Default for TrackParams {
    fn default() -> Self {
        Self {
            fft_size: 1024,
            hop: 256,
            max_partials: 8,
            min_amplitude: 1e-3,
            tolerance_bins: 2.0,
            max_gap_frames: 1,
            min_frames: 3,
        }
    }
}

/// Track sinusoidal partials across the frames of a signal.
pub fn track_partials(
    samples: &[f32],
    sample_rate: u32,
    params: &TrackParams,
) -> Result<Vec<PartialTrack>, AudioError> {
    if params.max_partials == 0 {
        return Err(AudioError::InvalidParameter(
            "max_partials must be at least one".to_string(),
        ));
    }
    if !(params.min_amplitude.is_finite() && params.min_amplitude >= 0.0) {
        return Err(AudioError::InvalidParameter(
            "min_amplitude must be finite and non-negative".to_string(),
        ));
    }
    if !(params.tolerance_bins.is_finite() && params.tolerance_bins > 0.0) {
        return Err(AudioError::InvalidParameter(
            "tolerance_bins must be positive".to_string(),
        ));
    }
    let frames = stft(
        samples,
        sample_rate,
        params.fft_size,
        params.hop,
        Window::Hann,
    )?;
    let normalise = 2.0
        / (Window::Hann.coherent_gain(params.fft_size)
            * params.fft_size as f64);

    let mut finished: Vec<PartialTrack> = Vec::new();
    let mut open: Vec<PartialTrack> = Vec::new();
    let mut next_id = 0usize;

    for (frame_index, frame) in frames.iter().enumerate() {
        // Peak picking: local maxima above the amplitude floor.
        let mut peaks: Vec<Partial> = Vec::new();
        for bin in 1..frame.magnitudes.len().saturating_sub(1) {
            let value = frame.magnitudes[bin];
            if value < params.min_amplitude {
                continue;
            }
            if value < frame.magnitudes[bin - 1]
                || value <= frame.magnitudes[bin + 1]
            {
                continue;
            }
            let (a, b, c) =
                (frame.magnitudes[bin - 1], value, frame.magnitudes[bin + 1]);
            let denominator = a - 2.0 * b + c;
            let offset = if denominator.abs() > f64::EPSILON {
                0.5 * (a - c) / denominator
            } else {
                0.0
            };
            let position = bin as f64 + offset.clamp(-0.5, 0.5);
            peaks.push(Partial {
                frame: frame_index,
                bin: position,
                freq_hz: position * frame.bin_hz,
                amplitude: value * normalise,
            });
        }
        peaks.sort_by(|a, b| {
            b.amplitude
                .total_cmp(&a.amplitude)
                .then(a.bin.total_cmp(&b.bin))
        });
        peaks.truncate(params.max_partials);

        let mut taken = vec![false; open.len()];
        let mut next_open: Vec<PartialTrack> = Vec::new();
        for peak in peaks {
            let mut best: Option<usize> = None;
            let mut best_distance = f64::INFINITY;
            for (index, track) in open.iter().enumerate() {
                if taken[index] {
                    continue;
                }
                let Some(last) = track.partials.last() else {
                    continue;
                };
                if frame_index - last.frame > params.max_gap_frames + 1 {
                    continue;
                }
                let distance = (peak.bin - last.bin).abs();
                if distance <= params.tolerance_bins && distance < best_distance
                {
                    best = Some(index);
                    best_distance = distance;
                }
            }
            match best {
                Some(index) => {
                    taken[index] = true;
                    let mut track = open[index].clone();
                    track.partials.push(peak);
                    next_open.push(track);
                }
                None => {
                    next_open.push(PartialTrack {
                        id: next_id,
                        partials: vec![peak],
                    });
                    next_id += 1;
                }
            }
        }
        // Tracks that were not extended this frame either stay open (still
        // inside the gap allowance) or retire.
        for (index, track) in open.iter().enumerate() {
            if taken[index] {
                continue;
            }
            let Some(last) = track.partials.last() else {
                continue;
            };
            if frame_index - last.frame <= params.max_gap_frames {
                next_open.push(track.clone());
            } else {
                finished.push(track.clone());
            }
        }
        open = next_open;
    }
    finished.extend(open);
    finished.retain(|track| track.partials.len() >= params.min_frames.max(1));
    finished.sort_by_key(|track| track.id);
    Ok(finished)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::buffer::SILENCE_DB;

    fn sine(freq: f64, rate: u32, frames: usize, amplitude: f32) -> Vec<f32> {
        (0..frames)
            .map(|i| {
                (2.0 * PI * freq * i as f64 / rate as f64).sin() as f32
                    * amplitude
            })
            .collect()
    }

    #[test]
    fn fft_matches_naive_transform() {
        let n = 16;
        let signal: Vec<f64> =
            (0..n).map(|i| ((i as f64) * 0.7).sin()).collect();
        let mut re = signal.clone();
        let mut im = vec![0.0; n];
        fft_in_place(&mut re, &mut im).expect("valid");
        for k in 0..n {
            let mut sum_r = 0.0;
            let mut sum_i = 0.0;
            for (t, value) in signal.iter().enumerate() {
                let angle = -2.0 * PI * k as f64 * t as f64 / n as f64;
                sum_r += value * angle.cos();
                sum_i += value * angle.sin();
            }
            assert!((re[k] - sum_r).abs() < 1e-9, "re bin {k}");
            assert!((im[k] - sum_i).abs() < 1e-9, "im bin {k}");
        }
    }

    #[test]
    fn fft_round_trips_and_rejects_bad_shapes() {
        let mut re = vec![1.0, 2.0, 3.0, 4.0];
        let mut im = vec![0.0; 4];
        fft_in_place(&mut re, &mut im).expect("valid");
        ifft_in_place(&mut re, &mut im).expect("valid");
        for (index, value) in re.iter().enumerate() {
            assert!((value - (index as f64 + 1.0)).abs() < 1e-12);
        }
        assert!(fft_in_place(&mut [0.0; 3], &mut [0.0; 3]).is_err());
        assert!(fft_in_place(&mut [], &mut []).is_err());
    }

    #[test]
    fn spectrum_finds_a_tone() {
        let rate = 8_000;
        let samples = sine(1_000.0, rate, 1_024, 0.5);
        let spec =
            spectrum(&samples, rate, 1_024, Window::Hann).expect("computes");
        assert!((spec.bin_hz - rate as f64 / 1_024.0).abs() < 1e-9);
        let peak = spec.peak_bin().expect("has a peak");
        assert_eq!(peak, 128, "1000 Hz sits in bin 128");
        assert!(spec.magnitude_at(1_000.0) > 100.0);
        assert_eq!(spec.bin_count(), 513);
    }

    #[test]
    fn spectrum_rejects_bad_sizes() {
        assert!(spectrum(&[0.0], 8_000, 0, Window::Hann).is_err());
        assert!(spectrum(&[0.0], 8_000, 3, Window::Hann).is_err());
        assert!(spectrum(&[0.0], 0, 8, Window::Hann).is_err());
        assert!(stft(&[0.0; 8], 8_000, 8, 0, Window::Hann).is_err());
    }

    #[test]
    fn metering_and_envelopes() {
        let samples = vec![1.0_f32, -1.0, 0.0, 0.0];
        let m = meter(&samples);
        assert!((m.peak - 1.0).abs() < 1e-12);
        assert!((m.rms - core::f64::consts::FRAC_1_SQRT_2).abs() < 1e-6);
        assert!((m.peak_db - 0.0).abs() < 1e-9);
        assert!(m.crest_db > 2.9 && m.crest_db < 3.1);
        assert_eq!(meter(&[]).peak_db, SILENCE_DB);

        let peaks = peak_envelope(&samples, 2).expect("valid");
        assert_eq!(peaks, vec![1.0, 0.0]);
        let rms = rms_envelope(&samples, 2).expect("valid");
        assert!((rms[0] - 1.0).abs() < 1e-6);
        assert!(peak_envelope(&samples, 0).is_err());
    }

    #[test]
    fn onset_detection_finds_two_bursts() {
        let rate = 8_000;
        let mut samples = vec![0.0_f32; 8_192];
        for (start, amplitude) in [(1_000usize, 0.8_f32), (5_000, 0.6)] {
            for sample in samples.iter_mut().skip(start).take(400) {
                *sample = amplitude;
            }
        }
        let params = OnsetParams {
            fft_size: 256,
            hop: 64,
            threshold: 0.1,
            min_gap_frames: 4,
        };
        let onsets = detect_onsets(&samples, rate, &params).expect("detects");
        assert!(onsets.len() >= 2, "found {onsets:?}");
        let first = onsets.first().expect("has onsets");
        assert!((first.time_s - 0.125).abs() < 0.03, "{first:?}");
        assert!(onsets.iter().all(|o| o.strength >= 0.1));
        // A silent signal has no onsets.
        let silent = vec![0.0_f32; 2_048];
        assert!(
            detect_onsets(&silent, rate, &params)
                .expect("detects")
                .is_empty()
        );
    }

    #[test]
    fn onset_detection_rejects_bad_threshold() {
        let params = OnsetParams {
            threshold: 0.0,
            ..OnsetParams::default()
        };
        assert!(detect_onsets(&[0.0; 16], 8_000, &params).is_err());
    }

    #[test]
    fn yin_estimates_a_known_pitch() {
        let rate = 8_000;
        let samples = sine(220.0, rate, 2_048, 0.5);
        let params = YinParams {
            fmin_hz: 60.0,
            fmax_hz: 900.0,
            threshold: 0.15,
        };
        let estimate = yin_pitch(&samples, rate, &params)
            .expect("valid")
            .expect("has a pitch");
        assert!(
            (estimate.f0_hz - 220.0).abs() < 2.0,
            "got {}",
            estimate.f0_hz
        );
        assert!(estimate.confidence > 0.8);
    }

    #[test]
    fn yin_handles_degenerate_input() {
        let rate = 8_000;
        let params = YinParams::default();
        assert!(
            yin_pitch(&[0.0; 8], rate, &params)
                .expect("valid")
                .is_none()
        );
        let noise: Vec<f32> = (0..2_048u32)
            .map(|i| {
                let x = i.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                (x >> 8) as f32 / 8_388_608.0 - 1.0
            })
            .collect();
        assert!(yin_pitch(&noise, rate, &params).expect("valid").is_none());
        let bad = YinParams {
            fmin_hz: 0.0,
            ..YinParams::default()
        };
        assert!(yin_pitch(&[0.0; 64], rate, &bad).is_err());
        let bad = YinParams {
            fmax_hz: 10_000.0,
            ..YinParams::default()
        };
        assert!(yin_pitch(&[0.0; 64], rate, &bad).is_err());
    }

    #[test]
    fn partial_tracking_follows_a_harmonic_tone() {
        let rate = 8_000;
        let frames = 4_096;
        let mut samples = sine(200.0, rate, frames, 0.5);
        let third = sine(600.0, rate, frames, 0.2);
        for (slot, extra) in samples.iter_mut().zip(third) {
            *slot += extra;
        }
        let params = TrackParams {
            fft_size: 1_024,
            hop: 512,
            max_partials: 4,
            min_amplitude: 0.02,
            tolerance_bins: 2.0,
            max_gap_frames: 0,
            min_frames: 3,
        };
        let tracks = track_partials(&samples, rate, &params).expect("tracks");
        assert!(tracks.len() >= 2, "got {tracks:?}");
        let fundamental = tracks
            .iter()
            .find(|track| {
                track
                    .start_freq_hz()
                    .is_some_and(|f| (f - 200.0).abs() < 10.0)
            })
            .expect("fundamental track");
        assert!(fundamental.partials.len() >= 3);
        assert_eq!(
            fundamental.first_frame(),
            fundamental.partials.first().map(|p| p.frame)
        );
        let ids: Vec<usize> = tracks.iter().map(|t| t.id).collect();
        let mut sorted = ids.clone();
        sorted.sort_unstable();
        assert_eq!(ids, sorted, "tracks are ordered by id");
    }

    #[test]
    fn partial_tracking_rejects_bad_parameters() {
        let params = TrackParams {
            max_partials: 0,
            ..TrackParams::default()
        };
        assert!(track_partials(&[0.0; 16], 8_000, &params).is_err());
        let params = TrackParams {
            tolerance_bins: 0.0,
            ..TrackParams::default()
        };
        assert!(track_partials(&[0.0; 16], 8_000, &params).is_err());
    }

    #[test]
    fn window_coefficients_are_symmetric() {
        for window in [
            Window::Rectangular,
            Window::Hann,
            Window::Hamming,
            Window::Blackman,
        ] {
            for index in 0..16 {
                let mirror = 15 - index;
                let a = window.coefficient(index, 16);
                let b = window.coefficient(mirror, 16);
                assert!((a - b).abs() < 1e-12, "{window:?} at {index}");
            }
            assert!(window.coherent_gain(16) > 0.0);
        }
        assert_eq!(Window::Hann.coefficient(0, 1), 1.0);
    }
}
