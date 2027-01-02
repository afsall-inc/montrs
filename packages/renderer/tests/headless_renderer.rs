// بِسْمِ اللَّهِ الرَّحْمَنِ الرَّحِيم
// This file is part of montrs.
// Copyright (C) 2026-Present Afsall Inc.
// SPDX-License-Identifier: Apache-2.0 OR MIT

#![cfg(feature = "tiny-skia-backend")]

use montrs_renderer::{
    Color, Paint, Quad, Rect, Renderer, Viewport,
    backend::tiny_skia::SkiaRenderer,
};

fn render_red_square() -> Vec<u8> {
    let viewport = Viewport::new(16.0, 16.0, 1.0);
    let quad = Quad {
        rect: Rect {
            x: 4.0,
            y: 4.0,
            width: 8.0,
            height: 8.0,
        },
        corner_radius: 0.0,
    };
    let paint = Paint {
        color: Color::from_rgba8(255, 0, 0, 255),
        anti_alias: false,
    };

    let mut renderer = SkiaRenderer::new(16, 16);
    renderer.begin(&viewport);
    renderer.fill_quad(&quad, &paint);
    renderer.finish().data
}

#[test]
fn headless_skia_render_is_deterministic() {
    let first = render_red_square();
    let second = render_red_square();

    assert_eq!(first.len(), 16 * 16 * 4);
    assert_eq!(first, second, "software renderer must be deterministic");

    let center = ((8 * 16) + 8) * 4;
    assert_eq!(&first[center..center + 4], &[255, 0, 0, 255]);
    assert_eq!(&first[0..4], &[26, 26, 26, 255]);
}
