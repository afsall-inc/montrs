//! Primitive mesh constructors.

use crate::{Face, PolyMesh, Vec3};

fn create_mesh(verts: Vec<Vec3>, face_indices: Vec<Vec<usize>>) -> PolyMesh {
    let faces = face_indices.into_iter().map(Face::new).collect();
    PolyMesh::new(verts, faces)
}

/// Axis-aligned box centred at the origin with the given extents along X, Y, Z.
pub fn box_mesh(size_x: f64, size_y: f64, size_z: f64) -> PolyMesh {
    let hx = size_x * 0.5;
    let hy = size_y * 0.5;
    let hz = size_z * 0.5;
    let verts = vec![
        Vec3::new(-hx, -hy, -hz),
        Vec3::new(hx, -hy, -hz),
        Vec3::new(hx, hy, -hz),
        Vec3::new(-hx, hy, -hz),
        Vec3::new(-hx, -hy, hz),
        Vec3::new(hx, -hy, hz),
        Vec3::new(hx, hy, hz),
        Vec3::new(-hx, hy, hz),
    ];
    let faces = vec![
        vec![0, 3, 2, 1],
        vec![4, 5, 6, 7],
        vec![0, 1, 5, 4],
        vec![2, 3, 7, 6],
        vec![0, 4, 7, 3],
        vec![1, 2, 6, 5],
    ];
    create_mesh(verts, faces)
}

/// Cylinder along the Z axis centred at the origin.
pub fn cylinder_mesh(radius: f64, height: f64, segments: usize) -> PolyMesh {
    let n = segments.max(3);
    let hz = height * 0.5;
    let mut verts = Vec::with_capacity(n * 2);
    for i in 0..n {
        let angle = std::f64::consts::TAU * (i as f64) / (n as f64);
        verts.push(Vec3::new(radius * angle.cos(), radius * angle.sin(), -hz));
    }
    for i in 0..n {
        let angle = std::f64::consts::TAU * (i as f64) / (n as f64);
        verts.push(Vec3::new(radius * angle.cos(), radius * angle.sin(), hz));
    }

    let mut faces = Vec::with_capacity(n + 2);
    let bottom_cap: Vec<usize> = (0..n).rev().collect();
    faces.push(bottom_cap);
    faces.push((n..2 * n).collect());
    for i in 0..n {
        let next = (i + 1) % n;
        faces.push(vec![i, next, n + next, n + i]);
    }
    create_mesh(verts, faces)
}

/// UV sphere with `longitude` segments and `latitude` bands.
pub fn sphere_mesh(radius: f64, longitude: usize, latitude: usize) -> PolyMesh {
    let lon = longitude.max(3);
    let lat = latitude.max(2);
    let mut verts = Vec::with_capacity(2 + lon * (lat - 1));
    verts.push(Vec3::new(0.0, 0.0, radius));
    for i in 1..lat {
        let phi = std::f64::consts::PI * (i as f64) / (lat as f64);
        let z = radius * phi.cos();
        let ring_r = radius * phi.sin();
        for j in 0..lon {
            let theta = std::f64::consts::TAU * (j as f64) / (lon as f64);
            verts.push(Vec3::new(
                ring_r * theta.cos(),
                ring_r * theta.sin(),
                z,
            ));
        }
    }
    let bottom = verts.len();
    verts.push(Vec3::new(0.0, 0.0, -radius));

    let ring_idx = |ring: usize, j: usize| 1 + (ring - 1) * lon + (j % lon);

    let mut faces = Vec::new();
    for j in 0..lon {
        faces.push(vec![0, ring_idx(1, j), ring_idx(1, j + 1)]);
    }
    for i in 1..lat - 1 {
        for j in 0..lon {
            faces.push(vec![
                ring_idx(i, j),
                ring_idx(i + 1, j),
                ring_idx(i + 1, j + 1),
                ring_idx(i, j + 1),
            ]);
        }
    }
    for j in 0..lon {
        faces.push(vec![
            bottom,
            ring_idx(lat - 1, j + 1),
            ring_idx(lat - 1, j),
        ]);
    }
    create_mesh(verts, faces)
}

/// Regular tetrahedron with unit edge length anchored at the origin.
pub fn tetrahedron_mesh() -> PolyMesh {
    let a = Vec3::new(0.0, 0.0, 0.0);
    let b = Vec3::new(1.0, 0.0, 0.0);
    let c = Vec3::new(0.0, 1.0, 0.0);
    let d = Vec3::new(0.0, 0.0, 1.0);
    create_mesh(
        vec![a, b, c, d],
        vec![vec![0, 2, 1], vec![0, 1, 3], vec![1, 2, 3], vec![2, 0, 3]],
    )
}
