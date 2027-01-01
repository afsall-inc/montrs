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

//! Content-addressed takes and the resumable solver abstraction.
//!
//! A *take* is an immutable description of a rendered or simulated range of
//! frames. Its identity is a [`ContentHash`] over everything that affects the
//! pixels, so two takes with the same id are interchangeable and a cache can
//! be keyed by id alone.
//!
//! Simulations are expressed with the [`Resumable`] trait: an initial state
//! plus a pure `advance(state, frame)` step. [`Solver`] is blanket-implemented
//! for every `Resumable` and drives the step loop, emitting checkpoints and
//! verifying a supplied checkpoint before resuming from it.

use montrs_math::{FrameRate, Nanos};
use serde::{Deserialize, Serialize};

/// FNV-1a 64 offset basis.
const FNV_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
/// FNV-1a 64 prime.
const FNV_PRIME: u64 = 0x0000_0100_0000_01b3;

/// A 64-bit content hash.
///
/// The construction is FNV-1a over the byte stream followed by a SplitMix64
/// finaliser, which makes the output well distributed for cache keys and
/// change detection. It is **not** cryptographic: use it for identity, never
/// for authentication.
#[derive(
    Clone,
    Copy,
    Debug,
    Default,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    Serialize,
    Deserialize,
)]
pub struct ContentHash(pub u64);

impl ContentHash {
    /// Wrap a raw 64-bit value.
    pub const fn from_u64(value: u64) -> Self {
        Self(value)
    }

    /// Hash a byte slice.
    pub fn of_bytes(bytes: &[u8]) -> Self {
        let mut hasher = Self::hasher();
        hasher.write_bytes(bytes);
        hasher.finish()
    }

    /// Start a streaming hasher.
    pub fn hasher() -> ContentHasher {
        ContentHasher::new()
    }

    /// The raw 64-bit value.
    pub const fn as_u64(self) -> u64 {
        self.0
    }

    /// Lower-case, zero-padded 16-digit hexadecimal form.
    pub fn to_hex(self) -> String {
        format!("{:016x}", self.0)
    }

    /// Parse the hexadecimal form produced by [`ContentHash::to_hex`].
    pub fn from_hex(text: &str) -> Option<Self> {
        if text.len() != 16 || !text.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        u64::from_str_radix(text, 16).ok().map(Self)
    }
}

impl core::fmt::Display for ContentHash {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(&self.to_hex())
    }
}

/// Streaming builder for [`ContentHash`].
#[derive(Clone, Debug)]
pub struct ContentHasher {
    state: u64,
    len: u64,
}

impl Default for ContentHasher {
    fn default() -> Self {
        Self::new()
    }
}

impl ContentHasher {
    /// A hasher primed with the FNV-1a offset basis.
    pub const fn new() -> Self {
        Self {
            state: FNV_OFFSET,
            len: 0,
        }
    }

    /// Absorb raw bytes.
    pub fn write_bytes(&mut self, bytes: &[u8]) {
        for byte in bytes {
            self.state ^= u64::from(*byte);
            self.state = self.state.wrapping_mul(FNV_PRIME);
        }
        self.len = self.len.wrapping_add(bytes.len() as u64);
    }

    /// Absorb a `u8`.
    pub fn write_u8(&mut self, value: u8) {
        self.write_bytes(&[value]);
    }

    /// Absorb a `bool`.
    pub fn write_bool(&mut self, value: bool) {
        self.write_u8(u8::from(value));
    }

    /// Absorb a `u32` in little-endian order.
    pub fn write_u32(&mut self, value: u32) {
        self.write_bytes(&value.to_le_bytes());
    }

    /// Absorb a `u64` in little-endian order.
    pub fn write_u64(&mut self, value: u64) {
        self.write_bytes(&value.to_le_bytes());
    }

    /// Absorb an `i64` in little-endian order.
    pub fn write_i64(&mut self, value: i64) {
        self.write_bytes(&value.to_le_bytes());
    }

    /// Absorb an `f64`, canonicalising NaN and negative zero so equal values
    /// always hash equally.
    pub fn write_f64(&mut self, value: f64) {
        let bits = if value.is_nan() {
            0x7ff8_0000_0000_0000
        } else if value == 0.0 {
            0
        } else {
            value.to_bits()
        };
        self.write_u64(bits);
    }

    /// Absorb an `f32`, canonicalised like [`ContentHasher::write_f64`].
    pub fn write_f32(&mut self, value: f32) {
        let bits = if value.is_nan() {
            0x7fc0_0000
        } else if value == 0.0 {
            0
        } else {
            value.to_bits()
        };
        self.write_u32(bits);
    }

    /// Absorb a length-prefixed string.
    pub fn write_str(&mut self, value: &str) {
        self.write_u64(value.len() as u64);
        self.write_bytes(value.as_bytes());
    }

    /// Finish and return the hash.
    pub fn finish(self) -> ContentHash {
        // SplitMix64 finaliser: spreads the FNV state over all 64 bits.
        let mut z = self.state ^ self.len.wrapping_mul(FNV_PRIME);
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        ContentHash(z ^ (z >> 31))
    }
}

/// Errors from building a [`Payload`].
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum PayloadError {
    /// A float that cannot be hashed deterministically was supplied.
    #[error("payload value must be finite")]
    NonFinite,
    /// A value could not be serialised to JSON.
    #[error("payload could not be serialised: {0}")]
    Json(String),
}

/// An opaque, deterministically encoded parameter blob.
///
/// Every field is length-prefixed, so distinct field boundaries can never
/// collide in the hash.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Payload {
    bytes: Vec<u8>,
}

impl Payload {
    /// An empty payload.
    pub fn new() -> Self {
        Self::default()
    }

    /// The encoded bytes.
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    /// `true` when nothing has been pushed.
    pub fn is_empty(&self) -> bool {
        self.bytes.is_empty()
    }

    /// Append length-prefixed raw bytes.
    pub fn push_bytes(&mut self, bytes: &[u8]) -> &mut Self {
        self.bytes
            .extend_from_slice(&(bytes.len() as u64).to_le_bytes());
        self.bytes.extend_from_slice(bytes);
        self
    }

    /// Append a `u64`.
    pub fn push_u64(&mut self, value: u64) -> &mut Self {
        self.bytes.extend_from_slice(&value.to_le_bytes());
        self
    }

    /// Append an `i64`.
    pub fn push_i64(&mut self, value: i64) -> &mut Self {
        self.bytes.extend_from_slice(&value.to_le_bytes());
        self
    }

    /// Append a `bool`.
    pub fn push_bool(&mut self, value: bool) -> &mut Self {
        self.bytes.push(u8::from(value));
        self
    }

    /// Append a finite `f64`.
    pub fn push_f64(&mut self, value: f64) -> Result<&mut Self, PayloadError> {
        if !value.is_finite() {
            return Err(PayloadError::NonFinite);
        }
        let bits = if value == 0.0 { 0 } else { value.to_bits() };
        self.bytes.extend_from_slice(&bits.to_le_bytes());
        Ok(self)
    }

    /// Append a length-prefixed string.
    pub fn push_str(&mut self, value: &str) -> &mut Self {
        self.push_bytes(value.as_bytes())
    }

    /// Append a `Nanos` timestamp.
    pub fn push_nanos(&mut self, value: Nanos) -> &mut Self {
        self.push_u64(value.0)
    }

    /// Append the canonical JSON encoding of `value`.
    pub fn push_json<T: Serialize>(
        &mut self,
        value: &T,
    ) -> Result<&mut Self, PayloadError> {
        let text = serde_json::to_string(value)
            .map_err(|e| PayloadError::Json(e.to_string()))?;
        Ok(self.push_str(&text))
    }

    /// Content hash of the encoded bytes.
    pub fn hash(&self) -> ContentHash {
        ContentHash::of_bytes(&self.bytes)
    }
}

/// Identity of a take: the content hash of everything that affects it.
#[derive(
    Clone,
    Copy,
    Debug,
    Default,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    Serialize,
    Deserialize,
)]
pub struct TakeId(pub ContentHash);

impl TakeId {
    /// Identity derived from a parameter payload.
    pub fn from_payload(payload: &Payload) -> Self {
        Self(payload.hash())
    }

    /// The underlying hash.
    pub fn hash(self) -> ContentHash {
        self.0
    }
}

impl core::fmt::Display for TakeId {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "take:{}", self.0)
    }
}

/// What produced a take.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TakeKind {
    /// A rendered image sequence.
    Render,
    /// A solved simulation (cloth, fluid, crowd, ...).
    Simulation,
    /// A captured or generated plate.
    Plate,
    /// A synthesised generator (title, solid, ...).
    Generated,
}

/// Errors from building or validating a [`Take`].
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum TakeError {
    /// The frame count was zero.
    #[error("a take must contain at least one frame")]
    ZeroFrames,
    /// The frame rate was zero.
    #[error("a take needs a non-zero frame rate")]
    ZeroRate,
}

/// An immutable, content-addressed range of frames.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Take {
    /// Content identity.
    pub id: TakeId,
    /// Human-readable label (part of the identity).
    pub label: String,
    /// What produced the take.
    pub kind: TakeKind,
    /// Frame rate of the take.
    pub frame_rate: FrameRate,
    /// Number of frames.
    pub frame_count: u64,
    /// Hash of the parameter payload.
    pub payload_hash: ContentHash,
}

impl Take {
    /// Build a take, deriving its id from `payload` plus the descriptive
    /// fields.
    pub fn new(
        label: impl Into<String>,
        kind: TakeKind,
        frame_rate: FrameRate,
        frame_count: u64,
        payload: &Payload,
    ) -> Result<Self, TakeError> {
        if frame_count == 0 {
            return Err(TakeError::ZeroFrames);
        }
        if frame_rate.rate.num() == 0 {
            return Err(TakeError::ZeroRate);
        }
        let label = label.into();
        let payload_hash = payload.hash();
        let mut hasher = ContentHash::hasher();
        hasher.write_u64(payload_hash.as_u64());
        hasher.write_str(&label);
        hasher.write_u8(kind as u8);
        hasher.write_u64(frame_rate.rate.num());
        hasher.write_u64(frame_rate.rate.den());
        hasher.write_u64(frame_count);
        Ok(Self {
            id: TakeId(hasher.finish()),
            label,
            kind,
            frame_rate,
            frame_count,
            payload_hash,
        })
    }

    /// Start time of frame `index` within the take.
    pub fn frame_time(&self, index: u64) -> Nanos {
        self.frame_rate.frame_time(index)
    }

    /// Duration of the whole take.
    pub fn duration(&self) -> Nanos {
        self.frame_rate.frame_time(self.frame_count)
    }

    /// Re-check the invariants of the take.
    pub fn validate(&self) -> Result<(), TakeError> {
        if self.frame_count == 0 {
            return Err(TakeError::ZeroFrames);
        }
        if self.frame_rate.rate.num() == 0 {
            return Err(TakeError::ZeroRate);
        }
        Ok(())
    }
}

/// Errors raised while solving a [`Resumable`] simulation.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum SolveError {
    /// The solve covers no frames.
    #[error("a solve must cover at least one frame")]
    ZeroFrames,
    /// The checkpoint interval was zero.
    #[error("checkpoint interval must be greater than zero")]
    ZeroInterval,
    /// A checkpoint claimed a frame beyond the solve range.
    #[error(
        "checkpoint frame {found} is beyond the solve range of {expected} \
         frames"
    )]
    CheckpointFrame {
        /// Frames in the solve.
        expected: u64,
        /// Frame recorded in the checkpoint.
        found: u64,
    },
    /// A checkpoint state did not match its recorded digest.
    #[error(
        "checkpoint digest mismatch at frame {frame}: recorded {expected}, \
         computed {found}"
    )]
    CheckpointDigest {
        /// Frame the checkpoint refers to.
        frame: u64,
        /// Digest stored in the checkpoint.
        expected: String,
        /// Digest computed from the supplied state.
        found: String,
    },
    /// The simulation refused to advance.
    #[error("solver failed advancing frame {frame}: {reason}")]
    Advance {
        /// Frame that could not be advanced.
        frame: u64,
        /// Solver-supplied reason.
        reason: String,
    },
}

/// A verified simulation state at a frame boundary.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Checkpoint<S> {
    /// Frames already solved when the checkpoint was taken.
    pub frame: u64,
    /// Digest of `state`, verified before resuming.
    pub digest: ContentHash,
    /// The solver state.
    pub state: S,
}

/// The result of a solve.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SolveReport<S> {
    /// Frames solved in total.
    pub frame: u64,
    /// Digest of the final state.
    pub digest: ContentHash,
    /// The final state.
    pub state: S,
    /// Checkpoints emitted along the way, in ascending frame order. The last
    /// entry is always the final state.
    pub checkpoints: Vec<Checkpoint<S>>,
}

/// A deterministic, step-wise simulation.
///
/// Implementors only describe the step; the loop, checkpointing and resume
/// verification come from [`Solver`].
pub trait Resumable {
    /// Solver state; must be cheap to clone so checkpoints can be kept.
    type State: Clone;

    /// Everything that affects the result, used for the take identity.
    fn parameters(&self) -> Payload;

    /// Number of frames the solve advances through.
    fn frame_count(&self) -> u64;

    /// The state at frame zero.
    fn initial_state(&self) -> Self::State;

    /// Pure step: state at `frame + 1` from the state at `frame`.
    fn advance(
        &self,
        state: &Self::State,
        frame: u64,
    ) -> Result<Self::State, SolveError>;

    /// Digest of a state, used to verify checkpoints on resume.
    fn state_digest(&self, state: &Self::State) -> ContentHash;

    /// Frames between checkpoints. Defaults to 64.
    fn checkpoint_interval(&self) -> u64 {
        64
    }
}

/// Drives a [`Resumable`] simulation to completion.
///
/// Blanket-implemented for every `Resumable`, so implementing `Resumable` is
/// enough to get `solve` and `take_id`.
pub trait Solver: Resumable {
    /// Content identity of the solve.
    fn take_id(&self) -> TakeId {
        TakeId::from_payload(&self.parameters())
    }

    /// Solve from frame zero, or resume from a verified checkpoint.
    ///
    /// The returned report always contains the final state as its last
    /// checkpoint. A checkpoint whose state does not match its digest is
    /// rejected with [`SolveError::CheckpointDigest`] rather than trusted.
    fn solve(
        &self,
        resume: Option<Checkpoint<Self::State>>,
    ) -> Result<SolveReport<Self::State>, SolveError> {
        let total = self.frame_count();
        if total == 0 {
            return Err(SolveError::ZeroFrames);
        }
        let interval = self.checkpoint_interval();
        if interval == 0 {
            return Err(SolveError::ZeroInterval);
        }
        let (mut frame, mut state) = match resume {
            Some(checkpoint) => {
                if checkpoint.frame > total {
                    return Err(SolveError::CheckpointFrame {
                        expected: total,
                        found: checkpoint.frame,
                    });
                }
                let digest = self.state_digest(&checkpoint.state);
                if digest != checkpoint.digest {
                    return Err(SolveError::CheckpointDigest {
                        frame: checkpoint.frame,
                        expected: checkpoint.digest.to_hex(),
                        found: digest.to_hex(),
                    });
                }
                (checkpoint.frame, checkpoint.state)
            }
            None => (0, self.initial_state()),
        };
        let mut checkpoints = Vec::new();
        while frame < total {
            if frame % interval == 0 {
                checkpoints.push(Checkpoint {
                    frame,
                    digest: self.state_digest(&state),
                    state: state.clone(),
                });
            }
            state = self.advance(&state, frame)?;
            frame += 1;
        }
        let digest = self.state_digest(&state);
        checkpoints.push(Checkpoint {
            frame,
            digest,
            state: state.clone(),
        });
        Ok(SolveReport {
            frame,
            digest,
            state,
            checkpoints,
        })
    }
}

impl<T: Resumable> Solver for T {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hash_hex_roundtrip_and_rejection() {
        let h = ContentHash::of_bytes(b"montrs");
        assert_eq!(ContentHash::from_hex(&h.to_hex()), Some(h));
        assert_eq!(h.to_hex().len(), 16);
        assert!(ContentHash::from_hex("xyz").is_none());
        assert!(ContentHash::from_hex("00000000000000000").is_none());
        assert!(ContentHash::from_hex("000000000000000g").is_none());
    }

    #[test]
    fn hash_is_order_sensitive_and_stable() {
        let mut a = ContentHash::hasher();
        a.write_str("ab");
        a.write_str("c");
        let mut b = ContentHash::hasher();
        b.write_str("a");
        b.write_str("bc");
        assert_ne!(a.finish(), b.finish());

        let mut c = ContentHash::hasher();
        c.write_str("ab");
        c.write_str("c");
        assert_eq!(c.finish(), {
            let mut d = ContentHash::hasher();
            d.write_str("ab");
            d.write_str("c");
            d.finish()
        });
    }

    #[test]
    fn hash_canonicalises_special_floats() {
        let mut a = ContentHash::hasher();
        a.write_f64(f64::NAN);
        let mut b = ContentHash::hasher();
        b.write_f64(-f64::NAN);
        assert_eq!(a.finish(), b.finish());

        let mut c = ContentHash::hasher();
        c.write_f64(0.0);
        let mut d = ContentHash::hasher();
        d.write_f64(-0.0);
        assert_eq!(c.finish(), d.finish());

        let mut e = ContentHash::hasher();
        e.write_f32(f32::NAN);
        let mut f = ContentHash::hasher();
        f.write_f32(0.0);
        assert_ne!(e.finish(), f.finish());
    }

    #[test]
    fn payload_rejects_non_finite() {
        let mut p = Payload::new();
        assert!(p.push_f64(f64::INFINITY).is_err());
        assert!(p.push_f64(f64::NAN).is_err());
        assert!(p.push_f64(1.5).is_ok());
        assert!(!p.is_empty());
        assert!(Payload::new().is_empty());
        assert_eq!(Payload::new().hash(), Payload::new().hash());
    }

    #[test]
    fn payload_json_is_deterministic() {
        let value = serde_json::json!({ "b": 1, "a": [1, 2] });
        let mut a = Payload::new();
        a.push_json(&value).unwrap();
        let mut b = Payload::new();
        b.push_json(&value).unwrap();
        assert_eq!(a.hash(), b.hash());
    }

    #[test]
    fn take_identity_depends_on_every_field() {
        let mut payload = Payload::new();
        payload.push_u64(7);
        let base =
            Take::new("a", TakeKind::Render, FrameRate::film(), 24, &payload)
                .unwrap();
        assert_eq!(
            base,
            Take::new("a", TakeKind::Render, FrameRate::film(), 24, &payload)
                .unwrap()
        );
        let other_label =
            Take::new("b", TakeKind::Render, FrameRate::film(), 24, &payload)
                .unwrap();
        let other_kind =
            Take::new("a", TakeKind::Plate, FrameRate::film(), 24, &payload)
                .unwrap();
        let other_rate =
            Take::new("a", TakeKind::Render, FrameRate::thirty(), 24, &payload)
                .unwrap();
        let other_count =
            Take::new("a", TakeKind::Render, FrameRate::film(), 25, &payload)
                .unwrap();
        let mut other_payload = Payload::new();
        other_payload.push_u64(8);
        let other_params = Take::new(
            "a",
            TakeKind::Render,
            FrameRate::film(),
            24,
            &other_payload,
        )
        .unwrap();
        for other in [
            other_label,
            other_kind,
            other_rate,
            other_count,
            other_params,
        ] {
            assert_ne!(base.id, other.id);
        }
        assert!(base.validate().is_ok());
        assert_eq!(base.duration(), FrameRate::film().frame_time(24));
    }

    #[test]
    fn take_rejects_degenerate_input() {
        let payload = Payload::new();
        assert_eq!(
            Take::new("a", TakeKind::Render, FrameRate::film(), 0, &payload),
            Err(TakeError::ZeroFrames)
        );
        let zero_rate = FrameRate::new(0, 1).unwrap();
        assert_eq!(
            Take::new("a", TakeKind::Render, zero_rate, 1, &payload),
            Err(TakeError::ZeroRate)
        );
    }

    /// A tiny deterministic integrator used to exercise the solver.
    struct Bounce {
        frames: u64,
        interval: u64,
        fail_at: Option<u64>,
    }

    impl Resumable for Bounce {
        type State = (i64, i64);

        fn parameters(&self) -> Payload {
            let mut p = Payload::new();
            p.push_u64(self.frames);
            p.push_str("bounce");
            p
        }

        fn frame_count(&self) -> u64 {
            self.frames
        }

        fn initial_state(&self) -> Self::State {
            (0, 1)
        }

        fn advance(
            &self,
            state: &Self::State,
            frame: u64,
        ) -> Result<Self::State, SolveError> {
            if self.fail_at == Some(frame) {
                return Err(SolveError::Advance {
                    frame,
                    reason: "exploded".into(),
                });
            }
            let (pos, vel) = *state;
            Ok((pos + vel, vel))
        }

        fn state_digest(&self, state: &Self::State) -> ContentHash {
            let mut h = ContentHash::hasher();
            h.write_i64(state.0);
            h.write_i64(state.1);
            h.finish()
        }

        fn checkpoint_interval(&self) -> u64 {
            self.interval
        }
    }

    #[test]
    fn solve_runs_and_checkpoints() {
        let sim = Bounce {
            frames: 10,
            interval: 4,
            fail_at: None,
        };
        let report = sim.solve(None).unwrap();
        assert_eq!(report.frame, 10);
        assert_eq!(report.state, (10, 1));
        let frames: Vec<u64> =
            report.checkpoints.iter().map(|c| c.frame).collect();
        assert_eq!(frames, vec![0, 4, 8, 10]);
        assert_eq!(report.checkpoints.last().unwrap().state, report.state);
        assert_eq!(report.checkpoints.last().unwrap().digest, report.digest);
    }

    #[test]
    fn resume_matches_a_full_solve() {
        let sim = Bounce {
            frames: 12,
            interval: 4,
            fail_at: None,
        };
        let full = sim.solve(None).unwrap();
        let cp = full.checkpoints[1].clone();
        let resumed = sim.solve(Some(cp)).unwrap();
        assert_eq!(resumed.state, full.state);
        assert_eq!(resumed.digest, full.digest);
        assert_eq!(resumed.frame, full.frame);
    }

    #[test]
    fn resume_rejects_tampered_checkpoints() {
        let sim = Bounce {
            frames: 8,
            interval: 4,
            fail_at: None,
        };
        let full = sim.solve(None).unwrap();
        let mut bad = full.checkpoints[0].clone();
        bad.state = (99, 99);
        assert!(matches!(
            sim.solve(Some(bad)),
            Err(SolveError::CheckpointDigest { .. })
        ));

        let mut ahead = full.checkpoints[0].clone();
        ahead.frame = 99;
        assert!(matches!(
            sim.solve(Some(ahead)),
            Err(SolveError::CheckpointFrame { .. })
        ));
    }

    #[test]
    fn solve_rejects_degenerate_configuration() {
        let zero = Bounce {
            frames: 0,
            interval: 4,
            fail_at: None,
        };
        assert_eq!(zero.solve(None), Err(SolveError::ZeroFrames));
        let bad_interval = Bounce {
            frames: 4,
            interval: 0,
            fail_at: None,
        };
        assert_eq!(bad_interval.solve(None), Err(SolveError::ZeroInterval));
    }

    #[test]
    fn solve_propagates_advance_errors() {
        let sim = Bounce {
            frames: 8,
            interval: 4,
            fail_at: Some(3),
        };
        match sim.solve(None) {
            Err(SolveError::Advance { frame, reason }) => {
                assert_eq!(frame, 3);
                assert_eq!(reason, "exploded");
            }
            other => panic!("unexpected result: {other:?}"),
        }
    }

    #[test]
    fn take_id_comes_from_parameters() {
        let sim = Bounce {
            frames: 4,
            interval: 4,
            fail_at: None,
        };
        let id = sim.take_id();
        assert_eq!(id, TakeId::from_payload(&sim.parameters()));
        assert_eq!(id.to_string(), format!("take:{}", id.hash()));
    }
}
