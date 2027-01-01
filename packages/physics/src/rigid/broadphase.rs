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

//! Broadphase: deterministic sweep-and-prune pair generation.
//!
//! The broadphase sorts the bodies by the minimum `x` of their bounds and then
//! scans forward while the intervals still overlap. The scan is `O(n log n)`
//! to sort plus `O(n + k)` for the overlap tests in the common case, which is
//! plenty for the few hundred bodies this solver targets.
//!
//! The output is canonical: every pair appears exactly once with `a < b`, and
//! the list is sorted, so the narrowphase and the solver always see the same
//! order regardless of how the bodies were inserted.

use crate::contact::geom::Aabb;

/// A candidate pair produced by the broadphase.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct CandidatePair {
    /// Index of the lower body.
    pub a: u32,
    /// Index of the higher body.
    pub b: u32,
}

/// Generate candidate pairs from a slice of bounds.
///
/// `margin` grows every box before testing, which keeps pairs alive for one
/// extra step and makes speculative contacts possible. `should_test` filters
/// pairs the caller does not want (static/static pairs, for instance); it is
/// only called with `a < b`.
pub fn sweep_and_prune(
    bounds: &[Aabb],
    margin: f64,
    should_test: &dyn Fn(u32, u32) -> bool,
) -> Vec<CandidatePair> {
    let margin = if margin.is_finite() {
        margin.max(0.0)
    } else {
        0.0
    };
    let mut order: Vec<usize> = (0..bounds.len())
        .filter(|index| !bounds[*index].is_empty())
        .collect();
    order.sort_by(|left, right| {
        bounds[*left]
            .min
            .x
            .total_cmp(&bounds[*right].min.x)
            .then(left.cmp(right))
    });

    let mut pairs: Vec<CandidatePair> = Vec::new();
    for (position, &a) in order.iter().enumerate() {
        let box_a = bounds[a].expanded(margin);
        for &b in &order[position + 1..] {
            let box_b = bounds[b].expanded(margin);
            if box_b.min.x > box_a.max.x {
                break;
            }
            if !box_a.overlaps(&box_b) {
                continue;
            }
            let (low, high) = if a < b { (a, b) } else { (b, a) };
            if !should_test(low as u32, high as u32) {
                continue;
            }
            pairs.push(CandidatePair {
                a: low as u32,
                b: high as u32,
            });
        }
    }
    pairs.sort();
    pairs.dedup();
    pairs
}

#[cfg(test)]
mod tests {
    use super::*;
    use montrs_math::DVec3;

    fn bounds_at(x: f64, half: f64) -> Aabb {
        Aabb {
            min: DVec3::new(x - half, -half, -half),
            max: DVec3::new(x + half, half, half),
        }
    }

    #[test]
    fn overlapping_boxes_are_paired_once() {
        let bounds = vec![
            bounds_at(0.0, 1.0),
            bounds_at(1.5, 1.0),
            bounds_at(10.0, 1.0),
        ];
        let pairs = sweep_and_prune(&bounds, 0.0, &|_, _| true);
        assert_eq!(
            pairs,
            vec![CandidatePair { a: 0, b: 1 }],
            "pairs: {pairs:?}"
        );
    }

    #[test]
    fn margin_widens_the_search() {
        let bounds = vec![bounds_at(0.0, 1.0), bounds_at(2.5, 1.0)];
        assert!(sweep_and_prune(&bounds, 0.0, &|_, _| true).is_empty());
        assert_eq!(sweep_and_prune(&bounds, 0.6, &|_, _| true).len(), 1);
    }

    #[test]
    fn the_filter_removes_pairs() {
        let bounds = vec![bounds_at(0.0, 1.0), bounds_at(1.5, 1.0)];
        assert!(sweep_and_prune(&bounds, 0.0, &|_, _| false).is_empty());
    }

    #[test]
    fn empty_and_degenerate_bounds_are_ignored() {
        let bounds =
            vec![Aabb::empty(), bounds_at(0.0, 1.0), bounds_at(0.5, 1.0)];
        let pairs = sweep_and_prune(&bounds, 0.0, &|_, _| true);
        assert_eq!(pairs, vec![CandidatePair { a: 1, b: 2 }]);
        assert!(sweep_and_prune(&[], 0.0, &|_, _| true).is_empty());
        assert!(sweep_and_prune(&bounds, f64::NAN, &|_, _| true).len() == 1);
    }

    #[test]
    fn output_is_canonical_and_deterministic() {
        let bounds: Vec<Aabb> = (0..8)
            .map(|index| bounds_at(index as f64 * 0.5, 1.0))
            .collect();
        let first = sweep_and_prune(&bounds, 0.0, &|_, _| true);
        let second = sweep_and_prune(&bounds, 0.0, &|_, _| true);
        assert_eq!(first, second);
        assert!(first.windows(2).all(|w| w[0] < w[1]));
        assert!(first.iter().all(|pair| pair.a < pair.b));
    }
}
