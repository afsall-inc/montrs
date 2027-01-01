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

//! Selection, commands and deterministic undo/redo history.
//!
//! Commands are explicit values; history stores whole-project snapshots so
//! undo and redo are exact inverses of every applied command, including
//! ripple operations and nested-sequence edits.

use super::{
    Clip, ClipId, EditError, MarkerId, Project, Sequence, SequenceId, TrackId,
    TransitionKind,
};
use crate::edit::{Edge, TransitionId};
use montrs_math::Nanos;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// Current clip selection, kept in a deterministic ordered set.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Selection {
    /// Selected clip IDs.
    pub clips: BTreeSet<ClipId>,
    /// Most recently selected clip, if any.
    pub active: Option<ClipId>,
}

impl Selection {
    /// An empty selection.
    pub fn new() -> Self {
        Self::default()
    }

    /// Select a clip and make it active.
    pub fn select(&mut self, id: ClipId) {
        self.clips.insert(id);
        self.active = Some(id);
    }

    /// Deselect a clip, moving `active` if needed.
    pub fn deselect(&mut self, id: ClipId) {
        self.clips.remove(&id);
        if self.active == Some(id) {
            self.active = self.clips.iter().next().copied();
        }
    }

    /// Toggle a clip; selecting makes it active.
    pub fn toggle(&mut self, id: ClipId) {
        if self.clips.contains(&id) {
            self.deselect(id);
        } else {
            self.select(id);
        }
    }

    /// Clear the selection.
    pub fn clear(&mut self) {
        self.clips.clear();
        self.active = None;
    }

    /// `true` when the clip is selected.
    pub fn contains(&self, id: ClipId) -> bool {
        self.clips.contains(&id)
    }

    /// Number of selected clips.
    pub fn len(&self) -> usize {
        self.clips.len()
    }

    /// `true` when nothing is selected.
    pub fn is_empty(&self) -> bool {
        self.clips.is_empty()
    }

    /// The active clip, if any.
    pub fn active(&self) -> Option<ClipId> {
        self.active
    }

    /// Replace the selection with every clip overlapping `[start, end)` in
    /// the supplied sequence, in deterministic track and clip order.
    pub fn select_in_range(
        &mut self,
        sequence: &Sequence,
        start: Nanos,
        end: Nanos,
    ) {
        self.clips.clear();
        for track in &sequence.tracks {
            for clip in &track.clips {
                if clip.overlaps(start, end) {
                    self.clips.insert(clip.id);
                }
            }
        }
        self.active = self.clips.iter().next().copied();
    }
}

/// A single reversible edit command applied to the active sequence.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EditCommand {
    /// Ripple-insert a clip.
    Insert {
        /// Target track.
        track: TrackId,
        /// Clip to insert.
        clip: Clip,
    },
    /// Overwrite a span with a clip.
    Overwrite {
        /// Target track.
        track: TrackId,
        /// Clip to place.
        clip: Clip,
    },
    /// Ripple-delete a clip.
    RippleDelete {
        /// Target track.
        track: TrackId,
        /// Clip to delete.
        clip: ClipId,
    },
    /// Split a clip at a time.
    Split {
        /// Target track.
        track: TrackId,
        /// Clip to split.
        clip: ClipId,
        /// Split time, strictly inside the clip.
        at: Nanos,
        /// ID of the new right-hand clip.
        new_id: ClipId,
    },
    /// Razor all clips spanning a time.
    Razor {
        /// Razor time.
        at: Nanos,
    },
    /// Trim one edge of a clip.
    Trim {
        /// Target track.
        track: TrackId,
        /// Clip to trim.
        clip: ClipId,
        /// Edge being moved.
        edge: Edge,
        /// New edge time.
        new_time: Nanos,
    },
    /// Trim the end of a clip and ripple later clips.
    RippleTrimEnd {
        /// Target track.
        track: TrackId,
        /// Clip to trim.
        clip: ClipId,
        /// New end time.
        new_end: Nanos,
    },
    /// Roll the cut between two adjacent clips.
    Roll {
        /// Target track.
        track: TrackId,
        /// Outgoing clip.
        left: ClipId,
        /// Incoming clip.
        right: ClipId,
        /// Signed nanosecond delta.
        delta: i64,
    },
    /// Slip a clip's source window.
    Slip {
        /// Target track.
        track: TrackId,
        /// Clip to slip.
        clip: ClipId,
        /// Signed nanosecond delta.
        delta: i64,
    },
    /// Slide a clip in time.
    Slide {
        /// Target track.
        track: TrackId,
        /// Clip to slide.
        clip: ClipId,
        /// Signed nanosecond delta.
        delta: i64,
    },
    /// Add a marker.
    AddMarker {
        /// Marker time.
        time: Nanos,
        /// Marker label.
        name: String,
    },
    /// Remove a marker.
    RemoveMarker {
        /// Marker ID.
        id: MarkerId,
    },
    /// Add a transition between adjacent clips.
    AddTransition {
        /// Target track.
        track: TrackId,
        /// Outgoing clip.
        from: ClipId,
        /// Incoming clip.
        to: ClipId,
        /// Transition kind.
        kind: TransitionKind,
        /// Transition duration.
        duration: Nanos,
    },
    /// Remove a transition.
    RemoveTransition {
        /// Target track.
        track: TrackId,
        /// Transition ID.
        id: TransitionId,
    },
    /// Change the locked and/or muted flags of a track.
    SetTrackFlags {
        /// Target track.
        track: TrackId,
        /// New locked state, if changing.
        locked: Option<bool>,
        /// New muted state, if changing.
        muted: Option<bool>,
    },
}

impl EditCommand {
    /// Apply the command to one sequence.
    pub fn apply(&self, sequence: &mut Sequence) -> Result<(), EditError> {
        match self {
            EditCommand::Insert { track, clip } => {
                sequence.insert(*track, clip.clone()).map(|_| ())
            }
            EditCommand::Overwrite { track, clip } => {
                sequence.overwrite(*track, clip.clone()).map(|_| ())
            }
            EditCommand::RippleDelete { track, clip } => {
                sequence.ripple_delete(*track, *clip).map(|_| ())
            }
            EditCommand::Split {
                track,
                clip,
                at,
                new_id,
            } => sequence.split(*track, *clip, *at, *new_id).map(|_| ()),
            EditCommand::Razor { at } => sequence.razor(*at).map(|_| ()),
            EditCommand::Trim {
                track,
                clip,
                edge,
                new_time,
            } => sequence.trim(*track, *clip, *edge, *new_time),
            EditCommand::RippleTrimEnd {
                track,
                clip,
                new_end,
            } => sequence.ripple_trim_end(*track, *clip, *new_end),
            EditCommand::Roll {
                track,
                left,
                right,
                delta,
            } => sequence.roll(*track, *left, *right, *delta),
            EditCommand::Slip { track, clip, delta } => {
                sequence.slip(*track, *clip, *delta)
            }
            EditCommand::Slide { track, clip, delta } => {
                sequence.slide(*track, *clip, *delta)
            }
            EditCommand::AddMarker { time, name } => {
                sequence.add_marker(*time, name.clone());
                Ok(())
            }
            EditCommand::RemoveMarker { id } => sequence
                .remove_marker(*id)
                .map(|_| ())
                .ok_or(EditError::UnknownClip(ClipId(id.0))),
            EditCommand::AddTransition {
                track,
                from,
                to,
                kind,
                duration,
            } => sequence
                .add_transition(*track, *from, *to, *kind, *duration)
                .map(|_| ()),
            EditCommand::RemoveTransition { track, id } => sequence
                .remove_transition(*track, *id)
                .map(|_| ())
                .ok_or(EditError::InvalidTransition),
            EditCommand::SetTrackFlags {
                track,
                locked,
                muted,
            } => {
                let track = sequence
                    .track_mut(*track)
                    .ok_or(EditError::UnknownTrack(*track))?;
                if let Some(locked) = locked {
                    track.locked = *locked;
                }
                if let Some(muted) = muted {
                    track.muted = *muted;
                }
                Ok(())
            }
        }
    }
}

/// Snapshot-based deterministic undo/redo history scoped to a project's
/// active sequence.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct History {
    undo: Vec<Project>,
    redo: Vec<Project>,
    limit: usize,
}

impl History {
    /// Create a history keeping at most `limit` undo steps (minimum 1).
    pub fn new(limit: usize) -> Self {
        Self {
            undo: Vec::new(),
            redo: Vec::new(),
            limit: limit.max(1),
        }
    }

    /// Maximum number of undo snapshots retained.
    pub fn limit(&self) -> usize {
        self.limit
    }

    /// Number of available undo steps.
    pub fn undo_len(&self) -> usize {
        self.undo.len()
    }

    /// Number of available redo steps.
    pub fn redo_len(&self) -> usize {
        self.redo.len()
    }

    /// `true` when an undo is available.
    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    /// `true` when a redo is available.
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    /// Apply a command to the active sequence, recording the previous
    /// project for undo on success. A failed command leaves the project and
    /// history untouched.
    pub fn apply(
        &mut self,
        project: &mut Project,
        command: EditCommand,
    ) -> Result<(), EditError> {
        let active = project
            .active
            .ok_or(EditError::UnknownSequence(SequenceId(0)))?;
        let mut next = project.clone();
        let sequence = next
            .sequence_mut(active)
            .ok_or(EditError::UnknownSequence(active))?;
        command.apply(sequence)?;
        next.sequence_mut(active)
            .ok_or(EditError::UnknownSequence(active))?;
        self.undo.push(project.clone());
        if self.undo.len() > self.limit {
            self.undo.remove(0);
        }
        self.redo.clear();
        *project = next;
        Ok(())
    }

    /// Undo the most recent command; returns `false` when nothing to undo.
    pub fn undo(&mut self, project: &mut Project) -> bool {
        let Some(previous) = self.undo.pop() else {
            return false;
        };
        self.redo.push(project.clone());
        *project = previous;
        true
    }

    /// Redo the most recently undone command; returns `false` when nothing
    /// to redo.
    pub fn redo(&mut self, project: &mut Project) -> bool {
        let Some(next) = self.redo.pop() else {
            return false;
        };
        self.undo.push(project.clone());
        *project = next;
        true
    }

    /// Forget all undo and redo snapshots.
    pub fn clear(&mut self) {
        self.undo.clear();
        self.redo.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::edit::{ClipSource, SequenceId, Track};
    use montrs_math::FrameRate;

    fn project() -> Project {
        let mut project = Project::new();
        let mut seq = Sequence::new(SequenceId(1), "main", FrameRate::film());
        seq.push_track(TrackId(1), "v1");
        project.add_sequence(seq).unwrap();
        project
    }

    fn asset(id: u64, start: u64, duration: u64) -> Clip {
        Clip::asset(
            ClipId(id),
            format!("a{id}"),
            Nanos(start),
            Nanos(duration),
            Nanos::ZERO,
        )
    }

    #[test]
    fn selection_tracks_active_and_range() {
        let mut selection = Selection::new();
        assert!(selection.is_empty());
        selection.select(ClipId(2));
        selection.select(ClipId(1));
        assert_eq!(selection.len(), 2);
        assert_eq!(selection.active(), Some(ClipId(1)));
        selection.toggle(ClipId(1));
        assert_eq!(selection.active(), Some(ClipId(2)));
        assert!(!selection.contains(ClipId(1)));
        selection.toggle(ClipId(3));
        assert_eq!(selection.active(), Some(ClipId(3)));
        selection.clear();
        assert!(selection.active().is_none());

        let mut seq = Sequence::new(SequenceId(1), "main", FrameRate::film());
        let mut track = Track::new(TrackId(1), "v1");
        track.clips.push(asset(1, 0, 10));
        track.clips.push(asset(2, 20, 10));
        seq.add_track(track).unwrap();
        selection.select_in_range(&seq, Nanos(5), Nanos(25));
        assert_eq!(selection.clips, BTreeSet::from([ClipId(1), ClipId(2)]));
    }

    #[test]
    fn undo_redo_restores_exact_documents() {
        let mut project = project();
        let mut history = History::new(8);
        let initial = project.clone();
        history
            .apply(
                &mut project,
                EditCommand::Insert {
                    track: TrackId(1),
                    clip: asset(1, 0, 10),
                },
            )
            .unwrap();
        let after_insert = project.clone();
        history
            .apply(
                &mut project,
                EditCommand::Insert {
                    track: TrackId(1),
                    clip: asset(2, 5, 10),
                },
            )
            .unwrap();
        assert_eq!(history.undo_len(), 2);
        assert!(history.undo(&mut project));
        assert_eq!(project, after_insert);
        assert!(history.can_redo());
        assert!(history.redo(&mut project));
        assert_eq!(history.redo_len(), 0);
        assert!(history.undo(&mut project));
        assert_eq!(project, after_insert);
        assert!(history.undo(&mut project));
        assert_eq!(project, initial);
        assert!(!history.undo(&mut project));

        // A new command clears the redo stack.
        history.redo(&mut project);
        assert!(history.can_redo());
        history
            .apply(
                &mut project,
                EditCommand::AddMarker {
                    time: Nanos(1),
                    name: "mark".to_string(),
                },
            )
            .unwrap();
        assert!(!history.can_redo());
        assert!(!history.redo(&mut project));
        // Undo the marker.
        assert!(history.undo(&mut project));
        assert_eq!(project, after_insert);
    }

    #[test]
    fn failed_command_does_not_change_history() {
        let mut project = project();
        let mut history = History::new(4);
        let before = project.clone();
        let result = history.apply(
            &mut project,
            EditCommand::RippleDelete {
                track: TrackId(1),
                clip: ClipId(99),
            },
        );
        assert_eq!(result, Err(EditError::UnknownClip(ClipId(99))));
        assert_eq!(project, before);
        assert!(!history.can_undo());
        assert!(!history.can_redo());
    }

    #[test]
    fn history_limit_drops_oldest_snapshots() {
        let mut project = project();
        let mut history = History::new(2);
        for i in 1..=4u64 {
            history
                .apply(
                    &mut project,
                    EditCommand::Insert {
                        track: TrackId(1),
                        clip: asset(i, i * 10, 5),
                    },
                )
                .unwrap();
        }
        assert_eq!(history.undo_len(), 2);
        while history.undo(&mut project) {}
        let seq = project.active_sequence().unwrap();
        // Only the last two undo steps survive, so clips 1 and 2 remain.
        assert_eq!(seq.track(TrackId(1)).unwrap().clips.len(), 2);
    }

    #[test]
    fn commands_cover_flags_transitions_and_markers() {
        let mut project = project();
        let mut history = History::new(16);
        history
            .apply(
                &mut project,
                EditCommand::Insert {
                    track: TrackId(1),
                    clip: asset(1, 0, 10),
                },
            )
            .unwrap();
        history
            .apply(
                &mut project,
                EditCommand::Overwrite {
                    track: TrackId(1),
                    clip: asset(2, 10, 10),
                },
            )
            .unwrap();
        history
            .apply(
                &mut project,
                EditCommand::SetTrackFlags {
                    track: TrackId(1),
                    locked: Some(true),
                    muted: Some(true),
                },
            )
            .unwrap();
        history
            .apply(
                &mut project,
                EditCommand::AddTransition {
                    track: TrackId(1),
                    from: ClipId(1),
                    to: ClipId(2),
                    kind: TransitionKind::CrossDissolve,
                    duration: Nanos(2),
                },
            )
            .unwrap();
        let id = {
            let seq = project.active_sequence().unwrap();
            let track = seq.track(TrackId(1)).unwrap();
            assert!(track.locked && track.muted);
            assert_eq!(track.transitions.len(), 1);
            track.transitions[0].id
        };
        history
            .apply(
                &mut project,
                EditCommand::RemoveTransition {
                    track: TrackId(1),
                    id,
                },
            )
            .unwrap();
        assert!(
            project
                .active_sequence()
                .unwrap()
                .track(TrackId(1))
                .unwrap()
                .transitions
                .is_empty()
        );
        assert!(history.undo(&mut project));
        assert_eq!(
            project
                .active_sequence()
                .unwrap()
                .track(TrackId(1))
                .unwrap()
                .transitions
                .len(),
            1
        );
        history
            .apply(
                &mut project,
                EditCommand::AddMarker {
                    time: Nanos(4),
                    name: "m".to_string(),
                },
            )
            .unwrap();
        let marker = project.active_sequence().unwrap().markers[0].id;
        history
            .apply(&mut project, EditCommand::RemoveMarker { id: marker })
            .unwrap();
        assert!(project.active_sequence().unwrap().markers.is_empty());
        assert_eq!(
            history
                .apply(&mut project, EditCommand::RemoveMarker { id: marker }),
            Err(EditError::UnknownClip(ClipId(marker.0)))
        );
        history.clear();
        assert!(!history.can_undo() && !history.can_redo());
        let _ = ClipSource::Asset(String::new());
    }
}
