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

//! Mix graph: three-bus bounce with gain, pan, sends, sidechain ducking and
//! active-RMS levelling.
//!
//! The graph is deterministic by construction: nodes are stored in insertion
//! order, buses are always processed in [`BusKind::ALL`] order and the bounce
//! is a pure function of the graph plus the buffers it holds. No hash maps
//! and no threads are involved.

use crate::audio::{
    buffer::{AudioBuffer, db_to_linear, linear_to_db},
    error::AudioError,
    reverb::Reverb,
};
use std::f64::consts::FRAC_PI_4;

/// The three buses of a film mix.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BusKind {
    /// Dialogue and voice-over.
    Dialogue,
    /// Score and music.
    Music,
    /// Sound effects and foley.
    Effects,
}

impl BusKind {
    /// Every bus, in processing order.
    pub const ALL: [BusKind; 3] =
        [BusKind::Dialogue, BusKind::Music, BusKind::Effects];

    /// Index of the bus in [`BusKind::ALL`].
    pub fn index(self) -> usize {
        match self {
            BusKind::Dialogue => 0,
            BusKind::Music => 1,
            BusKind::Effects => 2,
        }
    }

    /// Lower case name of the bus.
    pub fn name(self) -> &'static str {
        match self {
            BusKind::Dialogue => "dialogue",
            BusKind::Music => "music",
            BusKind::Effects => "effects",
        }
    }

    /// Bus for an index, or `None` when out of range.
    pub fn from_index(index: usize) -> Option<Self> {
        BusKind::ALL.get(index).copied()
    }
}

/// RMS of the blocks of `samples` whose level is above `gate_db`.
///
/// The signal is split into non-overlapping blocks of 20 ms; a block is
/// "active" when its RMS exceeds the gate. Returns `None` when no block is
/// active.
pub fn active_rms(
    samples: &[f32],
    sample_rate: u32,
    gate_db: f64,
) -> Option<f64> {
    if samples.is_empty() || sample_rate == 0 {
        return None;
    }
    let block = (sample_rate / 50).max(1) as usize;
    let gate = db_to_linear(gate_db);
    let mut sum = 0.0_f64;
    let mut count = 0usize;
    for chunk in samples.chunks(block) {
        let mean_square: f64 = chunk
            .iter()
            .map(|v| {
                let v = *v as f64;
                v * v
            })
            .sum::<f64>()
            / chunk.len() as f64;
        if mean_square.sqrt() > gate {
            sum += mean_square;
            count += 1;
        }
    }
    if count == 0 {
        None
    } else {
        Some((sum / count as f64).sqrt())
    }
}

/// Static leveller driven by the active RMS of a signal.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ActiveLeveler {
    target_db: f64,
    gate_db: f64,
    max_gain_db: f64,
}

impl ActiveLeveler {
    /// Build a leveller.
    ///
    /// `target_db` is the RMS the active material should reach, `gate_db`
    /// the level below which a block counts as silence and `max_gain_db`
    /// bounds the correction in either direction.
    pub fn new(
        target_db: f64,
        gate_db: f64,
        max_gain_db: f64,
    ) -> Result<Self, AudioError> {
        if !(target_db.is_finite()
            && gate_db.is_finite()
            && max_gain_db.is_finite())
        {
            return Err(AudioError::InvalidParameter(
                "leveller parameters must be finite".to_string(),
            ));
        }
        if max_gain_db < 0.0 {
            return Err(AudioError::InvalidParameter(format!(
                "max_gain_db must be non-negative, got {max_gain_db}"
            )));
        }
        Ok(Self {
            target_db,
            gate_db,
            max_gain_db,
        })
    }

    /// Target active RMS in dBFS.
    pub fn target_db(&self) -> f64 {
        self.target_db
    }

    /// Gate level in dBFS.
    pub fn gate_db(&self) -> f64 {
        self.gate_db
    }

    /// Maximum correction in decibels.
    pub fn max_gain_db(&self) -> f64 {
        self.max_gain_db
    }

    /// Gain in decibels that would bring the active RMS of `samples` to the
    /// target. Returns `0.0` when nothing is active.
    pub fn gain_db(&self, samples: &[f32], sample_rate: u32) -> f64 {
        match active_rms(samples, sample_rate, self.gate_db) {
            Some(rms) => {
                let current = linear_to_db(rms);
                (self.target_db - current)
                    .clamp(-self.max_gain_db, self.max_gain_db)
            }
            None => 0.0,
        }
    }

    /// Linear gain for `samples`.
    pub fn gain(&self, samples: &[f32], sample_rate: u32) -> f64 {
        db_to_linear(self.gain_db(samples, sample_rate))
    }
}

/// Sidechain ducking rule.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ducker {
    /// Node id whose envelope drives the gain reduction.
    pub key: usize,
    /// Bus the reduction is applied to.
    pub target: BusKind,
    /// Envelope level above which reduction starts, in dBFS.
    pub threshold_db: f64,
    /// Compression ratio above the threshold; must be greater than one.
    pub ratio: f64,
    /// Attack time in milliseconds.
    pub attack_ms: f64,
    /// Release time in milliseconds.
    pub release_ms: f64,
    /// Maximum gain reduction in decibels.
    pub range_db: f64,
}

impl Ducker {
    /// Build and validate a ducking rule.
    pub fn new(
        key: usize,
        target: BusKind,
        threshold_db: f64,
        ratio: f64,
        attack_ms: f64,
        release_ms: f64,
        range_db: f64,
    ) -> Result<Self, AudioError> {
        let ducker = Self {
            key,
            target,
            threshold_db,
            ratio,
            attack_ms,
            release_ms,
            range_db,
        };
        ducker.validate()?;
        Ok(ducker)
    }

    /// Validate the rule.
    pub fn validate(&self) -> Result<(), AudioError> {
        let finite = self.threshold_db.is_finite()
            && self.ratio.is_finite()
            && self.attack_ms.is_finite()
            && self.release_ms.is_finite()
            && self.range_db.is_finite();
        if !finite {
            return Err(AudioError::InvalidParameter(
                "ducker parameters must be finite".to_string(),
            ));
        }
        if self.ratio <= 1.0 {
            return Err(AudioError::InvalidParameter(format!(
                "ducker ratio must be greater than one, got {}",
                self.ratio
            )));
        }
        if self.attack_ms < 0.0 || self.release_ms < 0.0 {
            return Err(AudioError::InvalidParameter(
                "ducker attack and release must be non-negative".to_string(),
            ));
        }
        if self.range_db < 0.0 {
            return Err(AudioError::InvalidParameter(
                "ducker range must be non-negative".to_string(),
            ));
        }
        Ok(())
    }
}

/// One source in the mix graph.
#[derive(Clone, Debug, PartialEq)]
pub struct MixNode {
    name: String,
    buffer: AudioBuffer,
    bus: BusKind,
    gain: f64,
    pan: f64,
    reverb_send: f64,
    muted: bool,
    leveler: Option<ActiveLeveler>,
}

impl MixNode {
    /// Node name.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Source buffer.
    pub fn buffer(&self) -> &AudioBuffer {
        &self.buffer
    }

    /// Bus this node feeds.
    pub fn bus(&self) -> BusKind {
        self.bus
    }

    /// Linear gain.
    pub fn gain(&self) -> f64 {
        self.gain
    }

    /// Pan position in `[-1, 1]`.
    pub fn pan(&self) -> f64 {
        self.pan
    }

    /// Reverb send amount in `[0, 1]`.
    pub fn reverb_send(&self) -> f64 {
        self.reverb_send
    }

    /// `true` when the node is excluded from the bounce.
    pub fn is_muted(&self) -> bool {
        self.muted
    }

    /// Active-RMS leveller, if any.
    pub fn leveler(&self) -> Option<ActiveLeveler> {
        self.leveler
    }
}

/// A mix bus.
#[derive(Clone, Debug, PartialEq)]
pub struct Bus {
    kind: BusKind,
    gain: f64,
    reverb_send: f64,
    muted: bool,
    leveler: Option<ActiveLeveler>,
}

impl Bus {
    /// Which bus this is.
    pub fn kind(&self) -> BusKind {
        self.kind
    }

    /// Linear gain.
    pub fn gain(&self) -> f64 {
        self.gain
    }

    /// Reverb send amount in `[0, 1]`.
    pub fn reverb_send(&self) -> f64 {
        self.reverb_send
    }

    /// `true` when the bus is excluded from the bounce.
    pub fn is_muted(&self) -> bool {
        self.muted
    }

    /// Active-RMS leveller, if any.
    pub fn leveler(&self) -> Option<ActiveLeveler> {
        self.leveler
    }
}

/// The result of a bounce.
#[derive(Clone, Debug, PartialEq)]
pub struct Bounce {
    sample_rate: u32,
    frames: usize,
    master: AudioBuffer,
    stems: Vec<AudioBuffer>,
}

impl Bounce {
    /// Sample rate of every produced buffer.
    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    /// Frame count of every produced buffer.
    pub fn frames(&self) -> usize {
        self.frames
    }

    /// The full mix, including the reverb return.
    pub fn master(&self) -> &AudioBuffer {
        &self.master
    }

    /// The pre-reverb bus output for `kind`.
    pub fn stem(&self, kind: BusKind) -> Option<&AudioBuffer> {
        self.stems.get(kind.index())
    }

    /// All stems, in [`BusKind::ALL`] order.
    pub fn stems(&self) -> &[AudioBuffer] {
        &self.stems
    }
}

#[derive(Clone, Debug, Default)]
struct StereoAccumulator {
    left: Vec<f64>,
    right: Vec<f64>,
}

impl StereoAccumulator {
    fn new(frames: usize) -> Self {
        Self {
            left: vec![0.0; frames],
            right: vec![0.0; frames],
        }
    }
}

fn pan_gains(pan: f64) -> (f64, f64) {
    let theta = (pan.clamp(-1.0, 1.0) + 1.0) * FRAC_PI_4;
    (theta.cos(), theta.sin())
}

fn time_coefficient(milliseconds: f64, sample_rate: u32) -> f64 {
    if milliseconds <= 0.0 {
        return 1.0;
    }
    let samples = milliseconds / 1000.0 * sample_rate as f64;
    if samples <= 0.0 || !samples.is_finite() {
        return 1.0;
    }
    1.0 - (-1.0 / samples).exp()
}

/// A deterministic three-bus mix graph.
#[derive(Clone, Debug)]
pub struct MixGraph {
    sample_rate: u32,
    frames: usize,
    nodes: Vec<MixNode>,
    buses: [Bus; 3],
    duckers: Vec<Ducker>,
    reverb: Option<Reverb>,
    reverb_return: f64,
    master_gain: f64,
}

impl MixGraph {
    /// Build an empty graph that bounces exactly `frames` frames.
    pub fn new(sample_rate: u32, frames: usize) -> Result<Self, AudioError> {
        if sample_rate == 0 {
            return Err(AudioError::InvalidSampleRate(0));
        }
        let buses = BusKind::ALL.map(|kind| Bus {
            kind,
            gain: 1.0,
            reverb_send: 0.0,
            muted: false,
            leveler: None,
        });
        Ok(Self {
            sample_rate,
            frames,
            nodes: Vec::new(),
            buses,
            duckers: Vec::new(),
            reverb: None,
            reverb_return: 1.0,
            master_gain: 1.0,
        })
    }

    /// Sample rate of the graph.
    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    /// Frame count every node buffer must have.
    pub fn frames(&self) -> usize {
        self.frames
    }

    /// Number of nodes.
    pub fn node_count(&self) -> usize {
        self.nodes.len()
    }

    /// Node by id.
    pub fn node(&self, id: usize) -> Option<&MixNode> {
        self.nodes.get(id)
    }

    /// Bus by kind.
    pub fn bus(&self, kind: BusKind) -> &Bus {
        &self.buses[kind.index()]
    }

    /// Ducking rules, in insertion order.
    pub fn duckers(&self) -> &[Ducker] {
        &self.duckers
    }

    /// Reverb on the send bus, if any.
    pub fn reverb(&self) -> Option<&Reverb> {
        self.reverb.as_ref()
    }

    /// Level of the reverb return.
    pub fn reverb_return(&self) -> f64 {
        self.reverb_return
    }

    /// Master gain applied to the summed mix.
    pub fn master_gain(&self) -> f64 {
        self.master_gain
    }

    /// Add a source node, returning its id.
    ///
    /// The buffer must match the graph sample rate and frame count and have
    /// one or two channels.
    pub fn add_node(
        &mut self,
        name: &str,
        buffer: AudioBuffer,
        bus: BusKind,
    ) -> Result<usize, AudioError> {
        if buffer.sample_rate() != self.sample_rate {
            return Err(AudioError::ShapeMismatch {
                expected: format!("{} Hz", self.sample_rate),
                got: format!("{} Hz", buffer.sample_rate()),
            });
        }
        if buffer.frames() != self.frames {
            return Err(AudioError::ShapeMismatch {
                expected: format!("{} frames", self.frames),
                got: format!("{} frames", buffer.frames()),
            });
        }
        if buffer.channel_count() == 0 || buffer.channel_count() > 2 {
            return Err(AudioError::InvalidChannelCount(
                buffer.channel_count(),
            ));
        }
        self.nodes.push(MixNode {
            name: name.to_string(),
            buffer,
            bus,
            gain: 1.0,
            pan: 0.0,
            reverb_send: 0.0,
            muted: false,
            leveler: None,
        });
        Ok(self.nodes.len() - 1)
    }

    fn node_mut(&mut self, id: usize) -> Result<&mut MixNode, AudioError> {
        self.nodes.get_mut(id).ok_or(AudioError::UnknownNode(id))
    }

    fn bus_mut(&mut self, kind: BusKind) -> &mut Bus {
        &mut self.buses[kind.index()]
    }

    /// Set the linear gain of a node.
    pub fn set_gain(&mut self, id: usize, gain: f64) -> Result<(), AudioError> {
        if !(gain.is_finite() && gain >= 0.0) {
            return Err(AudioError::InvalidParameter(format!(
                "gain must be finite and non-negative, got {gain}"
            )));
        }
        self.node_mut(id)?.gain = gain;
        Ok(())
    }

    /// Set the pan position of a node, in `[-1, 1]`.
    pub fn set_pan(&mut self, id: usize, pan: f64) -> Result<(), AudioError> {
        if !(pan.is_finite() && (-1.0..=1.0).contains(&pan)) {
            return Err(AudioError::InvalidParameter(format!(
                "pan must be in [-1, 1], got {pan}"
            )));
        }
        self.node_mut(id)?.pan = pan;
        Ok(())
    }

    /// Route a node to a different bus.
    pub fn set_bus(
        &mut self,
        id: usize,
        bus: BusKind,
    ) -> Result<(), AudioError> {
        self.node_mut(id)?.bus = bus;
        Ok(())
    }

    /// Set the reverb send of a node, in `[0, 1]`.
    pub fn set_reverb_send(
        &mut self,
        id: usize,
        amount: f64,
    ) -> Result<(), AudioError> {
        if !(amount.is_finite() && (0.0..=1.0).contains(&amount)) {
            return Err(AudioError::InvalidParameter(format!(
                "reverb send must be in [0, 1], got {amount}"
            )));
        }
        self.node_mut(id)?.reverb_send = amount;
        Ok(())
    }

    /// Mute or unmute a node.
    pub fn set_muted(
        &mut self,
        id: usize,
        muted: bool,
    ) -> Result<(), AudioError> {
        self.node_mut(id)?.muted = muted;
        Ok(())
    }

    /// Attach or clear the leveller of a node.
    pub fn set_node_leveler(
        &mut self,
        id: usize,
        leveler: Option<ActiveLeveler>,
    ) -> Result<(), AudioError> {
        self.node_mut(id)?.leveler = leveler;
        Ok(())
    }

    /// Set the linear gain of a bus.
    pub fn set_bus_gain(
        &mut self,
        kind: BusKind,
        gain: f64,
    ) -> Result<(), AudioError> {
        if !(gain.is_finite() && gain >= 0.0) {
            return Err(AudioError::InvalidParameter(format!(
                "bus gain must be finite and non-negative, got {gain}"
            )));
        }
        self.bus_mut(kind).gain = gain;
        Ok(())
    }

    /// Set the reverb send of a bus, in `[0, 1]`.
    pub fn set_bus_reverb_send(
        &mut self,
        kind: BusKind,
        amount: f64,
    ) -> Result<(), AudioError> {
        if !(amount.is_finite() && (0.0..=1.0).contains(&amount)) {
            return Err(AudioError::InvalidParameter(format!(
                "bus reverb send must be in [0, 1], got {amount}"
            )));
        }
        self.bus_mut(kind).reverb_send = amount;
        Ok(())
    }

    /// Mute or unmute a bus.
    pub fn set_bus_muted(&mut self, kind: BusKind, muted: bool) {
        self.bus_mut(kind).muted = muted;
    }

    /// Attach or clear the leveller of a bus.
    pub fn set_bus_leveler(
        &mut self,
        kind: BusKind,
        leveler: Option<ActiveLeveler>,
    ) {
        self.bus_mut(kind).leveler = leveler;
    }

    /// Add a sidechain ducking rule.
    pub fn add_ducking(&mut self, ducker: Ducker) -> Result<(), AudioError> {
        ducker.validate()?;
        self.duckers.push(ducker);
        Ok(())
    }

    /// Remove every ducking rule.
    pub fn clear_ducking(&mut self) {
        self.duckers.clear();
    }

    /// Install or remove the reverb on the send bus.
    pub fn set_reverb(&mut self, reverb: Option<Reverb>) {
        self.reverb = reverb;
    }

    /// Set the level of the reverb return.
    pub fn set_reverb_return(&mut self, amount: f64) -> Result<(), AudioError> {
        if !(amount.is_finite() && amount >= 0.0) {
            return Err(AudioError::InvalidParameter(format!(
                "reverb return must be finite and non-negative, got {amount}"
            )));
        }
        self.reverb_return = amount;
        Ok(())
    }

    /// Set the master gain.
    pub fn set_master_gain(&mut self, gain: f64) -> Result<(), AudioError> {
        if !(gain.is_finite() && gain >= 0.0) {
            return Err(AudioError::InvalidParameter(format!(
                "master gain must be finite and non-negative, got {gain}"
            )));
        }
        self.master_gain = gain;
        Ok(())
    }

    fn duck_curve(&self, ducker: &Ducker) -> Result<Vec<f64>, AudioError> {
        let node = self
            .nodes
            .get(ducker.key)
            .ok_or(AudioError::UnknownNode(ducker.key))?;
        let mono = node.buffer.mono_mixdown();
        let attack = time_coefficient(ducker.attack_ms, self.sample_rate);
        let release = time_coefficient(ducker.release_ms, self.sample_rate);
        let mut envelope = 0.0_f64;
        let mut gains = Vec::with_capacity(self.frames);
        for frame in 0..self.frames {
            let level = mono.get(frame).copied().unwrap_or(0.0).abs() as f64;
            let coefficient = if level > envelope { attack } else { release };
            envelope += (level - envelope) * coefficient;
            let over = linear_to_db(envelope) - ducker.threshold_db;
            let reduction = if over > 0.0 {
                (over * (1.0 - 1.0 / ducker.ratio)).min(ducker.range_db)
            } else {
                0.0
            };
            gains.push(db_to_linear(-reduction));
        }
        Ok(gains)
    }

    /// Render the graph.
    ///
    /// Stems are the post-fader bus outputs before the reverb return; the
    /// master is the sum of the stems plus the reverb return, scaled by the
    /// master gain. Nothing is clipped: a mix that exceeds full scale is
    /// reported as such by the mastering tools.
    pub fn bounce(&self) -> Result<Bounce, AudioError> {
        for ducker in &self.duckers {
            ducker.validate()?;
        }
        let mut dry = [
            StereoAccumulator::default(),
            StereoAccumulator::default(),
            StereoAccumulator::default(),
        ];
        let mut sends = [
            StereoAccumulator::default(),
            StereoAccumulator::default(),
            StereoAccumulator::default(),
        ];
        for bus in 0..3 {
            dry[bus] = StereoAccumulator::new(self.frames);
            sends[bus] = StereoAccumulator::new(self.frames);
        }

        for node in &self.nodes {
            if node.muted {
                continue;
            }
            let leveler_gain = node.leveler.map_or(1.0, |leveler| {
                leveler.gain(&node.buffer.mono_mixdown(), self.sample_rate)
            });
            let gain = node.gain * leveler_gain;
            let (pan_left, pan_right) = pan_gains(node.pan);
            let index = node.bus.index();
            let channels = node.buffer.channel_count();
            for frame in 0..self.frames {
                let (left, right) = if channels == 1 {
                    let value =
                        node.buffer.channel(0).unwrap_or(&[])[frame] as f64;
                    (value * pan_left, value * pan_right)
                } else {
                    let l = node.buffer.channel(0).unwrap_or(&[])[frame] as f64;
                    let r = node.buffer.channel(1).unwrap_or(&[])[frame] as f64;
                    (
                        l * (pan_left * std::f64::consts::SQRT_2).min(1.0),
                        r * (pan_right * std::f64::consts::SQRT_2).min(1.0),
                    )
                };
                let left = left * gain;
                let right = right * gain;
                dry[index].left[frame] += left;
                dry[index].right[frame] += right;
                if node.reverb_send > 0.0 {
                    sends[index].left[frame] += left * node.reverb_send;
                    sends[index].right[frame] += right * node.reverb_send;
                }
            }
        }

        let mut master = StereoAccumulator::new(self.frames);
        let mut send_bus = StereoAccumulator::new(self.frames);
        let mut stems = Vec::with_capacity(3);

        for kind in BusKind::ALL {
            let bus = &self.buses[kind.index()];
            let index = kind.index();
            let mut curves: Vec<Vec<f64>> = Vec::new();
            for ducker in &self.duckers {
                if ducker.target == kind {
                    curves.push(self.duck_curve(ducker)?);
                }
            }
            let leveler_gain = bus.leveler.map_or(1.0, |leveler| {
                let mono: Vec<f32> = (0..self.frames)
                    .map(|frame| {
                        ((dry[index].left[frame] + dry[index].right[frame])
                            * 0.5) as f32
                    })
                    .collect();
                leveler.gain(&mono, self.sample_rate)
            });
            let bus_gain = if bus.muted { 0.0 } else { bus.gain };
            let total = bus_gain * leveler_gain;

            let mut stem_left = vec![0.0_f64; self.frames];
            let mut stem_right = vec![0.0_f64; self.frames];
            for frame in 0..self.frames {
                let mut duck = 1.0;
                for curve in &curves {
                    duck *= curve[frame];
                }
                let factor = total * duck;
                stem_left[frame] = dry[index].left[frame] * factor;
                stem_right[frame] = dry[index].right[frame] * factor;
                master.left[frame] += stem_left[frame];
                master.right[frame] += stem_right[frame];
                let send_gain = factor * bus.reverb_send;
                send_bus.left[frame] += sends[index].left[frame] * factor
                    + stem_left[frame] * bus.reverb_send;
                send_bus.right[frame] += sends[index].right[frame] * factor
                    + stem_right[frame] * bus.reverb_send;
                let _ = send_gain;
            }
            stems.push(AudioBuffer::stereo(
                self.sample_rate,
                stem_left.iter().map(|v| *v as f32).collect(),
                stem_right.iter().map(|v| *v as f32).collect(),
            )?);
        }

        if let Some(reverb) = &self.reverb {
            let input = AudioBuffer::stereo(
                self.sample_rate,
                send_bus.left.iter().map(|v| *v as f32).collect(),
                send_bus.right.iter().map(|v| *v as f32).collect(),
            )?;
            let wet = reverb.process(&input)?;
            for frame in 0..self.frames {
                master.left[frame] += wet.channel(0).unwrap_or(&[])[frame]
                    as f64
                    * self.reverb_return;
                master.right[frame] += wet.channel(1).unwrap_or(&[])[frame]
                    as f64
                    * self.reverb_return;
            }
        }

        let master_buffer = AudioBuffer::stereo(
            self.sample_rate,
            master
                .left
                .iter()
                .map(|v| (*v * self.master_gain) as f32)
                .collect(),
            master
                .right
                .iter()
                .map(|v| (*v * self.master_gain) as f32)
                .collect(),
        )?;

        Ok(Bounce {
            sample_rate: self.sample_rate,
            frames: self.frames,
            master: master_buffer,
            stems,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::reverb::{FdnParams, FdnReverb};

    fn constant(frames: usize, value: f32) -> AudioBuffer {
        AudioBuffer::mono(8_000, vec![value; frames]).expect("valid")
    }

    #[test]
    fn bus_kinds_round_trip() {
        for kind in BusKind::ALL {
            assert_eq!(BusKind::from_index(kind.index()), Some(kind));
            assert!(!kind.name().is_empty());
        }
        assert_eq!(BusKind::from_index(3), None);
    }

    #[test]
    fn node_validation() {
        let mut graph = MixGraph::new(8_000, 64).expect("valid");
        let wrong_rate =
            AudioBuffer::mono(16_000, vec![0.0; 64]).expect("valid");
        assert!(graph.add_node("bad", wrong_rate, BusKind::Music).is_err());
        let wrong_length =
            AudioBuffer::mono(8_000, vec![0.0; 32]).expect("valid");
        assert!(graph.add_node("bad", wrong_length, BusKind::Music).is_err());
        let too_wide = AudioBuffer::silence(8_000, 3, 64).expect("valid");
        assert!(graph.add_node("bad", too_wide, BusKind::Music).is_err());
        assert!(MixGraph::new(0, 64).is_err());
        let id = graph
            .add_node("ok", constant(64, 0.5), BusKind::Music)
            .expect("adds");
        assert_eq!(id, 0);
        assert!(graph.set_gain(9, 1.0).is_err());
        assert!(graph.set_pan(id, 2.0).is_err());
        assert!(graph.set_gain(id, -1.0).is_err());
        assert!(graph.set_reverb_send(id, 2.0).is_err());
    }

    #[test]
    fn centre_panned_mono_is_equally_split() {
        let mut graph = MixGraph::new(8_000, 32).expect("valid");
        graph
            .add_node("d", constant(32, 1.0), BusKind::Dialogue)
            .expect("adds");
        let bounce = graph.bounce().expect("bounces");
        let left = bounce.master().channel(0).expect("left");
        let right = bounce.master().channel(1).expect("right");
        for frame in 0..32 {
            assert!((left[frame] - 0.707_106_77).abs() < 1e-5);
            assert!((right[frame] - left[frame]).abs() < 1e-9);
        }
        assert_eq!(bounce.frames(), 32);
        assert!(bounce.stem(BusKind::Music).expect("stem").is_silent());
    }

    #[test]
    fn hard_pan_and_mute() {
        let mut graph = MixGraph::new(8_000, 16).expect("valid");
        let id = graph
            .add_node("fx", constant(16, 1.0), BusKind::Effects)
            .expect("adds");
        graph.set_pan(id, -1.0).expect("valid");
        let bounce = graph.bounce().expect("bounces");
        assert!(bounce.master().channel(0).expect("left")[0] > 0.99);
        assert!(bounce.master().channel(1).expect("right")[0].abs() < 1e-9);

        graph.set_muted(id, true).expect("valid");
        let bounce = graph.bounce().expect("bounces");
        assert!(bounce.master().is_silent());

        graph.set_muted(id, false).expect("valid");
        graph.set_bus_muted(BusKind::Effects, true);
        assert!(graph.bounce().expect("bounces").master().is_silent());
    }

    #[test]
    fn bus_gain_and_master_gain() {
        let mut graph = MixGraph::new(8_000, 8).expect("valid");
        graph
            .add_node("m", constant(8, 0.25), BusKind::Music)
            .expect("adds");
        graph.set_bus_gain(BusKind::Music, 2.0).expect("valid");
        graph.set_master_gain(2.0).expect("valid");
        let bounce = graph.bounce().expect("bounces");
        let expected = 0.25 * 0.707_106_77 * 4.0;
        assert!(
            (bounce.master().channel(0).expect("left")[0] - expected).abs()
                < 1e-5
        );
        assert!(graph.set_bus_gain(BusKind::Music, -1.0).is_err());
        assert!(graph.set_master_gain(f64::NAN).is_err());
    }

    #[test]
    fn sidechain_ducking_reduces_the_target_bus() {
        let frames = 4_000;
        let mut graph = MixGraph::new(8_000, frames).expect("valid");
        let mut key = vec![0.0_f32; frames];
        for sample in key.iter_mut().skip(1_000) {
            *sample = 0.9;
        }
        let key_id = graph
            .add_node(
                "voice",
                AudioBuffer::mono(8_000, key).expect("valid"),
                BusKind::Dialogue,
            )
            .expect("adds");
        graph
            .add_node("score", constant(frames, 0.5), BusKind::Music)
            .expect("adds");

        let before = graph.bounce().expect("bounces");
        let music_before = before.stem(BusKind::Music).expect("stem").clone();

        graph
            .add_ducking(
                Ducker::new(
                    key_id,
                    BusKind::Music,
                    -20.0,
                    4.0,
                    5.0,
                    50.0,
                    12.0,
                )
                .expect("valid"),
            )
            .expect("adds");
        let after = graph.bounce().expect("bounces");
        let music_after = after.stem(BusKind::Music).expect("stem");

        let early_before = music_before.channel(0).expect("left")[100];
        let early_after = music_after.channel(0).expect("left")[100];
        let late_before = music_before.channel(0).expect("left")[3_500];
        let late_after = music_after.channel(0).expect("left")[3_500];
        assert!((early_before - early_after).abs() < 1e-6, "unducked");
        assert!(
            late_after < late_before * 0.5,
            "ducked: {late_after} vs {late_before}"
        );
        assert!(
            graph
                .add_ducking(Ducker {
                    ratio: 1.0,
                    ..Ducker::new(
                        key_id,
                        BusKind::Music,
                        -20.0,
                        4.0,
                        5.0,
                        50.0,
                        12.0
                    )
                    .expect("valid")
                })
                .is_err()
        );
    }

    #[test]
    fn active_rms_and_levelling() {
        let rate: u32 = 8_000;
        let frames = rate as usize;
        let mut samples = vec![0.0_f32; frames];
        for sample in samples.iter_mut().skip(frames / 2) {
            *sample = 0.5;
        }
        let rms = active_rms(&samples, rate, -40.0).expect("active");
        assert!((rms - 0.5).abs() < 1e-6);
        assert!(active_rms(&samples, rate, 0.0).is_none());

        let leveler = ActiveLeveler::new(-6.0, -40.0, 12.0).expect("valid");
        let gain = leveler.gain(&samples, rate);
        // 0.5 linear is -6.02 dBFS, so bringing it to -6 dBFS is a small
        // boost of about +0.02 dB.
        assert!((linear_to_db(gain) - 0.020_599_913).abs() < 0.01);
        assert!(ActiveLeveler::new(0.0, -40.0, -1.0).is_err());

        let mut graph = MixGraph::new(rate, frames).expect("valid");
        let id = graph
            .add_node(
                "music",
                AudioBuffer::mono(rate, samples).expect("valid"),
                BusKind::Music,
            )
            .expect("adds");
        graph.set_node_leveler(id, Some(leveler)).expect("valid");
        let bounce = graph.bounce().expect("bounces");
        let peak = bounce.master().peak();
        // 0.5 * ~1.0024 leveller gain * centre-pan 1/sqrt(2).
        assert!(peak > 0.35 && peak < 0.36, "peak {peak}");
    }

    #[test]
    fn reverb_send_reaches_the_master() {
        let frames = 2_048;
        let mut graph = MixGraph::new(8_000, frames).expect("valid");
        let id = graph
            .add_node("fx", constant(frames, 0.5), BusKind::Effects)
            .expect("adds");
        graph.set_reverb_send(id, 1.0).expect("valid");
        let reverb = Reverb::Fdn(
            FdnReverb::new(8_000, FdnParams::default()).expect("valid"),
        );
        graph.set_reverb(Some(reverb));
        graph.set_reverb_return(1.0).expect("valid");
        let with_reverb = graph.bounce().expect("bounces");
        graph.set_reverb(None);
        let dry = graph.bounce().expect("bounces");
        let wet_tail =
            with_reverb.master().channel(0).expect("left")[frames - 1];
        let dry_tail = dry.master().channel(0).expect("left")[frames - 1];
        assert!(wet_tail.abs() > dry_tail.abs());
        // Stems never contain the reverb return.
        assert_eq!(
            with_reverb.stem(BusKind::Effects),
            dry.stem(BusKind::Effects)
        );
    }

    #[test]
    fn bounce_is_deterministic() {
        let mut graph = MixGraph::new(8_000, 512).expect("valid");
        graph
            .add_node("a", constant(512, 0.3), BusKind::Dialogue)
            .expect("adds");
        graph
            .add_node("b", constant(512, 0.2), BusKind::Music)
            .expect("adds");
        graph
            .add_node("c", constant(512, 0.1), BusKind::Effects)
            .expect("adds");
        assert_eq!(
            graph.bounce().expect("bounces"),
            graph.bounce().expect("bounces")
        );
        assert_eq!(graph.bounce().expect("bounces").stems().len(), 3);
    }
}
