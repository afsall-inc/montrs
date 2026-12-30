// بِسْمِ اللَّهِ الرَّحْمَنِ الرَّحِيم
// This file is part of montrs.
// Copyright (C) 2026-Present Afsall Inc.
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! A compact, executable MontRS construction of the pelican-on-bike scene.
//!
//! The website viewer animates the same parts with independent transforms; this
//! function produces one static mesh for callers that want a pure-Rust asset.

use montrs_modeling::{PolyMesh, Vec3, primitives};

pub const PIPE_SOURCE: &str = r#"body = sphere(0.72, 20, 12) | scale(0.72, 0.55, 0.52) | translate(-0.1, 2.17, 0)
head = sphere(0.28, 18, 10) | translate(0.48, 2.94, 0)
beak = cyl(0.10, 0.70, 12) | rotate(y, 90) | translate(1.05, 2.94, 0)
pouch = sphere(0.30, 16, 10) | scale(1.5, 0.7, 0.8) | translate(1.0, 2.70, 0)
wheel = cyl(0.55, 0.11, 28) | translate(-0.95, 0.58, 0)
frame = box(1.9, 0.05, 0.05) | translate(0, 0.52, 0)
saddle = box(0.42, 0.08, 0.22) | translate(-0.4, 1.55, 0)
handle = box(0.05, 0.05, 0.76) | translate(0.7, 1.72, 0)
scene = body | union(head) | union(beak) | union(pouch) | union(wheel) | union(frame) | union(saddle) | union(handle)"#;

fn place(mut mesh: PolyMesh, scale: Vec3, at: Vec3) -> PolyMesh {
    mesh.scale(scale);
    mesh.translate(at);
    mesh
}

fn turn(mut mesh: PolyMesh, axis: usize, degrees: f64) -> PolyMesh {
    mesh.rotate_axis(axis, degrees);
    mesh
}

fn append(dst: &mut PolyMesh, part: PolyMesh) {
    let offset = dst.verts.len();
    dst.verts.extend(part.verts);
    for mut face in part.faces {
        for vertex in &mut face.verts {
            *vertex += offset;
        }
        dst.faces.push(face);
    }
}

pub fn pelican_bike_mesh() -> PolyMesh {
    let mut mesh = PolyMesh::default();
    append(
        &mut mesh,
        place(
            primitives::sphere_mesh(0.72, 20, 12),
            Vec3::new(0.72, 0.55, 0.52),
            Vec3::new(-0.1, 2.17, 0.0),
        ),
    );
    append(
        &mut mesh,
        place(
            primitives::sphere_mesh(0.28, 18, 10),
            Vec3::splat(1.0),
            Vec3::new(0.48, 2.94, 0.0),
        ),
    );
    append(
        &mut mesh,
        place(
            turn(primitives::cylinder_mesh(0.10, 0.70, 12), 1, 90.0),
            Vec3::splat(1.0),
            Vec3::new(1.05, 2.94, 0.0),
        ),
    );
    append(
        &mut mesh,
        place(
            primitives::sphere_mesh(0.30, 16, 10),
            Vec3::new(1.5, 0.7, 0.8),
            Vec3::new(1.0, 2.70, 0.0),
        ),
    );
    for x in [-0.95, 0.95] {
        append(
            &mut mesh,
            place(
                primitives::cylinder_mesh(0.55, 0.11, 28),
                Vec3::splat(1.0),
                Vec3::new(x, 0.58, 0.0),
            ),
        );
    }
    append(
        &mut mesh,
        place(
            primitives::box_mesh(1.9, 0.05, 0.05),
            Vec3::splat(1.0),
            Vec3::new(0.0, 0.52, 0.0),
        ),
    );
    append(
        &mut mesh,
        place(
            primitives::box_mesh(0.42, 0.08, 0.22),
            Vec3::splat(1.0),
            Vec3::new(-0.4, 1.55, 0.0),
        ),
    );
    append(
        &mut mesh,
        place(
            primitives::box_mesh(0.05, 0.05, 0.76),
            Vec3::splat(1.0),
            Vec3::new(0.7, 1.72, 0.0),
        ),
    );
    mesh
}
