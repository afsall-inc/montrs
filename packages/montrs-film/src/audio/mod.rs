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

//! Audio: mix graph, ducking, reverb, WAV/RF64 I/O, analysis, sampler and BS.1770 mastering.
//!
//! Every operation is a pure, deterministic function of the sample buffers and
//! parameters it is given. No wall clock, no unseeded randomness and no
//! threads are involved.

pub mod analysis;
pub mod buffer;
pub mod error;
pub mod mix;
pub mod reverb;
pub mod wav;

pub use analysis::{
    LevelMeter, Onset, OnsetParams, Partial, PartialTrack, PitchEstimate,
    Spectrum, TrackParams, Window, YinParams, detect_onsets, fft_in_place,
    ifft_in_place, meter, peak_envelope, rms_envelope, spectrum, stft,
    track_partials, yin_pitch,
};
pub use buffer::{
    AudioBuffer, MAX_CHANNELS, MAX_SAMPLE_RATE, SILENCE_DB, db_to_linear,
    linear_to_db,
};
pub use error::AudioError;
pub use mix::{
    ActiveLeveler, Bounce, Bus, BusKind, Ducker, MixGraph, MixNode, active_rms,
};
pub use reverb::{
    ConvolutionReverb, FDN_LINES, FdnParams, FdnReverb, IrParams,
    MAX_IR_SECONDS, Reverb, convolve, synthetic_impulse_response,
};
pub use wav::{
    PcmFormat, WavInfo, WavSpec, probe_wav, read_wav, write_rf64, write_wav,
};
