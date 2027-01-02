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

//! Render QA: per-frame checks for black frames, frozen frames, exposure
//! clipping, metadata (colour-space/depth/dimension) mismatches, timeline
//! frame drops/gaps and audio silence/clipping.
//!
//! Reports are deterministic value types: issues are sorted by frame index,
//! then kind, then message, and thresholds are explicit configuration so the
//! same frames always produce the same report.

use crate::{audio::AudioBuffer, codec::ColorSpace, timeline::Frame};
use montrs_math::{FrameRate, Nanos};
use serde::{Deserialize, Serialize};

/// Severity of a QA issue, ordered from least to most severe.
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
pub enum Severity {
    /// Informational observation.
    Info,
    /// Warning that should be reviewed.
    Warning,
    /// Error that should block delivery.
    Error,
}

/// Category of a QA issue.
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
pub enum IssueKind {
    /// A frame whose mean luminance is below the black threshold.
    BlackFrame,
    /// A run of consecutive frames that are visually identical.
    FrozenFrame,
    /// A highlight pixel fraction above the configured limit.
    HighlightClipping,
    /// A shadow pixel fraction above the configured limit.
    ShadowClipping,
    /// A duplicate or out-of-order frame index.
    FrameDrop,
    /// Missing frame indices on the timeline.
    FrameGap,
    /// A frame timestamp that does not match its frame index.
    FrameTimeMismatch,
    /// Dimensions did not match the expected format.
    DimensionMismatch,
    /// Colour-space tag did not match the expected format.
    ColorSpaceMismatch,
    /// Bit depth did not match the expected format.
    DepthMismatch,
    /// An audio window below the silence threshold.
    AudioSilence,
    /// An audio window with samples at or above the clipping peak.
    AudioClipping,
}

/// One QA finding.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Issue {
    /// Frame index the issue refers to, when applicable.
    pub frame: Option<u64>,
    /// Severity.
    pub severity: Severity,
    /// Issue category.
    pub kind: IssueKind,
    /// Deterministic human-readable description.
    pub message: String,
}

impl Issue {
    /// Construct an issue.
    pub fn new(
        frame: Option<u64>,
        severity: Severity,
        kind: IssueKind,
        message: impl Into<String>,
    ) -> Self {
        Self {
            frame,
            severity,
            kind,
            message: message.into(),
        }
    }

    fn sort_key(&self) -> (u64, IssueKind, &str) {
        (self.frame.unwrap_or(u64::MAX), self.kind, &self.message)
    }
}

/// Configurable thresholds for every QA check.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct QaThresholds {
    /// Mean frame luminance below this is a black frame.
    pub black_luma: f32,
    /// A channel at or above this counts as a clipped highlight.
    pub highlight_clip: f32,
    /// A pixel whose maximum channel is at or below this counts as a
    /// clipped shadow.
    pub shadow_clip: f32,
    /// Maximum fraction of clipped highlight or shadow pixels allowed.
    pub max_clipped_fraction: f32,
    /// Mean absolute luma difference below this treats adjacent frames as
    /// identical when detecting frozen frames.
    pub frozen_epsilon: f32,
    /// Minimum consecutive identical frames before a frozen-frame issue.
    pub min_frozen_frames: usize,
    /// Audio window RMS below this dBFS is reported as silence.
    pub audio_silence_db: f32,
    /// Absolute sample peak at or above this is reported as clipping.
    pub audio_clip_peak: f32,
    /// Samples per audio analysis window.
    pub audio_window_samples: usize,
}

impl Default for QaThresholds {
    fn default() -> Self {
        Self {
            black_luma: 0.02,
            highlight_clip: 0.98,
            shadow_clip: 0.02,
            max_clipped_fraction: 0.25,
            frozen_epsilon: 0.001,
            min_frozen_frames: 3,
            audio_silence_db: -60.0,
            audio_clip_peak: 0.999,
            audio_window_samples: 4_800,
        }
    }
}

impl QaThresholds {
    /// Default thresholds.
    pub fn new() -> Self {
        Self::default()
    }
}

/// Stream format metadata used for colour-space/depth/dimension checks.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct StreamFormat {
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// Colour-space tag.
    pub color_space: ColorSpace,
    /// Bit depth per component.
    pub bit_depth: u8,
}

/// A frame stamp on the timeline for continuity checks.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct FrameStamp {
    /// Frame index.
    pub frame: u64,
    /// Timestamp of the frame start.
    pub time: Nanos,
}

/// A deterministic QA report.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct QaReport {
    /// Issues sorted by `(frame, kind, message)`.
    pub issues: Vec<Issue>,
    /// Number of frames inspected.
    pub frames_checked: u64,
}

impl QaReport {
    /// Build a report from issues and a checked-frame count, sorting issues
    /// into the canonical order.
    pub fn new(mut issues: Vec<Issue>, frames_checked: u64) -> Self {
        issues.sort_by(|a, b| a.sort_key().cmp(&b.sort_key()));
        Self {
            issues,
            frames_checked,
        }
    }

    /// An empty report.
    pub fn empty() -> Self {
        Self {
            issues: Vec::new(),
            frames_checked: 0,
        }
    }

    /// `true` when there are no issues.
    pub fn is_clean(&self) -> bool {
        self.issues.is_empty()
    }

    /// The highest severity present, if any.
    pub fn worst_severity(&self) -> Option<Severity> {
        self.issues.iter().map(|issue| issue.severity).max()
    }

    /// Number of issues at `severity`.
    pub fn count(&self, severity: Severity) -> usize {
        self.issues
            .iter()
            .filter(|issue| issue.severity == severity)
            .count()
    }

    /// Issues of a given kind, in report order.
    pub fn issues_of(&self, kind: IssueKind) -> Vec<&Issue> {
        self.issues
            .iter()
            .filter(|issue| issue.kind == kind)
            .collect()
    }

    /// Merge another report into this one, keeping canonical ordering.
    pub fn merge(&mut self, other: QaReport) {
        self.issues.extend(other.issues);
        self.frames_checked = self.frames_checked.max(other.frames_checked);
        self.issues.sort_by(|a, b| a.sort_key().cmp(&b.sort_key()));
    }
}

fn frame_not_black_check(
    frame: &Frame,
    index: u64,
    thresholds: &QaThresholds,
) -> Vec<Issue> {
    let mut issues = Vec::new();
    let mean = frame.mean_luma();
    if !mean.is_finite() || mean < thresholds.black_luma {
        issues.push(Issue::new(
            Some(index),
            Severity::Error,
            IssueKind::BlackFrame,
            format!(
                "mean luma {mean:.4} is below black threshold {:.4}",
                thresholds.black_luma
            ),
        ));
        return issues;
    }
    let pixels = frame.pixel_count().max(1);
    let mut highlights = 0usize;
    let mut shadows = 0usize;
    for pixel in frame.pixels() {
        let max_channel = pixel.r.max(pixel.g).max(pixel.b);
        let min_channel = pixel.r.min(pixel.g).min(pixel.b);
        if max_channel >= thresholds.highlight_clip {
            highlights += 1;
        }
        if min_channel <= thresholds.shadow_clip
            && max_channel <= thresholds.shadow_clip
        {
            shadows += 1;
        }
    }
    let highlight_fraction = highlights as f64 / pixels as f64;
    if highlight_fraction > f64::from(thresholds.max_clipped_fraction) {
        issues.push(Issue::new(
            Some(index),
            Severity::Warning,
            IssueKind::HighlightClipping,
            format!(
                "highlight clipping covers {:.2}% of pixels (limit {:.2}%)",
                highlight_fraction * 100.0,
                thresholds.max_clipped_fraction * 100.0
            ),
        ));
    }
    let shadow_fraction = shadows as f64 / pixels as f64;
    if shadow_fraction > f64::from(thresholds.max_clipped_fraction) {
        issues.push(Issue::new(
            Some(index),
            Severity::Warning,
            IssueKind::ShadowClipping,
            format!(
                "shadow clipping covers {:.2}% of pixels (limit {:.2}%)",
                shadow_fraction * 100.0,
                thresholds.max_clipped_fraction * 100.0
            ),
        ));
    }
    issues
}

/// Check one frame for black frames and exposure clipping.
pub fn check_frame(
    frame: &Frame,
    index: u64,
    thresholds: &QaThresholds,
) -> Vec<Issue> {
    frame_not_black_check(frame, index, thresholds)
}

fn frames_identical(a: &Frame, b: &Frame, epsilon: f32) -> bool {
    if a.width() != b.width() || a.height() != b.height() {
        return false;
    }
    if a.data() == b.data() {
        return true;
    }
    let mut total = 0.0f64;
    for (pa, pb) in a.pixels().zip(b.pixels()) {
        total += f64::from((pa.r - pb.r).abs())
            + f64::from((pa.g - pb.g).abs())
            + f64::from((pa.b - pb.b).abs());
    }
    let denom = (a.pixel_count().max(1) * 3) as f64;
    (total / denom) <= f64::from(epsilon)
}

/// Check a whole frame sequence for black frames, exposure clipping and
/// frozen-frame runs.
pub fn check_frames(frames: &[Frame], thresholds: &QaThresholds) -> QaReport {
    let mut issues = Vec::new();
    for (index, frame) in frames.iter().enumerate() {
        issues.extend(check_frame(frame, index as u64, thresholds));
    }
    let min_run = thresholds.min_frozen_frames.max(2);
    let mut i = 0usize;
    while i < frames.len() {
        let mut end = i + 1;
        while end < frames.len()
            && frames_identical(
                &frames[end - 1],
                &frames[end],
                thresholds.frozen_epsilon,
            )
        {
            end += 1;
        }
        let run_len = end - i;
        if run_len >= min_run {
            issues.push(Issue::new(
                Some(i as u64),
                Severity::Warning,
                IssueKind::FrozenFrame,
                format!("frozen run of {run_len} frames starting at frame {i}"),
            ));
        }
        i = end;
    }
    QaReport::new(issues, frames.len() as u64)
}

/// Check a single frame's stream metadata against the expected format.
pub fn check_metadata(
    index: u64,
    expected: &StreamFormat,
    actual: &StreamFormat,
) -> Vec<Issue> {
    let mut issues = Vec::new();
    if expected.width != actual.width || expected.height != actual.height {
        issues.push(Issue::new(
            Some(index),
            Severity::Error,
            IssueKind::DimensionMismatch,
            format!(
                "frame is {}x{}, expected {}x{}",
                actual.width, actual.height, expected.width, expected.height
            ),
        ));
    }
    if expected.color_space != actual.color_space {
        issues.push(Issue::new(
            Some(index),
            Severity::Error,
            IssueKind::ColorSpaceMismatch,
            format!(
                "colour space {} does not match expected {}",
                actual.color_space.name(),
                expected.color_space.name()
            ),
        ));
    }
    if expected.bit_depth != actual.bit_depth {
        issues.push(Issue::new(
            Some(index),
            Severity::Warning,
            IssueKind::DepthMismatch,
            format!(
                "bit depth {} does not match expected {}",
                actual.bit_depth, expected.bit_depth
            ),
        ));
    }
    issues
}

/// Check a sequence of frame formats against the expected format.
pub fn check_formats(
    formats: &[StreamFormat],
    expected: &StreamFormat,
) -> QaReport {
    let mut issues = Vec::new();
    for (index, actual) in formats.iter().enumerate() {
        issues.extend(check_metadata(index as u64, expected, actual));
    }
    QaReport::new(issues, formats.len() as u64)
}

/// Check timeline frame continuity: gaps, duplicate/out-of-order indices
/// and timestamps that do not match the frame rate.
pub fn check_timeline_frames(
    rate: FrameRate,
    stamps: &[FrameStamp],
) -> QaReport {
    let mut issues = Vec::new();
    for (position, stamp) in stamps.iter().enumerate() {
        let expected_time = rate.frame_time(stamp.frame);
        if expected_time != stamp.time {
            issues.push(Issue::new(
                Some(stamp.frame),
                Severity::Error,
                IssueKind::FrameTimeMismatch,
                format!(
                    "stamp at position {position} has time {} ns, expected {} \
                     ns",
                    stamp.time.0, expected_time.0
                ),
            ));
        }
        if let Some(previous) = position.checked_sub(1).map(|i| stamps[i]) {
            if stamp.frame <= previous.frame {
                issues.push(Issue::new(
                    Some(stamp.frame),
                    Severity::Error,
                    IssueKind::FrameDrop,
                    format!(
                        "frame {} follows frame {} (duplicate or out of order)",
                        stamp.frame, previous.frame
                    ),
                ));
            } else if stamp.frame > previous.frame + 1 {
                let missing = stamp.frame - previous.frame - 1;
                issues.push(Issue::new(
                    Some(previous.frame + 1),
                    Severity::Error,
                    IssueKind::FrameGap,
                    format!(
                        "missing {missing} frame(s) between {} and {}",
                        previous.frame, stamp.frame
                    ),
                ));
            }
        }
    }
    QaReport::new(issues, stamps.len() as u64)
}

/// Build frame stamps from frame indices at `rate` and check continuity.
pub fn check_frame_indices(rate: FrameRate, indices: &[u64]) -> QaReport {
    let stamps: Vec<FrameStamp> = indices
        .iter()
        .map(|&frame| FrameStamp {
            frame,
            time: rate.frame_time(frame),
        })
        .collect();
    check_timeline_frames(rate, &stamps)
}

/// Check an audio buffer for silent windows and clipped samples.
pub fn check_audio(
    buffer: &AudioBuffer,
    thresholds: &QaThresholds,
) -> Vec<Issue> {
    let frames = buffer.frames();
    if frames == 0 {
        return Vec::new();
    }
    let window = thresholds.audio_window_samples.max(1);
    let channels = buffer.channels();
    let mut issues = Vec::new();
    let mut offset = 0usize;
    while offset < frames {
        let end = (offset + window).min(frames);
        let count = (end - offset) * channels.len();
        let mut peak = 0.0f32;
        let mut sum_sq = 0.0f64;
        for channel in channels {
            for &sample in &channel[offset..end] {
                peak = peak.max(sample.abs());
                sum_sq += f64::from(sample) * f64::from(sample);
            }
        }
        let rms = if count == 0 {
            0.0
        } else {
            (sum_sq / count as f64).sqrt()
        };
        let rms_db = if rms <= 1e-12 {
            -120.0
        } else {
            20.0 * rms.log10()
        };
        if rms_db < f64::from(thresholds.audio_silence_db) {
            issues.push(Issue::new(
                None,
                Severity::Warning,
                IssueKind::AudioSilence,
                format!(
                    "window at sample {offset}: rms {rms_db:.2} dB below \
                     {:.2} dB",
                    thresholds.audio_silence_db
                ),
            ));
        }
        if peak >= thresholds.audio_clip_peak {
            issues.push(Issue::new(
                None,
                Severity::Error,
                IssueKind::AudioClipping,
                format!(
                    "window at sample {offset}: peak {peak:.4} at or above \
                     {:.4}",
                    thresholds.audio_clip_peak
                ),
            ));
        }
        offset = end;
    }
    issues.sort_by(|a, b| a.sort_key().cmp(&b.sort_key()));
    issues
}

#[cfg(test)]
mod tests {
    use super::*;
    use montrs_math::Rgba;

    fn gray(value: f32) -> Frame {
        Frame::new(2, 2, Rgba::new(value, value, value, 1.0)).unwrap()
    }

    #[test]
    fn black_and_clipping_frames_are_detected() {
        let thresholds = QaThresholds::default();
        let black = check_frame(&gray(0.0), 3, &thresholds);
        assert_eq!(black.len(), 1);
        assert_eq!(black[0].kind, IssueKind::BlackFrame);
        assert_eq!(black[0].frame, Some(3));
        assert_eq!(black[0].severity, Severity::Error);

        let mut clipped =
            Frame::new(4, 1, Rgba::new(1.0, 1.0, 1.0, 1.0)).unwrap();
        clipped.set(0, 0, Rgba::new(0.5, 0.5, 0.5, 1.0)).unwrap();
        clipped.set(1, 0, Rgba::new(0.5, 0.5, 0.5, 1.0)).unwrap();
        let issues = check_frame(&clipped, 0, &thresholds);
        assert_eq!(issues.len(), 1);
        assert_eq!(issues[0].kind, IssueKind::HighlightClipping);
        assert_eq!(issues[0].severity, Severity::Warning);

        let mut crushed =
            Frame::new(4, 1, Rgba::new(0.0, 0.0, 0.0, 1.0)).unwrap();
        crushed.set(0, 0, Rgba::new(0.5, 0.5, 0.5, 1.0)).unwrap();
        crushed.set(1, 0, Rgba::new(0.5, 0.5, 0.5, 1.0)).unwrap();
        let issues = check_frame(&crushed, 1, &thresholds);
        assert_eq!(issues.len(), 1);
        assert_eq!(issues[0].kind, IssueKind::ShadowClipping);

        let clean = check_frame(&gray(0.5), 0, &thresholds);
        assert!(clean.is_empty());
        let strict = QaThresholds {
            max_clipped_fraction: 0.1,
            ..thresholds
        };
        assert_eq!(check_frame(&clipped, 0, &strict).len(), 1);
    }

    #[test]
    fn frozen_frames_report_single_run() {
        let thresholds = QaThresholds::default();
        let mut frames: Vec<Frame> = (0..5).map(|_| gray(0.5)).collect();
        frames.push(gray(0.7));
        frames.push(gray(0.7));
        frames.push(gray(0.7));
        let report = check_frames(&frames, &thresholds);
        let frozen = report.issues_of(IssueKind::FrozenFrame);
        assert_eq!(frozen.len(), 2);
        assert_eq!(frozen[0].frame, Some(0));
        assert!(frozen[0].message.contains("5 frames"));
        assert_eq!(frozen[1].frame, Some(5));
        assert_eq!(report.frames_checked, 8);
        // A short run below the threshold is not reported.
        let short = vec![gray(0.4), gray(0.4)];
        let report = check_frames(&short, &thresholds);
        assert!(report.issues_of(IssueKind::FrozenFrame).is_empty());
    }

    #[test]
    fn metadata_mismatches_have_expected_kinds_and_severities() {
        let expected = StreamFormat {
            width: 1920,
            height: 1080,
            color_space: ColorSpace::Rec709,
            bit_depth: 8,
        };
        let actual = StreamFormat {
            width: 1280,
            height: 1080,
            color_space: ColorSpace::Srgb,
            bit_depth: 10,
        };
        let issues = check_metadata(7, &expected, &actual);
        assert_eq!(issues.len(), 3);
        let kinds: Vec<_> = issues.iter().map(|i| i.kind).collect();
        assert!(kinds.contains(&IssueKind::DimensionMismatch));
        assert!(kinds.contains(&IssueKind::ColorSpaceMismatch));
        assert!(kinds.contains(&IssueKind::DepthMismatch));
        let depth = issues
            .iter()
            .find(|i| i.kind == IssueKind::DepthMismatch)
            .unwrap();
        assert_eq!(depth.severity, Severity::Warning);
        assert!(check_metadata(0, &expected, &expected).is_empty());
        let report = check_formats(&[actual, expected], &expected);
        assert_eq!(report.frames_checked, 2);
        assert_eq!(report.issues.len(), 3);
        assert_eq!(report.worst_severity(), Some(Severity::Error));
    }

    #[test]
    fn timeline_gaps_drops_and_time_mismatches() {
        let rate = FrameRate::film();
        let clean = check_frame_indices(rate, &[0, 1, 2, 3]);
        assert!(clean.is_clean());
        let report = check_frame_indices(rate, &[0, 1, 4, 4, 5]);
        let gaps = report.issues_of(IssueKind::FrameGap);
        assert_eq!(gaps.len(), 1);
        assert_eq!(gaps[0].frame, Some(2));
        assert!(gaps[0].message.contains("missing 2"));
        let drops = report.issues_of(IssueKind::FrameDrop);
        assert_eq!(drops.len(), 1);
        assert_eq!(drops[0].frame, Some(4));

        let stamps = vec![
            FrameStamp {
                frame: 0,
                time: Nanos::ZERO,
            },
            FrameStamp {
                frame: 2,
                time: Nanos(rate.frame_time(2).0 + 1),
            },
        ];
        let report = check_timeline_frames(rate, &stamps);
        assert_eq!(report.issues_of(IssueKind::FrameTimeMismatch).len(), 1);
        assert_eq!(report.issues_of(IssueKind::FrameGap).len(), 1);
    }

    #[test]
    fn audio_silence_and_clipping_detected() {
        let thresholds = QaThresholds {
            audio_window_samples: 100,
            ..QaThresholds::default()
        };
        let silent = AudioBuffer::mono(48_000, vec![0.0; 200]).unwrap();
        let issues = check_audio(&silent, &thresholds);
        assert_eq!(issues.len(), 2);
        assert!(issues.iter().all(|i| i.kind == IssueKind::AudioSilence));
        assert!(issues.iter().all(|i| i.severity == Severity::Warning));
        assert!(issues[0].message.contains("sample 0"));
        assert!(issues[1].message.contains("sample 100"));

        let clipped = AudioBuffer::mono(48_000, vec![1.2; 100]).unwrap();
        let issues = check_audio(&clipped, &thresholds);
        assert_eq!(issues.len(), 1);
        assert_eq!(issues[0].kind, IssueKind::AudioClipping);
        assert_eq!(issues[0].severity, Severity::Error);

        let tone: Vec<f32> =
            (0..200).map(|i| (i as f32 * 0.1).sin() * 0.5).collect();
        let loud = AudioBuffer::mono(48_000, tone).unwrap();
        assert!(check_audio(&loud, &thresholds).is_empty());

        let empty = AudioBuffer::silence(48_000, 1, 0).unwrap();
        assert!(check_audio(&empty, &thresholds).is_empty());
    }

    #[test]
    fn reports_sort_and_merge_deterministically() {
        let a =
            Issue::new(Some(2), Severity::Warning, IssueKind::FrozenFrame, "b");
        let b =
            Issue::new(Some(1), Severity::Error, IssueKind::BlackFrame, "a");
        let c = Issue::new(None, Severity::Info, IssueKind::AudioSilence, "c");
        let report = QaReport::new(vec![a.clone(), b.clone(), c.clone()], 3);
        assert_eq!(report.issues[0], b);
        assert_eq!(report.issues[1], a);
        assert_eq!(report.issues[2], c);
        assert_eq!(report.count(Severity::Error), 1);
        assert_eq!(report.worst_severity(), Some(Severity::Error));

        let mut merged = QaReport::empty();
        merged.merge(report.clone());
        merged.merge(QaReport::new(vec![b.clone()], 5));
        assert_eq!(merged.issues.len(), 4);
        assert_eq!(merged.frames_checked, 5);
        assert_eq!(merged.issues[0], b);
        assert!(!merged.is_clean());
    }

    #[test]
    fn json_roundtrip_of_report() {
        let report = QaReport::new(
            vec![Issue::new(
                Some(0),
                Severity::Error,
                IssueKind::BlackFrame,
                "black",
            )],
            1,
        );
        let json = serde_json::to_string(&report).unwrap();
        let back: QaReport = serde_json::from_str(&json).unwrap();
        assert_eq!(back, report);
    }
}
