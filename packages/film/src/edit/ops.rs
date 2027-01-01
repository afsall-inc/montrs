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

//! Structural editing operations on sequences and tracks.
//!
//! Every operation validates its inputs, keeps clip lists sorted by
//! `(start, id)` and never panics on degenerate input.

use super::{Clip, ClipId, Edge, EditError, Sequence, Track, TrackId};
use montrs_math::{FrameRate, Nanos};

/// A clip flattened out of a nested sequence.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FlatClip {
    /// Track holding the original clip (inside its own sequence).
    pub track: TrackId,
    /// Original clip identifier.
    pub clip: ClipId,
    /// Asset name.
    pub asset: String,
    /// Start time on the top-level timeline.
    pub start: Nanos,
    /// Duration on the top-level timeline.
    pub duration: Nanos,
    /// Nesting depth (`0` for a top-level asset clip).
    pub depth: u32,
}

fn offset_time(base: Nanos, delta: i64) -> Option<Nanos> {
    if delta >= 0 {
        base.0.checked_add(delta as u64).map(Nanos)
    } else {
        base.0.checked_sub(delta.unsigned_abs()).map(Nanos)
    }
}

/// Snap `time` to the nearest frame boundary of `rate`; ties resolve to the
/// earlier frame.
pub fn snap_frame(rate: FrameRate, time: Nanos) -> Nanos {
    if rate.rate.num() == 0 {
        return time;
    }
    let index = rate.frame_index(time);
    let start = rate.frame_time(index);
    let next = rate.frame_time(index.saturating_add(1));
    if next.0 <= start.0 {
        return start;
    }
    if time.0.saturating_sub(start.0) <= next.0.saturating_sub(time.0) {
        start
    } else {
        next
    }
}

/// Snap to the nearest candidate (clip edges, markers, markers and zero
/// supplied by `candidates`) within `threshold`; ties resolve to the earlier
/// time, and when no candidate is close enough the frame-snapped time wins.
pub fn snap_to_markers(
    rate: FrameRate,
    time: Nanos,
    candidates: &[Nanos],
    threshold: Nanos,
) -> Nanos {
    let mut best: Option<(u64, Nanos)> = None;
    let mut consider = |candidate: Nanos| {
        let distance = time.0.abs_diff(candidate.0);
        if distance > threshold.0 {
            return;
        }
        match best {
            Some((best_distance, best_time))
                if best_distance < distance
                    || (best_distance == distance
                        && best_time <= candidate) => {}
            _ => best = Some((distance, candidate)),
        }
    };
    consider(Nanos::ZERO);
    for &candidate in candidates {
        consider(candidate);
    }
    best.map(|(_, candidate)| candidate)
        .unwrap_or_else(|| snap_frame(rate, time))
}

/// Build the right-hand half of `original` when split at `at`.
fn split_data(original: &Clip, at: Nanos, new_id: ClipId) -> Clip {
    let consumed = at.saturating_sub(original.start);
    Clip {
        id: new_id,
        name: original.name.clone(),
        source: original.source.clone(),
        start: at,
        duration: original.end().saturating_sub(at),
        source_in: original.source_in.saturating_add(consumed),
        enabled: original.enabled,
    }
}

fn ensure_unique(track: &Track, id: ClipId) -> Result<(), EditError> {
    if track.clips.iter().any(|clip| clip.id == id) {
        return Err(EditError::DuplicateClip(id));
    }
    Ok(())
}

fn insert_into(track: &mut Track, clip: Clip) -> Result<ClipId, EditError> {
    if clip.duration.0 == 0 {
        return Err(EditError::ZeroDuration);
    }
    ensure_unique(track, clip.id)?;
    let at = clip.start;
    let mut next_id = track
        .clips
        .iter()
        .map(|existing| existing.id.0)
        .max()
        .unwrap_or(0)
        .saturating_add(1);
    if let Some(pos) = track
        .clips
        .iter()
        .position(|existing| existing.start < at && at < existing.end())
    {
        let original = track.clips[pos].clone();
        if ClipId(next_id) == clip.id {
            next_id = next_id.saturating_add(1);
        }
        let right = split_data(&original, at, ClipId(next_id));
        let left_duration = at.saturating_sub(original.start);
        track.clips[pos].duration = left_duration;
        track.clips.push(right);
    }
    let duration = clip.duration;
    for existing in &mut track.clips {
        if existing.start >= at {
            existing.start = existing.start.saturating_add(duration);
        }
    }
    let id = clip.id;
    track.clips.push(clip);
    track.sort();
    track.prune_transitions();
    Ok(id)
}

fn overwrite_into(track: &mut Track, clip: Clip) -> Result<ClipId, EditError> {
    if clip.duration.0 == 0 {
        return Err(EditError::ZeroDuration);
    }
    ensure_unique(track, clip.id)?;
    let start = clip.start;
    let end = start.saturating_add(clip.duration);
    let mut next_id = track
        .clips
        .iter()
        .map(|existing| existing.id.0)
        .max()
        .unwrap_or(0)
        .saturating_add(1);
    let mut kept = Vec::with_capacity(track.clips.len() + 1);
    for existing in track.clips.drain(..) {
        let e_start = existing.start;
        let e_end = existing.end();
        if e_end <= start || e_start >= end {
            kept.push(existing);
            continue;
        }
        if e_start < start {
            let mut head = existing.clone();
            head.duration = start.saturating_sub(e_start);
            kept.push(head);
        }
        if e_end > end {
            let mut tail = existing.clone();
            let consumed = end.saturating_sub(e_start);
            tail.start = end;
            tail.source_in = existing.source_in.saturating_add(consumed);
            tail.duration = e_end.saturating_sub(end);
            if e_start < start {
                if ClipId(next_id) == clip.id {
                    next_id = next_id.saturating_add(1);
                }
                tail.id = ClipId(next_id);
                next_id = next_id.saturating_add(1);
            }
            kept.push(tail);
        }
    }
    let id = clip.id;
    kept.push(clip);
    track.clips = kept;
    track.sort();
    track.prune_transitions();
    Ok(id)
}

fn split_into(
    track: &mut Track,
    clip_id: ClipId,
    at: Nanos,
    new_id: ClipId,
) -> Result<ClipId, EditError> {
    ensure_unique(track, new_id)?;
    let pos = track
        .clips
        .iter()
        .position(|clip| clip.id == clip_id)
        .ok_or(EditError::UnknownClip(clip_id))?;
    let original = track.clips[pos].clone();
    if at <= original.start || at >= original.end() {
        return Err(EditError::OutsideClip(at));
    }
    let right = split_data(&original, at, new_id);
    track.clips[pos].duration = at.saturating_sub(original.start);
    track.clips.push(right);
    track.sort();
    track.prune_transitions();
    Ok(new_id)
}

fn trim_into(
    track: &mut Track,
    clip_id: ClipId,
    edge: Edge,
    new_time: Nanos,
) -> Result<(), EditError> {
    let pos = track
        .clips
        .iter()
        .position(|clip| clip.id == clip_id)
        .ok_or(EditError::UnknownClip(clip_id))?;
    let original = track.clips[pos].clone();
    let old_end = original.end();
    let mut updated = original.clone();
    match edge {
        Edge::Start => {
            if new_time >= old_end {
                return Err(EditError::OutsideClip(new_time));
            }
            let delta = new_time.0 as i128 - original.start.0 as i128;
            let new_source = original.source_in.0 as i128 + delta;
            if new_source < 0 || new_source > u64::MAX as i128 {
                return Err(EditError::TimeOverflow);
            }
            if new_time < original.start {
                for other in &track.clips {
                    if other.id != clip_id
                        && other.end() > new_time
                        && other.start < original.start
                    {
                        return Err(EditError::OutsideClip(new_time));
                    }
                }
            }
            updated.start = new_time;
            updated.source_in = Nanos(new_source as u64);
            updated.duration = old_end.saturating_sub(new_time);
        }
        Edge::End => {
            if new_time <= original.start {
                return Err(EditError::OutsideClip(new_time));
            }
            for other in &track.clips {
                if other.id != clip_id
                    && other.start > original.start
                    && other.start < new_time
                {
                    return Err(EditError::OutsideClip(new_time));
                }
            }
            updated.duration = new_time.saturating_sub(original.start);
        }
    }
    track.clips[pos] = updated;
    track.sort();
    track.prune_transitions();
    Ok(())
}

fn ripple_trim_end_into(
    track: &mut Track,
    clip_id: ClipId,
    new_end: Nanos,
) -> Result<(), EditError> {
    let pos = track
        .clips
        .iter()
        .position(|clip| clip.id == clip_id)
        .ok_or(EditError::UnknownClip(clip_id))?;
    let original = track.clips[pos].clone();
    if new_end <= original.start {
        return Err(EditError::OutsideClip(new_end));
    }
    let old_end = original.end();
    let delta = new_end.0 as i128 - old_end.0 as i128;
    for (index, other) in track.clips.iter_mut().enumerate() {
        if index == pos {
            continue;
        }
        if other.start >= old_end {
            let shifted = other.start.0 as i128 + delta;
            if shifted < 0 || shifted > u64::MAX as i128 {
                return Err(EditError::TimeOverflow);
            }
            other.start = Nanos(shifted as u64);
        }
    }
    track.clips[pos].duration = new_end.saturating_sub(original.start);
    track.sort();
    track.prune_transitions();
    Ok(())
}

fn ripple_delete_into(
    track: &mut Track,
    clip_id: ClipId,
) -> Result<Clip, EditError> {
    let index = track
        .clips
        .iter()
        .position(|clip| clip.id == clip_id)
        .ok_or(EditError::UnknownClip(clip_id))?;
    let removed = track.clips.remove(index);
    let duration = removed.duration;
    for other in &mut track.clips {
        if other.start >= removed.start {
            other.start = other.start.saturating_sub(duration);
        }
    }
    track.sort();
    track.prune_transitions();
    Ok(removed)
}

fn slip_into(
    track: &mut Track,
    clip_id: ClipId,
    delta: i64,
) -> Result<(), EditError> {
    let clip = track
        .clips
        .iter_mut()
        .find(|clip| clip.id == clip_id)
        .ok_or(EditError::UnknownClip(clip_id))?;
    clip.source_in =
        offset_time(clip.source_in, delta).ok_or(EditError::TimeOverflow)?;
    Ok(())
}

fn roll_into(
    track: &mut Track,
    left_id: ClipId,
    right_id: ClipId,
    delta: i64,
) -> Result<(), EditError> {
    let left_pos = track
        .clips
        .iter()
        .position(|clip| clip.id == left_id)
        .ok_or(EditError::UnknownClip(left_id))?;
    let right_pos = track
        .clips
        .iter()
        .position(|clip| clip.id == right_id)
        .ok_or(EditError::UnknownClip(right_id))?;
    let left = track.clips[left_pos].clone();
    let right = track.clips[right_pos].clone();
    if left.end() != right.start || left.start >= right.start {
        return Err(EditError::NotAdjacent);
    }
    let boundary =
        offset_time(left.end(), delta).ok_or(EditError::TimeOverflow)?;
    if boundary <= left.start || boundary >= right.end() {
        return Err(EditError::OutsideClip(boundary));
    }
    let new_source_in =
        offset_time(right.source_in, delta).ok_or(EditError::TimeOverflow)?;
    track.clips[left_pos].duration = boundary.saturating_sub(left.start);
    let right_mut = &mut track.clips[right_pos];
    right_mut.start = boundary;
    right_mut.duration = right.end().saturating_sub(boundary);
    right_mut.source_in = new_source_in;
    track.sort();
    track.prune_transitions();
    Ok(())
}

fn slide_into(
    track: &mut Track,
    clip_id: ClipId,
    delta: i64,
) -> Result<(), EditError> {
    track.sort();
    let pos = track
        .clips
        .iter()
        .position(|clip| clip.id == clip_id)
        .ok_or(EditError::UnknownClip(clip_id))?;
    let clip = track.clips[pos].clone();
    let new_start =
        offset_time(clip.start, delta).ok_or(EditError::TimeOverflow)?;
    let new_end = new_start
        .0
        .checked_add(clip.duration.0)
        .map(Nanos)
        .ok_or(EditError::TimeOverflow)?;
    let old_start = clip.start;
    let old_end = clip.end();

    let prev = pos.checked_sub(1).map(|index| track.clips[index].clone());
    let next = track.clips.get(pos + 1).cloned();

    let mut new_prev = prev.clone();
    let mut new_next = next.clone();
    if let Some(prev_clip) = &prev {
        if prev_clip.end() == old_start {
            if new_start <= prev_clip.start {
                return Err(EditError::OutsideClip(new_start));
            }
            if let Some(updated) = new_prev.as_mut() {
                updated.duration = new_start.saturating_sub(prev_clip.start);
            }
        } else if new_start < prev_clip.end() {
            return Err(EditError::OutsideClip(new_start));
        }
    }
    if let Some(next_clip) = &next {
        if next_clip.start == old_end {
            if new_end >= next_clip.end() {
                return Err(EditError::OutsideClip(new_end));
            }
            let new_source = offset_time(next_clip.source_in, delta)
                .ok_or(EditError::TimeOverflow)?;
            if let Some(updated) = new_next.as_mut() {
                updated.start = new_end;
                updated.duration = next_clip.end().saturating_sub(new_end);
                updated.source_in = new_source;
            }
        } else if new_end > next_clip.start {
            return Err(EditError::OutsideClip(new_end));
        }
    }

    if let Some(updated) = new_prev
        && let Some(slot) = track.clips.get_mut(pos.wrapping_sub(1))
        && pos > 0
        && updated.id == slot.id
    {
        *slot = updated;
    }
    if let Some(updated) = new_next
        && let Some(slot) = track.clips.get_mut(pos + 1)
    {
        *slot = updated;
    }
    track.clips[pos].start = new_start;
    track.sort();
    track.prune_transitions();
    Ok(())
}

impl Sequence {
    /// Ripple-insert `clip` on `track` at `clip.start`, shifting everything
    /// at or after the insertion point right by `clip.duration`.
    pub fn insert(
        &mut self,
        track: TrackId,
        clip: Clip,
    ) -> Result<ClipId, EditError> {
        let track = self
            .track_mut(track)
            .ok_or(EditError::UnknownTrack(track))?;
        insert_into(track, clip)
    }

    /// Overwrite the span `[clip.start, clip.end())` on `track`, trimming,
    /// splitting or removing whatever was underneath.
    pub fn overwrite(
        &mut self,
        track: TrackId,
        clip: Clip,
    ) -> Result<ClipId, EditError> {
        let track = self
            .track_mut(track)
            .ok_or(EditError::UnknownTrack(track))?;
        overwrite_into(track, clip)
    }

    /// Remove a clip and ripple everything after it left by its duration.
    pub fn ripple_delete(
        &mut self,
        track: TrackId,
        clip: ClipId,
    ) -> Result<Clip, EditError> {
        let track = self
            .track_mut(track)
            .ok_or(EditError::UnknownTrack(track))?;
        ripple_delete_into(track, clip)
    }

    /// Split a clip at `at`, creating `new_id` as the right-hand clip.
    pub fn split(
        &mut self,
        track: TrackId,
        clip: ClipId,
        at: Nanos,
        new_id: ClipId,
    ) -> Result<ClipId, EditError> {
        let track = self
            .track_mut(track)
            .ok_or(EditError::UnknownTrack(track))?;
        split_into(track, clip, at, new_id)
    }

    /// Split every clip spanning `at` across every track, using
    /// deterministic generated IDs. Returns the new right-hand clip IDs in
    /// track and clip order.
    pub fn razor(&mut self, at: Nanos) -> Result<Vec<ClipId>, EditError> {
        let mut created = Vec::new();
        let mut next_id = self.next_clip_id().0.max(1);
        for track in &mut self.tracks {
            let targets: Vec<ClipId> = track
                .clips
                .iter()
                .filter(|clip| clip.start < at && at < clip.end())
                .map(|clip| clip.id)
                .collect();
            for clip_id in targets {
                if track.clips.iter().any(|clip| clip.id.0 == next_id) {
                    next_id = next_id.saturating_add(1);
                }
                let new_id = ClipId(next_id);
                next_id = next_id.saturating_add(1);
                split_into(track, clip_id, at, new_id)?;
                created.push(new_id);
            }
        }
        Ok(created)
    }

    /// Trim one edge of a clip to `new_time`.
    pub fn trim(
        &mut self,
        track: TrackId,
        clip: ClipId,
        edge: Edge,
        new_time: Nanos,
    ) -> Result<(), EditError> {
        let track = self
            .track_mut(track)
            .ok_or(EditError::UnknownTrack(track))?;
        trim_into(track, clip, edge, new_time)
    }

    /// Trim the end of a clip to `new_end` and ripple later clips by the
    /// duration change.
    pub fn ripple_trim_end(
        &mut self,
        track: TrackId,
        clip: ClipId,
        new_end: Nanos,
    ) -> Result<(), EditError> {
        let track = self
            .track_mut(track)
            .ok_or(EditError::UnknownTrack(track))?;
        ripple_trim_end_into(track, clip, new_end)
    }

    /// Slip a clip's source window by a signed nanosecond delta without
    /// moving it on the timeline.
    pub fn slip(
        &mut self,
        track: TrackId,
        clip: ClipId,
        delta: i64,
    ) -> Result<(), EditError> {
        let track = self
            .track_mut(track)
            .ok_or(EditError::UnknownTrack(track))?;
        slip_into(track, clip, delta)
    }

    /// Roll the shared cut between two adjacent clips by a signed delta.
    pub fn roll(
        &mut self,
        track: TrackId,
        left: ClipId,
        right: ClipId,
        delta: i64,
    ) -> Result<(), EditError> {
        let track = self
            .track_mut(track)
            .ok_or(EditError::UnknownTrack(track))?;
        roll_into(track, left, right, delta)
    }

    /// Slide a clip by a signed delta, extending the previous adjacent clip
    /// and consuming the head of the next adjacent clip.
    pub fn slide(
        &mut self,
        track: TrackId,
        clip: ClipId,
        delta: i64,
    ) -> Result<(), EditError> {
        let track = self
            .track_mut(track)
            .ok_or(EditError::UnknownTrack(track))?;
        slide_into(track, clip, delta)
    }

    /// Snap `time` to the nearest frame boundary of this sequence's rate.
    pub fn snap(&self, time: Nanos) -> Nanos {
        snap_frame(self.rate, time)
    }

    /// Snap with magnetism: candidate clip edges, markers and zero win within
    /// `threshold`; otherwise the frame-snapped time is returned.
    pub fn snap_magnetic(&self, time: Nanos, threshold: Nanos) -> Nanos {
        let mut candidates = Vec::new();
        for track in &self.tracks {
            for clip in &track.clips {
                candidates.push(clip.start);
                candidates.push(clip.end());
            }
        }
        for marker in &self.markers {
            candidates.push(marker.time);
        }
        candidates.sort();
        candidates.dedup();
        snap_to_markers(self.rate, time, &candidates, threshold)
    }

    /// IDs of clips overlapping `[start, end)`, in track and clip order.
    pub fn clips_in_range(&self, start: Nanos, end: Nanos) -> Vec<ClipId> {
        let mut out = Vec::new();
        for track in &self.tracks {
            for clip in &track.clips {
                if clip.overlaps(start, end) {
                    out.push(clip.id);
                }
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::edit::{ClipId, SequenceId, Track};
    use montrs_math::FrameRate;

    fn ms(n: u64) -> Nanos {
        Nanos(n * 1_000_000)
    }

    fn seq_with(clips: &[(u64, u64, u64)]) -> Sequence {
        let mut seq = Sequence::new(SequenceId(1), "main", FrameRate::film());
        let mut track = Track::new(TrackId(1), "v1");
        for &(id, start, dur) in clips {
            track.clips.push(Clip::asset(
                ClipId(id),
                format!("a{id}"),
                ms(start),
                ms(dur),
                Nanos::ZERO,
            ));
        }
        track.sort();
        seq.add_track(track).unwrap();
        seq
    }

    fn spans(seq: &Sequence) -> Vec<(u64, u64, u64)> {
        seq.track(TrackId(1))
            .unwrap()
            .clips
            .iter()
            .map(|c| (c.id.0, c.start.0 / 1_000_000, c.duration.0 / 1_000_000))
            .collect()
    }

    #[test]
    fn insert_ripples_and_splits_spanning_clip() {
        let mut seq = seq_with(&[(1, 0, 100), (2, 200, 100)]);
        seq.insert(
            TrackId(1),
            Clip::asset(ClipId(10), "new", ms(50), ms(30), Nanos::ZERO),
        )
        .unwrap();
        // Clip 1 splits at 50: left [0,50), new [50,80), right [80,130) with
        // advanced source_in, clip 2 shifts to 230.
        let track = seq.track(TrackId(1)).unwrap();
        let c1 = track.clip(ClipId(1)).unwrap();
        assert_eq!(c1.start, ms(0));
        assert_eq!(c1.duration, ms(50));
        let right = track.clip(ClipId(3)).unwrap();
        assert_eq!(right.start, ms(80));
        assert_eq!(right.duration, ms(50));
        assert_eq!(right.source_in, ms(50));
        assert_eq!(track.clip(ClipId(10)).unwrap().start, ms(50));
        assert_eq!(track.clip(ClipId(2)).unwrap().start, ms(230));
        seq.validate().unwrap();
    }

    #[test]
    fn overwrite_trims_and_splits() {
        let mut seq = seq_with(&[(1, 0, 100), (2, 200, 100)]);
        seq.overwrite(
            TrackId(1),
            Clip::asset(ClipId(9), "new", ms(50), ms(200), Nanos::ZERO),
        )
        .unwrap();
        // Clip 1 keeps head [0,50), clip 2 keeps tail [250,300).
        assert_eq!(spans(&seq), vec![(1, 0, 50), (9, 50, 200), (2, 250, 50)]);
        let track = seq.track(TrackId(1)).unwrap();
        assert_eq!(track.clip(ClipId(2)).unwrap().source_in, ms(50));
        seq.validate().unwrap();

        // A clip spanning the whole of another splits it into two IDs.
        let mut seq2 = seq_with(&[(1, 0, 100)]);
        seq2.overwrite(
            TrackId(1),
            Clip::asset(ClipId(5), "mid", ms(40), ms(20), Nanos::ZERO),
        )
        .unwrap();
        assert_eq!(spans(&seq2), vec![(1, 0, 40), (5, 40, 20), (2, 60, 40)]);
        seq2.validate().unwrap();
    }

    #[test]
    fn split_razor_and_trim() {
        let mut seq = seq_with(&[(1, 0, 100), (2, 200, 100)]);
        seq.split(TrackId(1), ClipId(1), ms(40), ClipId(3)).unwrap();
        assert_eq!(spans(&seq), vec![(1, 0, 40), (3, 40, 60), (2, 200, 100)]);
        let right = seq.track(TrackId(1)).unwrap().clip(ClipId(3)).unwrap();
        assert_eq!(right.source_in, ms(40));
        assert_eq!(
            seq.split(TrackId(1), ClipId(1), ms(40), ClipId(4)),
            Err(EditError::OutsideClip(ms(40)))
        );
        assert_eq!(
            seq.split(TrackId(1), ClipId(1), ms(20), ClipId(3)),
            Err(EditError::DuplicateClip(ClipId(3)))
        );

        let created = seq.razor(ms(70)).unwrap();
        assert_eq!(created, vec![ClipId(4)]);
        assert_eq!(spans(&seq)[1..3], [(3, 40, 30), (4, 70, 30)]);
        seq.validate().unwrap();

        // Trim end of clip 1 shorter, then start forward.
        seq.trim(TrackId(1), ClipId(1), Edge::End, ms(30)).unwrap();
        assert_eq!(spans(&seq)[0], (1, 0, 30));
        seq.trim(TrackId(1), ClipId(3), Edge::Start, ms(50))
            .unwrap();
        let c3 = seq.track(TrackId(1)).unwrap().clip(ClipId(3)).unwrap();
        assert_eq!(c3.start, ms(50));
        assert_eq!(c3.duration, ms(20));
        // Extending the start earlier requires available source_in.
        seq.trim(TrackId(1), ClipId(3), Edge::Start, ms(40))
            .unwrap();
        let c3 = seq.track(TrackId(1)).unwrap().clip(ClipId(3)).unwrap();
        assert_eq!(c3.source_in, ms(40));
        assert!(seq.trim(TrackId(1), ClipId(3), Edge::Start, ms(0)).is_err());
        seq.validate().unwrap();
    }

    #[test]
    fn ripple_delete_and_ripple_trim() {
        let mut seq = seq_with(&[(1, 0, 100), (2, 100, 100), (3, 200, 100)]);
        let removed = seq.ripple_delete(TrackId(1), ClipId(2)).unwrap();
        assert_eq!(removed.id, ClipId(2));
        assert_eq!(spans(&seq), vec![(1, 0, 100), (3, 100, 100)]);
        seq.ripple_trim_end(TrackId(1), ClipId(1), ms(150)).unwrap();
        assert_eq!(spans(&seq), vec![(1, 0, 150), (3, 150, 100)]);
        seq.ripple_trim_end(TrackId(1), ClipId(1), ms(50)).unwrap();
        assert_eq!(spans(&seq), vec![(1, 0, 50), (3, 50, 100)]);
        seq.validate().unwrap();
    }

    #[test]
    fn slip_roll_and_slide() {
        let mut seq = seq_with(&[(1, 0, 100), (2, 100, 100), (3, 200, 100)]);
        // Slip clip 2 forward by 10ms.
        seq.slip(TrackId(1), ClipId(2), 10_000_000).unwrap();
        assert_eq!(
            seq.track(TrackId(1))
                .unwrap()
                .clip(ClipId(2))
                .unwrap()
                .source_in,
            ms(10)
        );
        assert_eq!(
            seq.slip(TrackId(1), ClipId(2), -11_000_000),
            Err(EditError::TimeOverflow)
        );
        // Roll the cut between clips 2 and 3 later by 20ms.
        seq.roll(TrackId(1), ClipId(2), ClipId(3), 20_000_000)
            .unwrap();
        assert_eq!(spans(&seq), vec![(1, 0, 100), (2, 100, 120), (3, 220, 80)]);
        let c3 = seq.track(TrackId(1)).unwrap().clip(ClipId(3)).unwrap();
        assert_eq!(c3.source_in, ms(20));
        assert!(
            seq.roll(TrackId(1), ClipId(2), ClipId(3), 1_000_000_000)
                .is_err()
        );
        assert_eq!(
            seq.roll(TrackId(1), ClipId(1), ClipId(3), 10),
            Err(EditError::NotAdjacent)
        );
        seq.validate().unwrap();

        // Slide clip 2 later by 20ms: clip 1 extends, clip 3 shrinks.
        seq.slide(TrackId(1), ClipId(2), 20_000_000).unwrap();
        assert_eq!(spans(&seq), vec![(1, 0, 120), (2, 120, 120), (3, 240, 60)]);
        assert!(seq.slide(TrackId(1), ClipId(2), 1_000_000_000).is_err());
        assert!(seq.slide(TrackId(1), ClipId(2), -1_000_000_000).is_err());
        seq.validate().unwrap();
        // Slide earlier restores the boundaries.
        seq.slide(TrackId(1), ClipId(2), -20_000_000).unwrap();
        assert_eq!(spans(&seq), vec![(1, 0, 100), (2, 100, 120), (3, 220, 80)]);
    }

    #[test]
    fn snapping_uses_frames_and_magnets() {
        let rate = FrameRate::film();
        assert_eq!(snap_frame(rate, Nanos(1_000_000)), Nanos::ZERO);
        assert_eq!(snap_frame(rate, Nanos(40_000_000)), rate.frame_time(1));
        assert_eq!(
            snap_frame(rate, Nanos(rate.frame_time(1).0 - 1)),
            rate.frame_time(1)
        );
        assert_eq!(snap_frame(rate, Nanos(1)), Nanos::ZERO);
        assert_eq!(
            snap_frame(rate, Nanos(rate.frame_time(1).0 + 1)),
            rate.frame_time(1)
        );
        // Ties resolve to the earlier frame.
        let mid = Nanos(rate.frame_time(1).0 / 2);
        assert_eq!(snap_frame(rate, mid), Nanos::ZERO);

        let mut seq = seq_with(&[(1, 0, 100)]);
        seq.add_marker(ms(53), "m");
        // Near marker at 53ms within 5ms threshold.
        assert_eq!(seq.snap_magnetic(ms(50), ms(5)), ms(53));
        // Without magnet, snaps to nearest 1/24 s frame (~41.67ms).
        assert_eq!(seq.snap(ms(50)), rate.frame_time(1));
        // Far from all markers falls back to frame snapping.
        let far = seq.snap_magnetic(ms(500), ms(1));
        assert_eq!(far, snap_frame(rate, ms(500)));
    }

    #[test]
    fn clips_in_range_lists_overlaps() {
        let seq = seq_with(&[(1, 0, 100), (2, 100, 100), (3, 200, 100)]);
        assert_eq!(
            seq.clips_in_range(ms(50), ms(150)),
            vec![ClipId(1), ClipId(2)]
        );
        assert!(seq.clips_in_range(ms(150), ms(150)).is_empty());
    }

    #[test]
    fn insert_and_overwrite_validate_inputs() {
        let mut seq = seq_with(&[(1, 0, 100)]);
        assert_eq!(
            seq.insert(
                TrackId(1),
                Clip::asset(ClipId(2), "zero", ms(0), Nanos::ZERO, Nanos::ZERO)
            ),
            Err(EditError::ZeroDuration)
        );
        assert_eq!(
            seq.overwrite(
                TrackId(1),
                Clip::asset(ClipId(1), "dup", ms(0), ms(10), Nanos::ZERO)
            ),
            Err(EditError::DuplicateClip(ClipId(1)))
        );
        assert_eq!(
            seq.insert(
                TrackId(99),
                Clip::asset(ClipId(2), "x", ms(0), ms(10), Nanos::ZERO)
            ),
            Err(EditError::UnknownTrack(TrackId(99)))
        );
        assert_eq!(
            seq.ripple_delete(TrackId(1), ClipId(9)),
            Err(EditError::UnknownClip(ClipId(9)))
        );
    }
}
