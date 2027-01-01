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

//! Non-linear editing: deterministic project, sequence, track and clip model
//! over exact nanosecond time.
//!
//! Every structural edit (insert, overwrite, ripple delete, roll, slip, slide,
//! trim, split, razor) operates on sorted clip lists with explicit IDs, so
//! the same operation sequence always produces the same document. Undo/redo
//! is snapshot-based and deterministic, and nested sequences expand into a
//! deterministic flat clip list.

pub mod history;
pub mod ops;

use crate::timeline::CanvasSpec;
pub use history::{EditCommand, History, Selection};
use montrs_math::{FrameRate, Nanos};
pub use ops::{FlatClip, snap_frame, snap_to_markers};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// Stable clip identifier.
#[derive(
    Clone,
    Copy,
    Debug,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    Serialize,
    Deserialize,
)]
pub struct ClipId(pub u64);

/// Stable track identifier.
#[derive(
    Clone,
    Copy,
    Debug,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    Serialize,
    Deserialize,
)]
pub struct TrackId(pub u64);

/// Stable sequence identifier.
#[derive(
    Clone,
    Copy,
    Debug,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    Serialize,
    Deserialize,
)]
pub struct SequenceId(pub u64);

/// Stable marker identifier.
#[derive(
    Clone,
    Copy,
    Debug,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    Serialize,
    Deserialize,
)]
pub struct MarkerId(pub u64);

/// Stable transition identifier.
#[derive(
    Clone,
    Copy,
    Debug,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    Serialize,
    Deserialize,
)]
pub struct TransitionId(pub u64);

/// Errors from edit operations.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum EditError {
    /// A track ID was not present in the sequence.
    #[error("unknown track {0:?}")]
    UnknownTrack(TrackId),
    /// A clip ID was not present on the track.
    #[error("unknown clip {0:?}")]
    UnknownClip(ClipId),
    /// A sequence ID was not present in the project.
    #[error("unknown sequence {0:?}")]
    UnknownSequence(SequenceId),
    /// A sequence ID was already present in the project.
    #[error("duplicate sequence {0:?}")]
    DuplicateSequence(SequenceId),
    /// A clip ID was already present on the track.
    #[error("duplicate clip {0:?}")]
    DuplicateClip(ClipId),
    /// A track ID was already present on the sequence.
    #[error("duplicate track {0:?}")]
    DuplicateTrack(TrackId),
    /// A marker ID was already present.
    #[error("duplicate marker {0:?}")]
    DuplicateMarker(MarkerId),
    /// A clip duration was zero.
    #[error("clip duration must be greater than zero")]
    ZeroDuration,
    /// A split, trim or slide time was outside the legal range.
    #[error("time {0} lies outside the legal clip range")]
    OutsideClip(Nanos),
    /// A signed time offset overflowed or produced a negative time.
    #[error("signed time offset overflows the representable range")]
    TimeOverflow,
    /// Two clips were not adjacent as required by roll or a transition.
    #[error("clips are not adjacent")]
    NotAdjacent,
    /// A transition duration exceeded the adjacent clips or was zero.
    #[error("transition duration is invalid for the adjacent clips")]
    InvalidTransition,
    /// A nested sequence ID was referenced but not defined.
    #[error("missing nested sequence {0:?}")]
    MissingNested(SequenceId),
    /// Nesting formed a cycle.
    #[error("nested sequence cycle at {0:?}")]
    NestedCycle(SequenceId),
    /// Nesting exceeded the maximum supported depth.
    #[error("nested sequence depth limit exceeded")]
    NestingTooDeep,
}

/// Source of a clip's media.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ClipSource {
    /// A named media asset.
    Asset(String),
    /// A nested sequence reference.
    Nested(SequenceId),
}

/// A clip placed on a track.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Clip {
    /// Stable clip identifier, unique inside its sequence.
    pub id: ClipId,
    /// Display name.
    pub name: String,
    /// Media source.
    pub source: ClipSource,
    /// Start time on the sequence timeline.
    pub start: Nanos,
    /// Duration on the sequence timeline; always greater than zero.
    pub duration: Nanos,
    /// Offset into the source media corresponding to `start`.
    pub source_in: Nanos,
    /// Whether the clip contributes to the output.
    pub enabled: bool,
}

impl Clip {
    /// Build an enabled clip.
    pub fn new(
        id: ClipId,
        name: impl Into<String>,
        source: ClipSource,
        start: Nanos,
        duration: Nanos,
    ) -> Self {
        Self {
            id,
            name: name.into(),
            source,
            start,
            duration,
            source_in: Nanos::ZERO,
            enabled: true,
        }
    }

    /// Build an asset clip with an explicit source offset.
    pub fn asset(
        id: ClipId,
        asset: impl Into<String>,
        start: Nanos,
        duration: Nanos,
        source_in: Nanos,
    ) -> Self {
        let asset = asset.into();
        Self {
            id,
            name: asset.clone(),
            source: ClipSource::Asset(asset),
            start,
            duration,
            source_in,
            enabled: true,
        }
    }

    /// Exclusive end time on the timeline.
    pub fn end(&self) -> Nanos {
        self.start.saturating_add(self.duration)
    }

    /// Exclusive end offset inside the source media.
    pub fn source_out(&self) -> Nanos {
        self.source_in.saturating_add(self.duration)
    }

    /// `true` when `time` falls inside `[start, end)`.
    pub fn contains(&self, time: Nanos) -> bool {
        time >= self.start && time < self.end()
    }

    /// `true` when the clip overlaps the open-ended span `[start, end)`.
    pub fn overlaps(&self, start: Nanos, end: Nanos) -> bool {
        start < end && self.start < end && start < self.end()
    }
}

/// Which edge of a clip an operation addresses.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Edge {
    /// The clip start (head).
    Start,
    /// The clip end (tail).
    End,
}

/// Visual kind of a transition between two adjacent clips.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TransitionKind {
    /// Cross dissolve.
    CrossDissolve,
    /// Fade through black.
    DipToBlack,
    /// Fade through white.
    DipToWhite,
    /// Directional wipe.
    Wipe,
}

/// A transition centred on the cut between two adjacent clips.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Transition {
    /// Stable transition identifier inside the track.
    pub id: TransitionId,
    /// Outgoing clip.
    pub from: ClipId,
    /// Incoming clip.
    pub to: ClipId,
    /// Transition kind.
    pub kind: TransitionKind,
    /// Total transition duration, split evenly around the cut.
    pub duration: Nanos,
}

impl Transition {
    /// `(start, end)` of the transition around the cut time `cut`.
    pub fn span(&self, cut: Nanos) -> (Nanos, Nanos) {
        let half = Nanos(self.duration.0 / 2);
        let start = cut.saturating_sub(half);
        let end = cut.saturating_add(self.duration.saturating_sub(half));
        (start, end)
    }

    /// Progress in `[0, 1]` across the transition at `time`, or `None`
    /// outside its span.
    pub fn progress(&self, cut: Nanos, time: Nanos) -> Option<f32> {
        let (start, end) = self.span(cut);
        if time < start || time >= end || self.duration.0 == 0 {
            return None;
        }
        let span = end.0.saturating_sub(start.0) as f64;
        let offset = time.0.saturating_sub(start.0) as f64;
        Some((offset / span).clamp(0.0, 1.0) as f32)
    }
}

/// A timeline marker.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Marker {
    /// Stable marker identifier inside the sequence.
    pub id: MarkerId,
    /// Time on the sequence timeline.
    pub time: Nanos,
    /// Label.
    pub name: String,
}

/// A track holding non-overlapping clips in start-time order.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Track {
    /// Stable track identifier inside the sequence.
    pub id: TrackId,
    /// Display name.
    pub name: String,
    /// Clips sorted by `(start, id)`.
    pub clips: Vec<Clip>,
    /// Transitions between adjacent clips.
    pub transitions: Vec<Transition>,
    /// Locked tracks reject structural edits in UI flows.
    pub locked: bool,
    /// Muted tracks are skipped by rendering.
    pub muted: bool,
}

impl Track {
    /// Build an empty unlocked, unmuted track.
    pub fn new(id: TrackId, name: impl Into<String>) -> Self {
        Self {
            id,
            name: name.into(),
            clips: Vec::new(),
            transitions: Vec::new(),
            locked: false,
            muted: false,
        }
    }

    /// Clip with the given ID.
    pub fn clip(&self, id: ClipId) -> Option<&Clip> {
        self.clips.iter().find(|clip| clip.id == id)
    }

    /// Mutable clip with the given ID.
    pub fn clip_mut(&mut self, id: ClipId) -> Option<&mut Clip> {
        self.clips.iter_mut().find(|clip| clip.id == id)
    }

    /// Clip covering `time`, if any.
    pub fn clip_at(&self, time: Nanos) -> Option<&Clip> {
        self.clips.iter().find(|clip| clip.contains(time))
    }

    /// Sort clips by `(start, id)` and transitions by ID.
    pub fn sort(&mut self) {
        self.clips.sort_by_key(|clip| (clip.start.0, clip.id));
        self.transitions.sort_by_key(|transition| transition.id);
    }

    /// Remove transitions whose clips are missing, non-adjacent or shorter
    /// than the transition duration.
    pub fn prune_transitions(&mut self) {
        let clips = &self.clips;
        self.transitions.retain(|transition| {
            let from = clips.iter().find(|clip| clip.id == transition.from);
            let to = clips.iter().find(|clip| clip.id == transition.to);
            match (from, to) {
                (Some(from), Some(to)) => {
                    transition.duration.0 > 0
                        && from.end() == to.start
                        && transition.duration <= from.duration
                        && transition.duration <= to.duration
                }
                _ => false,
            }
        });
        self.transitions.sort_by_key(|transition| transition.id);
    }

    /// Transition active at `time` together with its progress in `[0, 1]`.
    pub fn transition_at(&self, time: Nanos) -> Option<(&Transition, f32)> {
        let clips = &self.clips;
        for transition in &self.transitions {
            let from = clips.iter().find(|clip| clip.id == transition.from)?;
            if let Some(progress) = transition.progress(from.end(), time) {
                return Some((transition, progress));
            }
        }
        None
    }

    /// Verify that clips do not overlap and are sorted.
    pub fn validate(&self) -> Result<(), EditError> {
        for window in self.clips.windows(2) {
            let (a, b) = (&window[0], &window[1]);
            if a.duration.0 == 0 {
                return Err(EditError::ZeroDuration);
            }
            if a.end() > b.start {
                return Err(EditError::OutsideClip(b.start));
            }
        }
        if let Some(last) = self.clips.last()
            && last.duration.0 == 0
        {
            return Err(EditError::ZeroDuration);
        }
        let mut ids = BTreeSet::new();
        for clip in &self.clips {
            if !ids.insert(clip.id) {
                return Err(EditError::DuplicateClip(clip.id));
            }
        }
        Ok(())
    }
}

/// A sequence of tracks sharing a frame rate, with markers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sequence {
    /// Stable sequence identifier inside the project.
    pub id: SequenceId,
    /// Display name.
    pub name: String,
    /// Frame rate used for frame snapping.
    pub rate: FrameRate,
    /// Tracks in deterministic order.
    pub tracks: Vec<Track>,
    /// Markers sorted by `(time, id)`.
    pub markers: Vec<Marker>,
}

impl Sequence {
    /// Build an empty sequence.
    pub fn new(
        id: SequenceId,
        name: impl Into<String>,
        rate: FrameRate,
    ) -> Self {
        Self {
            id,
            name: name.into(),
            rate,
            tracks: Vec::new(),
            markers: Vec::new(),
        }
    }

    /// Add a track; returns an error when the track ID already exists.
    pub fn add_track(&mut self, track: Track) -> Result<(), EditError> {
        if self.tracks.iter().any(|existing| existing.id == track.id) {
            return Err(EditError::DuplicateTrack(track.id));
        }
        self.tracks.push(track);
        Ok(())
    }

    /// Build and add a named track.
    pub fn push_track(
        &mut self,
        id: TrackId,
        name: impl Into<String>,
    ) -> &mut Track {
        self.tracks.push(Track::new(id, name));
        self.tracks.last_mut().expect("just pushed")
    }

    /// Track with the given ID.
    pub fn track(&self, id: TrackId) -> Option<&Track> {
        self.tracks.iter().find(|track| track.id == id)
    }

    /// Mutable track with the given ID.
    pub fn track_mut(&mut self, id: TrackId) -> Option<&mut Track> {
        self.tracks.iter_mut().find(|track| track.id == id)
    }

    /// Next unused clip ID (`max + 1`), deterministic for the current state.
    pub fn next_clip_id(&self) -> ClipId {
        let max = self
            .tracks
            .iter()
            .flat_map(|track| track.clips.iter())
            .map(|clip| clip.id.0)
            .max()
            .unwrap_or(0);
        ClipId(max.saturating_add(1))
    }

    /// Next unused marker ID.
    pub fn next_marker_id(&self) -> MarkerId {
        let max = self
            .markers
            .iter()
            .map(|marker| marker.id.0)
            .max()
            .unwrap_or(0);
        MarkerId(max.saturating_add(1))
    }

    /// Next unused transition ID on a track.
    pub fn next_transition_id(
        &self,
        track: TrackId,
    ) -> Result<TransitionId, EditError> {
        let track = self.track(track).ok_or(EditError::UnknownTrack(track))?;
        let max = track
            .transitions
            .iter()
            .map(|transition| transition.id.0)
            .max()
            .unwrap_or(0);
        Ok(TransitionId(max.saturating_add(1)))
    }

    /// Add a marker at `time`, returning its deterministic ID.
    pub fn add_marker(
        &mut self,
        time: Nanos,
        name: impl Into<String>,
    ) -> MarkerId {
        let id = self.next_marker_id();
        self.markers.push(Marker {
            id,
            time,
            name: name.into(),
        });
        self.markers
            .sort_by_key(|marker| (marker.time.0, marker.id));
        id
    }

    /// Remove a marker by ID.
    pub fn remove_marker(&mut self, id: MarkerId) -> Option<Marker> {
        let index = self.markers.iter().position(|marker| marker.id == id)?;
        Some(self.markers.remove(index))
    }

    /// Markers covering `[start, end]`, in order.
    pub fn markers_in(&self, start: Nanos, end: Nanos) -> Vec<&Marker> {
        self.markers
            .iter()
            .filter(|marker| marker.time >= start && marker.time <= end)
            .collect()
    }

    /// Add a transition between two adjacent clips.
    pub fn add_transition(
        &mut self,
        track: TrackId,
        from: ClipId,
        to: ClipId,
        kind: TransitionKind,
        duration: Nanos,
    ) -> Result<TransitionId, EditError> {
        let track_ref =
            self.track(track).ok_or(EditError::UnknownTrack(track))?;
        let from_clip =
            track_ref.clip(from).ok_or(EditError::UnknownClip(from))?;
        let to_clip = track_ref.clip(to).ok_or(EditError::UnknownClip(to))?;
        if from == to || from_clip.end() != to_clip.start {
            return Err(EditError::NotAdjacent);
        }
        if duration.0 == 0
            || duration > from_clip.duration
            || duration > to_clip.duration
        {
            return Err(EditError::InvalidTransition);
        }
        let id = TransitionId(
            track_ref
                .transitions
                .iter()
                .map(|transition| transition.id.0)
                .max()
                .unwrap_or(0)
                .saturating_add(1),
        );
        let track_mut = self
            .track_mut(track)
            .ok_or(EditError::UnknownTrack(track))?;
        track_mut.transitions.push(Transition {
            id,
            from,
            to,
            kind,
            duration,
        });
        track_mut.prune_transitions();
        Ok(id)
    }

    /// Remove a transition from a track.
    pub fn remove_transition(
        &mut self,
        track: TrackId,
        id: TransitionId,
    ) -> Option<Transition> {
        let track = self.track_mut(track)?;
        let index = track
            .transitions
            .iter()
            .position(|transition| transition.id == id)?;
        Some(track.transitions.remove(index))
    }

    /// Total timeline duration: the maximum clip end across all tracks.
    pub fn duration(&self) -> Nanos {
        self.tracks
            .iter()
            .flat_map(|track| track.clips.iter())
            .map(Clip::end)
            .max()
            .unwrap_or(Nanos::ZERO)
    }

    /// Validate every track invariant.
    pub fn validate(&self) -> Result<(), EditError> {
        let mut track_ids = BTreeSet::new();
        for track in &self.tracks {
            if !track_ids.insert(track.id) {
                return Err(EditError::DuplicateTrack(track.id));
            }
            track.validate()?;
        }
        Ok(())
    }
}

/// A project document: a set of sequences plus an optional canvas spec.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct Project {
    /// Sequences in deterministic order.
    pub sequences: Vec<Sequence>,
    /// Active sequence targeted by history commands.
    pub active: Option<SequenceId>,
    /// Optional output canvas.
    pub canvas: Option<CanvasSpec>,
}

const MAX_NESTING_DEPTH: usize = 64;

impl Project {
    /// An empty project.
    pub fn new() -> Self {
        Self::default()
    }

    /// Add a sequence and make it active when none is active.
    pub fn add_sequence(
        &mut self,
        sequence: Sequence,
    ) -> Result<(), EditError> {
        if self
            .sequences
            .iter()
            .any(|existing| existing.id == sequence.id)
        {
            return Err(EditError::DuplicateSequence(sequence.id));
        }
        let id = sequence.id;
        self.sequences.push(sequence);
        if self.active.is_none() {
            self.active = Some(id);
        }
        Ok(())
    }

    /// Sequence with the given ID.
    pub fn sequence(&self, id: SequenceId) -> Option<&Sequence> {
        self.sequences.iter().find(|seq| seq.id == id)
    }

    /// Mutable sequence with the given ID.
    pub fn sequence_mut(&mut self, id: SequenceId) -> Option<&mut Sequence> {
        self.sequences.iter_mut().find(|seq| seq.id == id)
    }

    /// Active sequence, if any.
    pub fn active_sequence(&self) -> Option<&Sequence> {
        self.active.and_then(|id| self.sequence(id))
    }

    /// Mutable active sequence.
    pub fn active_sequence_mut(&mut self) -> Option<&mut Sequence> {
        let id = self.active?;
        self.sequence_mut(id)
    }

    /// Set the active sequence.
    pub fn set_active(&mut self, id: SequenceId) -> Result<(), EditError> {
        if self.sequence(id).is_none() {
            return Err(EditError::UnknownSequence(id));
        }
        self.active = Some(id);
        Ok(())
    }

    /// Remove a sequence by ID; clears `active` when it pointed there.
    pub fn remove_sequence(&mut self, id: SequenceId) -> Option<Sequence> {
        let index = self.sequences.iter().position(|seq| seq.id == id)?;
        let removed = self.sequences.remove(index);
        if self.active == Some(id) {
            self.active = self.sequences.first().map(|seq| seq.id);
        }
        Some(removed)
    }

    /// Check that every nested sequence exists and that nesting is acyclic.
    pub fn validate_nesting(&self, id: SequenceId) -> Result<(), EditError> {
        let mut path = Vec::new();
        self.check_nesting(id, &mut path)
    }

    fn check_nesting(
        &self,
        id: SequenceId,
        path: &mut Vec<SequenceId>,
    ) -> Result<(), EditError> {
        if path.contains(&id) {
            return Err(EditError::NestedCycle(id));
        }
        if path.len() >= MAX_NESTING_DEPTH {
            return Err(EditError::NestingTooDeep);
        }
        let sequence = self.sequence(id).ok_or(EditError::MissingNested(id))?;
        path.push(id);
        for track in &sequence.tracks {
            for clip in &track.clips {
                if let ClipSource::Nested(nested) = &clip.source {
                    self.check_nesting(*nested, path)?;
                }
            }
        }
        path.pop();
        Ok(())
    }

    /// Expand a sequence into its flat asset clips, resolving nested
    /// sequences and clipping them to the referring clip's source window.
    pub fn expand_sequence(
        &self,
        id: SequenceId,
    ) -> Result<Vec<FlatClip>, EditError> {
        let mut path = Vec::new();
        let mut out = Vec::new();
        self.expand_into(id, &mut path, &mut out)?;
        Ok(out)
    }

    fn expand_into(
        &self,
        id: SequenceId,
        path: &mut Vec<SequenceId>,
        out: &mut Vec<FlatClip>,
    ) -> Result<(), EditError> {
        if path.contains(&id) {
            return Err(EditError::NestedCycle(id));
        }
        if path.len() >= MAX_NESTING_DEPTH {
            return Err(EditError::NestingTooDeep);
        }
        let sequence = self.sequence(id).ok_or(EditError::MissingNested(id))?;
        path.push(id);
        let depth = path.len() as u32 - 1;
        for track in &sequence.tracks {
            let mut clips: Vec<&Clip> = track.clips.iter().collect();
            clips.sort_by_key(|clip| (clip.start.0, clip.id));
            for clip in clips {
                match &clip.source {
                    ClipSource::Asset(asset) => {
                        if clip.duration.0 > 0 {
                            out.push(FlatClip {
                                track: track.id,
                                clip: clip.id,
                                asset: asset.clone(),
                                start: clip.start,
                                duration: clip.duration,
                                depth,
                            });
                        }
                    }
                    ClipSource::Nested(nested) => {
                        let mut child = Vec::new();
                        self.expand_into(*nested, path, &mut child)?;
                        let window_start = clip.source_in;
                        let window_end =
                            clip.source_in.saturating_add(clip.duration);
                        let window_len =
                            window_end.0.saturating_sub(window_start.0);
                        for flat in child {
                            let flat_end =
                                flat.start.saturating_add(flat.duration);
                            let overlap_start = flat.start.max(window_start);
                            let overlap_end = flat_end.min(window_end);
                            if overlap_start >= overlap_end {
                                continue;
                            }
                            let offset =
                                overlap_start.0.saturating_sub(window_start.0);
                            let duration = Nanos(
                                overlap_end
                                    .0
                                    .saturating_sub(overlap_start.0)
                                    .min(window_len),
                            );
                            out.push(FlatClip {
                                track: flat.track,
                                clip: flat.clip,
                                asset: flat.asset,
                                start: clip.start.saturating_add(Nanos(offset)),
                                duration,
                                depth: flat.depth,
                            });
                        }
                    }
                }
            }
        }
        path.pop();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn secs(n: u64) -> Nanos {
        Nanos::from_secs(n)
    }

    #[test]
    fn clip_geometry_and_sequence_duration() {
        let clip = Clip::asset(ClipId(1), "a.mov", secs(1), secs(2), secs(5));
        assert_eq!(clip.end(), secs(3));
        assert_eq!(clip.source_out(), secs(7));
        assert!(clip.contains(secs(1)));
        assert!(!clip.contains(secs(3)));
        assert!(clip.overlaps(secs(2), secs(4)));
        let mut seq = Sequence::new(SequenceId(1), "main", FrameRate::film());
        let mut track = Track::new(TrackId(1), "v1");
        track.clips.push(clip);
        seq.add_track(track).unwrap();
        assert_eq!(seq.duration(), secs(3));
        assert!(seq.track(TrackId(1)).unwrap().clip_at(secs(2)).is_some());
        assert!(seq.track(TrackId(1)).unwrap().clip_at(secs(3)).is_none());
        seq.validate().unwrap();
    }

    #[test]
    fn markers_are_sorted_and_removable() {
        let mut seq = Sequence::new(SequenceId(1), "main", FrameRate::film());
        let late = seq.add_marker(secs(5), "late");
        let early = seq.add_marker(secs(1), "early");
        assert_eq!(late, MarkerId(1));
        assert_eq!(early, MarkerId(2));
        assert_eq!(seq.markers[0].id, early);
        assert_eq!(seq.markers_in(secs(0), secs(2)).len(), 1);
        assert_eq!(seq.remove_marker(early).unwrap().name, "early");
        assert!(seq.remove_marker(early).is_none());
    }

    #[test]
    fn transitions_span_the_cut() {
        let mut seq = Sequence::new(SequenceId(1), "main", FrameRate::film());
        let mut track = Track::new(TrackId(1), "v1");
        track.clips.push(Clip::asset(
            ClipId(1),
            "a",
            secs(0),
            secs(2),
            Nanos::ZERO,
        ));
        track.clips.push(Clip::asset(
            ClipId(2),
            "b",
            secs(2),
            secs(2),
            Nanos::ZERO,
        ));
        seq.add_track(track).unwrap();
        let id = seq
            .add_transition(
                TrackId(1),
                ClipId(1),
                ClipId(2),
                TransitionKind::CrossDissolve,
                secs(1),
            )
            .unwrap();
        let track = seq.track(TrackId(1)).unwrap();
        let (transition, progress) =
            track.transition_at(Nanos::from_secs(2)).unwrap();
        assert_eq!(transition.id, id);
        assert!(progress > 0.49 && progress < 0.51);
        assert!(track.transition_at(secs(0)).is_none());
        let (start, end) = transition.span(secs(2));
        assert_eq!((start, end), (Nanos(1_500_000_000), Nanos(2_500_000_000)));
        assert!(seq.remove_transition(TrackId(1), id).is_some());
    }

    #[test]
    fn transition_rejects_non_adjacent_or_too_long() {
        let mut seq = Sequence::new(SequenceId(1), "main", FrameRate::film());
        let mut track = Track::new(TrackId(1), "v1");
        track.clips.push(Clip::asset(
            ClipId(1),
            "a",
            secs(0),
            secs(2),
            Nanos::ZERO,
        ));
        track.clips.push(Clip::asset(
            ClipId(2),
            "b",
            secs(3),
            secs(1),
            Nanos::ZERO,
        ));
        seq.add_track(track).unwrap();
        assert_eq!(
            seq.add_transition(
                TrackId(1),
                ClipId(1),
                ClipId(2),
                TransitionKind::DipToBlack,
                secs(1)
            ),
            Err(EditError::NotAdjacent)
        );
        let mut seq2 = Sequence::new(SequenceId(2), "main", FrameRate::film());
        let mut track = Track::new(TrackId(1), "v1");
        track.clips.push(Clip::asset(
            ClipId(1),
            "a",
            secs(0),
            secs(2),
            Nanos::ZERO,
        ));
        track.clips.push(Clip::asset(
            ClipId(2),
            "b",
            secs(2),
            secs(1),
            Nanos::ZERO,
        ));
        seq2.add_track(track).unwrap();
        assert_eq!(
            seq2.add_transition(
                TrackId(1),
                ClipId(1),
                ClipId(2),
                TransitionKind::Wipe,
                secs(2)
            ),
            Err(EditError::InvalidTransition)
        );
        assert_eq!(
            seq2.add_transition(
                TrackId(1),
                ClipId(1),
                ClipId(2),
                TransitionKind::Wipe,
                Nanos::ZERO
            ),
            Err(EditError::InvalidTransition)
        );
    }

    #[test]
    fn nested_sequences_expand_deterministically() {
        let mut project = Project::new();
        let mut inner =
            Sequence::new(SequenceId(2), "inner", FrameRate::film());
        let mut itrack = Track::new(TrackId(1), "inner-v1");
        itrack.clips.push(Clip::asset(
            ClipId(1),
            "shot-a",
            secs(0),
            secs(2),
            Nanos::ZERO,
        ));
        itrack.clips.push(Clip::asset(
            ClipId(2),
            "shot-b",
            secs(2),
            secs(2),
            Nanos::ZERO,
        ));
        inner.add_track(itrack).unwrap();
        project.add_sequence(inner).unwrap();

        let mut outer =
            Sequence::new(SequenceId(1), "outer", FrameRate::film());
        let mut otrack = Track::new(TrackId(1), "outer-v1");
        let mut nested = Clip::new(
            ClipId(1),
            "inner-ref",
            ClipSource::Nested(SequenceId(2)),
            secs(10),
            secs(3),
        );
        nested.source_in = secs(1);
        otrack.clips.push(nested);
        otrack.clips.push(Clip::asset(
            ClipId(2),
            "tail",
            secs(20),
            secs(1),
            Nanos::ZERO,
        ));
        outer.add_track(otrack).unwrap();
        project.add_sequence(outer).unwrap();

        project.validate_nesting(SequenceId(1)).unwrap();
        let flat = project.expand_sequence(SequenceId(1)).unwrap();
        assert_eq!(flat.len(), 3);
        assert_eq!(flat[0].asset, "shot-a");
        // The window starts 1s into the nested sequence, so shot-a keeps 1s
        // starting at outer 10s.
        assert_eq!(flat[0].start, secs(10));
        assert_eq!(flat[0].duration, secs(1));
        assert_eq!(flat[0].depth, 1);
        assert_eq!(flat[1].asset, "shot-b");
        assert_eq!(flat[1].start, secs(11));
        assert_eq!(flat[1].duration, secs(2));
        assert_eq!(flat[2].asset, "tail");
        assert_eq!(flat[2].start, secs(20));
        assert_eq!(flat[2].depth, 0);
    }

    #[test]
    fn nesting_cycles_and_missing_refs_are_rejected() {
        let mut project = Project::new();
        let mut a = Sequence::new(SequenceId(1), "a", FrameRate::film());
        let mut track = Track::new(TrackId(1), "t");
        track.clips.push(Clip::new(
            ClipId(1),
            "ref",
            ClipSource::Nested(SequenceId(2)),
            Nanos::ZERO,
            secs(1),
        ));
        a.add_track(track).unwrap();
        project.add_sequence(a).unwrap();
        assert_eq!(
            project.validate_nesting(SequenceId(1)),
            Err(EditError::MissingNested(SequenceId(2)))
        );
        let mut b = Sequence::new(SequenceId(2), "b", FrameRate::film());
        let mut track = Track::new(TrackId(1), "t");
        track.clips.push(Clip::new(
            ClipId(1),
            "ref",
            ClipSource::Nested(SequenceId(1)),
            Nanos::ZERO,
            secs(1),
        ));
        b.add_track(track).unwrap();
        project.add_sequence(b).unwrap();
        assert_eq!(
            project.validate_nesting(SequenceId(1)),
            Err(EditError::NestedCycle(SequenceId(1)))
        );
        assert_eq!(
            project.expand_sequence(SequenceId(1)),
            Err(EditError::NestedCycle(SequenceId(1)))
        );
        assert_eq!(
            project.set_active(SequenceId(99)),
            Err(EditError::UnknownSequence(SequenceId(99)))
        );
        assert_eq!(
            project.add_sequence(Sequence::new(
                SequenceId(1),
                "dup",
                FrameRate::film()
            )),
            Err(EditError::DuplicateSequence(SequenceId(1)))
        );
    }

    #[test]
    fn project_sequence_lifecycle() {
        let mut project = Project::new();
        project
            .add_sequence(Sequence::new(SequenceId(1), "a", FrameRate::film()))
            .unwrap();
        assert_eq!(project.active, Some(SequenceId(1)));
        assert!(project.active_sequence().is_some());
        project
            .add_sequence(Sequence::new(SequenceId(2), "b", FrameRate::film()))
            .unwrap();
        project.set_active(SequenceId(2)).unwrap();
        assert_eq!(project.active_sequence().unwrap().name, "b");
        assert!(project.remove_sequence(SequenceId(2)).is_some());
        assert_eq!(project.active, Some(SequenceId(1)));
    }
}
