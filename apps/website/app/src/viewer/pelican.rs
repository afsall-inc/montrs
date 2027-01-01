// This file is part of montrs.
// Copyright (C) 2026-Present Afsall Inc.
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! The procedural "pelican riding a bike" scene for the website viewer.

use crate::viewer::{
    Part, Viewer,
    gl::Prim,
    mesh::{make_grid, make_torus},
};
use montrs_math::{Mat4, Quat, Vec3};
use std::rc::Rc;
use wasm_bindgen::JsValue;

/// Animated state of the pelican scene.
pub struct PelicanState {
    pub wheel_groups: Vec<WheelGroup>,
    pub crank_parts: Vec<(usize, Mat4)>,
    pub pelican_parts: Vec<(usize, Mat4)>,
    pub dash_parts: Vec<(usize, f32, f32)>,
    pub leg_upper: [usize; 2],
    pub leg_lower: [usize; 2],
    pub feet: [usize; 2],
    pub hips: [Vec3; 2],
    pub bb: Vec3,
}

/// One wheel: hub centre plus all parts that spin around it.
pub struct WheelGroup {
    pub center: Vec3,
    pub dir: f32,
    pub parts: Vec<(usize, Mat4)>,
}

fn translate(x: f32, y: f32, z: f32) -> Mat4 {
    Mat4::from_translation(Vec3::new(x, y, z))
}

fn scale(x: f32, y: f32, z: f32) -> Mat4 {
    Mat4::from_scale(Vec3::new(x, y, z))
}

fn rotation(axis: Vec3, angle: f32) -> Mat4 {
    Mat4::from_trs(
        Vec3::zero(),
        Quat::from_axis_angle(axis, angle),
        Vec3::splat(1.0),
    )
}

fn rotate_x(angle: f32) -> Mat4 {
    rotation(Vec3::new(1.0, 0.0, 0.0), angle)
}

fn rotate_z(angle: f32) -> Mat4 {
    rotation(Vec3::new(0.0, 0.0, 1.0), angle)
}

fn mul(a: Mat4, b: Mat4) -> Mat4 {
    a.mul_mat4(b)
}

/// Matrix that maps a unit Y-axis cylinder onto the segment `a -> b`.
pub fn bone_matrix(a: Vec3, b: Vec3, radius: f32) -> Mat4 {
    let d = b - a;
    let len = d.length();
    if len < 1.0e-6 {
        return Mat4::identity();
    }
    let dir = d * (1.0 / len);
    let up = Vec3::new(0.0, 1.0, 0.0);
    let dotv = up.dot(dir).clamp(-1.0, 1.0);
    let axis = up.cross(dir);
    let rot = if axis.length() < 1.0e-6 {
        if dotv > 0.0 {
            Mat4::identity()
        } else {
            rotate_x(core::f32::consts::PI)
        }
    } else {
        rotation(axis.normalize_or_zero(), dotv.acos())
    };
    let mid = (a + b) * 0.5;
    mul(
        translate(mid.x, mid.y, mid.z),
        mul(rot, scale(radius, len, radius)),
    )
}

impl Viewer {
    fn push_part(
        &mut self,
        prim: Rc<Prim>,
        color: [f32; 3],
        model: Mat4,
        bob: bool,
    ) -> usize {
        let model = if bob {
            mul(self.pelican_lift(), model)
        } else {
            model
        };
        let index = self.parts.len();
        self.parts.push(Part { prim, color, model });
        if bob {
            if let Some(pelican) = self.pelican.as_mut() {
                pelican.pelican_parts.push((index, model));
            }
        }
        index
    }

    fn pelican_lift(&self) -> Mat4 {
        translate(-0.1, 0.22, 0.0)
    }

    fn add_tube(
        &mut self,
        prim: Rc<Prim>,
        color: [f32; 3],
        a: Vec3,
        b: Vec3,
        radius: f32,
        bob: bool,
    ) -> usize {
        let model = bone_matrix(a, b, radius);
        self.push_part(prim, color, model, bob)
    }

    /// Build every part of the pelican-on-a-bike scene and frame the camera.
    pub fn build_pelican(&mut self) -> Result<(), JsValue> {
        self.parts.clear();
        let gl = self.gl.clone();
        let sphere = self.prims.sphere.clone();
        let box_prim = self.prims.box_prim.clone();
        let cylinder = self.prims.cylinder.clone();
        let cone = self.prims.cone.clone();

        let white = [0.95, 0.96, 0.98];
        let grey = [0.82, 0.87, 0.93];
        let orange = [1.0, 0.55, 0.12];
        let pouch = [1.0, 0.72, 0.18];
        let black = [0.05, 0.05, 0.08];
        let frame = [0.10, 0.72, 0.86];
        let tire = [0.08, 0.09, 0.12];
        let rim = [0.72, 0.78, 0.86];
        let saddle = [0.12, 0.13, 0.18];
        let chain = [0.2, 0.22, 0.28];

        let rear_hub = Vec3::new(-0.95, 0.58, 0.0);
        let front_hub = Vec3::new(0.95, 0.58, 0.0);
        let bb = Vec3::new(0.0, 0.52, 0.0);
        let seat = Vec3::new(-0.38, 1.5, 0.0);
        let head_top = Vec3::new(0.66, 1.45, 0.0);
        let head_bottom = Vec3::new(0.6, 1.2, 0.0);
        let handle_center = Vec3::new(0.7, 1.72, 0.0);
        let side = 0.11_f32;
        let side_point = |p: Vec3, z: f32| Vec3::new(p.x, p.y, z);

        self.pelican = Some(PelicanState {
            wheel_groups: Vec::new(),
            crank_parts: Vec::new(),
            pelican_parts: Vec::new(),
            dash_parts: Vec::new(),
            leg_upper: [0; 2],
            leg_lower: [0; 2],
            feet: [0; 2],
            hips: [Vec3::new(-0.22, 1.94, -0.25), Vec3::new(-0.22, 1.94, 0.25)],
            bb,
        });

        // Bike frame and cockpit.
        self.add_tube(
            cylinder.clone(),
            frame,
            side_point(rear_hub, -side),
            side_point(bb, -side),
            0.026,
            false,
        );
        self.add_tube(
            cylinder.clone(),
            frame,
            side_point(rear_hub, side),
            side_point(bb, side),
            0.026,
            false,
        );
        self.add_tube(
            cylinder.clone(),
            frame,
            side_point(rear_hub, -side),
            side_point(seat, -0.06),
            0.024,
            false,
        );
        self.add_tube(
            cylinder.clone(),
            frame,
            side_point(rear_hub, side),
            side_point(seat, 0.06),
            0.024,
            false,
        );
        self.add_tube(cylinder.clone(), frame, bb, seat, 0.03, false);
        self.add_tube(cylinder.clone(), frame, seat, head_top, 0.03, false);
        self.add_tube(cylinder.clone(), frame, bb, head_bottom, 0.03, false);
        self.add_tube(
            cylinder.clone(),
            frame,
            head_bottom,
            head_top,
            0.045,
            false,
        );
        self.add_tube(
            cylinder.clone(),
            frame,
            head_top,
            handle_center,
            0.026,
            false,
        );
        self.add_tube(
            cylinder.clone(),
            frame,
            side_point(front_hub, -side),
            side_point(head_bottom, -0.06),
            0.026,
            false,
        );
        self.add_tube(
            cylinder.clone(),
            frame,
            side_point(front_hub, side),
            side_point(head_bottom, 0.06),
            0.026,
            false,
        );
        self.add_tube(
            cylinder.clone(),
            frame,
            side_point(head_bottom, -side),
            side_point(head_bottom, side),
            0.035,
            false,
        );
        self.add_tube(
            cylinder.clone(),
            frame,
            Vec3::new(handle_center.x, handle_center.y, -0.38),
            Vec3::new(handle_center.x, handle_center.y, 0.38),
            0.03,
            false,
        );
        self.add_tube(
            cylinder.clone(),
            frame,
            seat,
            Vec3::new(-0.4, 1.55, 0.0),
            0.03,
            false,
        );
        self.push_part(
            box_prim.clone(),
            saddle,
            mul(translate(-0.4, 1.55, 0.0), scale(0.42, 0.08, 0.22)),
            false,
        );
        // Grips.
        for z in [-0.38_f32, 0.38_f32] {
            self.push_part(
                cylinder.clone(),
                saddle,
                mul(
                    translate(handle_center.x, handle_center.y, z),
                    mul(
                        rotate_x(core::f32::consts::FRAC_PI_2),
                        scale(0.05, 0.16, 0.05),
                    ),
                ),
                false,
            );
        }
        // Headlight bracket, housing and lens.
        self.add_tube(
            cylinder.clone(),
            saddle,
            Vec3::new(0.665, 1.47, 0.0),
            Vec3::new(0.78, 1.5, 0.0),
            0.022,
            false,
        );
        self.push_part(
            cylinder.clone(),
            saddle,
            mul(
                translate(0.82, 1.5, 0.0),
                mul(
                    rotate_z(core::f32::consts::FRAC_PI_2),
                    scale(0.09, 0.16, 0.09),
                ),
            ),
            false,
        );
        self.push_part(
            sphere.clone(),
            [1.0, 0.93, 0.45],
            mul(translate(0.91, 1.5, 0.0), scale(0.08, 0.08, 0.08)),
            false,
        );
        // Chain runs outside the rear tire.
        self.add_tube(
            cylinder.clone(),
            chain,
            Vec3::new(bb.x, bb.y + 0.15, 0.12),
            Vec3::new(rear_hub.x, rear_hub.y + 0.09, 0.12),
            0.012,
            false,
        );
        self.add_tube(
            cylinder.clone(),
            chain,
            Vec3::new(bb.x, bb.y - 0.15, 0.12),
            Vec3::new(rear_hub.x, rear_hub.y - 0.09, 0.12),
            0.012,
            false,
        );
        self.push_part(
            cylinder.clone(),
            chain,
            mul(
                translate(rear_hub.x, rear_hub.y, 0.12),
                mul(
                    rotate_x(core::f32::consts::FRAC_PI_2),
                    scale(0.08, 0.04, 0.08),
                ),
            ),
            false,
        );

        // Wheels: tire + rim + spokes + hub, local in the XY plane.
        let tire_mesh = match self.prims.pelican_tire.clone() {
            Some(prim) => prim,
            None => {
                let prim = Rc::new(Prim::upload(
                    &gl,
                    &make_torus(0.55, 0.055, 64, 20),
                )?);
                self.prims.pelican_tire = Some(prim.clone());
                prim
            }
        };
        let rim_mesh = match self.prims.pelican_rim.clone() {
            Some(prim) => prim,
            None => {
                let prim = Rc::new(Prim::upload(
                    &gl,
                    &make_torus(0.47, 0.018, 64, 12),
                )?);
                self.prims.pelican_rim = Some(prim.clone());
                prim
            }
        };
        for center in [rear_hub, front_hub] {
            let mut group = WheelGroup {
                center,
                dir: 1.0,
                parts: Vec::new(),
            };
            let tire_part = self.push_part(
                tire_mesh.clone(),
                tire,
                Mat4::identity(),
                false,
            );
            group.parts.push((tire_part, Mat4::identity()));
            let rim_part =
                self.push_part(rim_mesh.clone(), rim, Mat4::identity(), false);
            group.parts.push((rim_part, Mat4::identity()));
            for k in 0..12 {
                let a = (k as f32 / 12.0) * core::f32::consts::TAU;
                let end = Vec3::new(a.cos() * 0.47, a.sin() * 0.47, 0.0);
                let spoke = self.push_part(
                    cylinder.clone(),
                    rim,
                    Mat4::identity(),
                    false,
                );
                group
                    .parts
                    .push((spoke, bone_matrix(Vec3::zero(), end, 0.012)));
            }
            let hub =
                self.push_part(cylinder.clone(), rim, Mat4::identity(), false);
            group.parts.push((
                hub,
                mul(
                    rotate_x(core::f32::consts::FRAC_PI_2),
                    scale(0.06, 0.12, 0.06),
                ),
            ));
            if let Some(pelican) = self.pelican.as_mut() {
                pelican.wheel_groups.push(group);
            }
        }

        // Crank / chainring group around the bottom bracket.
        let chainring = match self.prims.pelican_chainring.clone() {
            Some(prim) => prim,
            None => {
                let prim = Rc::new(Prim::upload(
                    &gl,
                    &make_torus(0.16, 0.025, 48, 12),
                )?);
                self.prims.pelican_chainring = Some(prim.clone());
                prim
            }
        };
        let chain_part =
            self.push_part(chainring, rim, Mat4::identity(), false);
        let arm_r =
            self.push_part(cylinder.clone(), rim, Mat4::identity(), false);
        let arm_l =
            self.push_part(cylinder.clone(), rim, Mat4::identity(), false);
        let pedal_r =
            self.push_part(box_prim.clone(), saddle, Mat4::identity(), false);
        let pedal_l =
            self.push_part(box_prim.clone(), saddle, Mat4::identity(), false);
        if let Some(pelican) = self.pelican.as_mut() {
            pelican
                .crank_parts
                .push((chain_part, translate(0.0, 0.0, 0.12)));
            pelican.crank_parts.push((
                arm_r,
                bone_matrix(
                    Vec3::new(0.0, 0.0, -0.18),
                    Vec3::new(0.22, 0.0, -0.18),
                    0.022,
                ),
            ));
            pelican.crank_parts.push((
                arm_l,
                bone_matrix(
                    Vec3::new(0.0, 0.0, 0.18),
                    Vec3::new(-0.22, 0.0, 0.18),
                    0.022,
                ),
            ));
            pelican.crank_parts.push((
                pedal_r,
                mul(translate(0.22, 0.0, -0.18), scale(0.18, 0.045, 0.12)),
            ));
            pelican.crank_parts.push((
                pedal_l,
                mul(translate(-0.22, 0.0, 0.18), scale(0.18, 0.045, 0.12)),
            ));
        }

        // Pelican body, tail, wings, neck, head, beak, pouch, eyes.
        self.push_part(
            sphere.clone(),
            white,
            mul(
                translate(0.0, 1.95, 0.0),
                mul(rotate_z(-0.18), scale(0.72, 0.55, 0.52)),
            ),
            true,
        );
        self.push_part(
            sphere.clone(),
            white,
            mul(translate(-0.72, 1.82, 0.0), scale(0.4, 0.18, 0.2)),
            true,
        );
        self.push_part(
            sphere.clone(),
            grey,
            mul(translate(0.0, 1.95, -0.48), scale(0.52, 0.3, 0.16)),
            true,
        );
        self.push_part(
            sphere.clone(),
            grey,
            mul(translate(0.0, 1.95, 0.48), scale(0.52, 0.3, 0.16)),
            true,
        );
        // Wing tips and tail feathers for a more readable silhouette.
        self.push_part(
            sphere.clone(),
            grey,
            mul(
                translate(-0.42, 1.82, -0.56),
                mul(rotate_z(0.18), scale(0.32, 0.14, 0.07)),
            ),
            true,
        );
        self.push_part(
            sphere.clone(),
            grey,
            mul(
                translate(-0.42, 1.82, 0.56),
                mul(rotate_z(0.18), scale(0.32, 0.14, 0.07)),
            ),
            true,
        );
        for z in [-0.14_f32, 0.0, 0.14_f32] {
            self.push_part(
                sphere.clone(),
                white,
                mul(
                    translate(-0.86, 1.86, z),
                    mul(rotate_z(0.35), scale(0.32, 0.09, 0.07)),
                ),
                true,
            );
        }
        self.add_tube(
            cylinder.clone(),
            white,
            Vec3::new(0.3, 2.3, 0.0),
            Vec3::new(0.55, 2.65, 0.0),
            0.16,
            true,
        );
        self.push_part(
            sphere.clone(),
            white,
            mul(translate(0.58, 2.72, 0.0), scale(0.28, 0.28, 0.28)),
            true,
        );
        self.add_tube(
            cone,
            orange,
            Vec3::new(0.8, 2.72, 0.0),
            Vec3::new(1.48, 2.55, 0.0),
            0.15,
            true,
        );
        self.push_part(
            sphere.clone(),
            pouch,
            mul(
                translate(1.05, 2.48, 0.0),
                mul(rotate_z(-0.15), scale(0.46, 0.2, 0.24)),
            ),
            true,
        );
        for z in [-0.23_f32, 0.23_f32] {
            self.push_part(
                sphere.clone(),
                black,
                mul(translate(0.68, 2.82, z), scale(0.05, 0.05, 0.05)),
                true,
            );
            // Brow ridge above each eye.
            self.push_part(
                sphere.clone(),
                grey,
                mul(
                    translate(0.66, 2.91, z * 1.04),
                    mul(rotate_z(-0.25), scale(0.11, 0.035, 0.06)),
                ),
                true,
            );
        }
        // Arms to the handlebars.
        self.add_tube(
            cylinder.clone(),
            white,
            Vec3::new(0.05, 2.27, -0.48),
            Vec3::new(0.68, 1.76, -0.36),
            0.075,
            false,
        );
        self.add_tube(
            cylinder.clone(),
            white,
            Vec3::new(0.05, 2.27, 0.48),
            Vec3::new(0.68, 1.76, 0.36),
            0.075,
            false,
        );

        // Legs and feet (dynamic).
        for i in 0..2 {
            let upper = self.push_part(
                cylinder.clone(),
                orange,
                Mat4::identity(),
                false,
            );
            let lower = self.push_part(
                cylinder.clone(),
                orange,
                Mat4::identity(),
                false,
            );
            let foot = self.push_part(
                box_prim.clone(),
                orange,
                Mat4::identity(),
                false,
            );
            if let Some(pelican) = self.pelican.as_mut() {
                pelican.leg_upper[i] = upper;
                pelican.leg_lower[i] = lower;
                pelican.feet[i] = foot;
            }
        }

        // Moving road dashes.
        for d in 0..10 {
            let dash = self.push_part(
                box_prim.clone(),
                [0.32, 0.42, 0.58],
                Mat4::identity(),
                false,
            );
            if let Some(pelican) = self.pelican.as_mut() {
                pelican.dash_parts.push((
                    dash,
                    -4.0 + d as f32 * 0.9,
                    if d % 2 == 0 { -1.0 } else { 1.0 },
                ));
            }
        }

        self.cam.target = Vec3::new(0.0, 1.45, 0.0);
        self.cam.dist = 5.2;
        self.cam.min_dist = 1.5;
        self.cam.max_dist = 16.0;
        self.home = Some(crate::viewer::orbit::HomeView {
            yaw: 0.7,
            pitch: 0.24,
            dist: 5.2,
            target: Vec3::new(0.0, 1.45, 0.0),
            fov: core::f32::consts::FRAC_PI_4,
        });
        self.auto_rotate = true;
        if let Some(btn) = &self.spin_btn {
            btn.set_text_content(Some("Spin on"));
        }

        let grid = make_grid(Vec3::zero(), 0.0, 4.0, 16);
        self.set_grid(&grid)?;
        Ok(())
    }

    /// Advance the pelican animation to wall-clock time `now` (milliseconds).
    pub fn update_pelican(&mut self, now: f64) {
        let t = ((now - self.start_time) * 0.001) as f32;
        let Some(pelican) = self.pelican.as_ref() else {
            return;
        };
        let wheel_angle = -t * 3.1;
        for group in &pelican.wheel_groups {
            let base =
                translate(group.center.x, group.center.y, group.center.z);
            let rot = rotate_z(wheel_angle * group.dir);
            for (index, local) in &group.parts {
                self.parts[*index].model = mul(base, mul(rot, *local));
            }
        }
        let crank_angle = -t * 2.6;
        let bb = pelican.bb;
        let bb_base = translate(bb.x, bb.y, bb.z);
        let crank_rot = rotate_z(crank_angle);
        for (index, local) in &pelican.crank_parts {
            self.parts[*index].model = mul(bb_base, mul(crank_rot, *local));
        }
        let r = 0.22_f32;
        let pedal_r = Vec3::new(
            bb.x + crank_angle.cos() * r,
            bb.y + crank_angle.sin() * r,
            bb.z - 0.18,
        );
        let pedal_l = Vec3::new(
            bb.x - crank_angle.cos() * r,
            bb.y - crank_angle.sin() * r,
            bb.z + 0.18,
        );
        update_leg(&mut self.parts, pelican, 0, pedal_r);
        update_leg(&mut self.parts, pelican, 1, pedal_l);

        let bob = (t * 4.2).sin() * 0.015;
        let bob_m = translate(0.0, bob, 0.0);
        for (index, base) in &pelican.pelican_parts {
            self.parts[*index].model = mul(bob_m, *base);
        }
        for (index, x0, z) in &pelican.dash_parts {
            let x = ((x0 - t * 1.7 + 4.5) % 9.0 + 9.0) % 9.0 - 4.5;
            self.parts[*index].model =
                mul(translate(x, 0.015, *z), scale(0.35, 0.02, 0.045));
        }
    }
}

fn update_leg(
    parts: &mut [Part],
    pelican: &PelicanState,
    index: usize,
    pedal: Vec3,
) {
    let hip = pelican.hips[index];
    let knee = Vec3::new(
        (hip.x + pedal.x) * 0.5 + 0.18,
        (hip.y + pedal.y) * 0.5 + 0.08,
        (hip.z + pedal.z) * 0.5,
    );
    parts[pelican.leg_upper[index]].model = bone_matrix(hip, knee, 0.055);
    parts[pelican.leg_lower[index]].model =
        bone_matrix(knee, Vec3::new(pedal.x, pedal.y + 0.06, pedal.z), 0.045);
    parts[pelican.feet[index]].model = mul(
        translate(pedal.x, pedal.y + 0.03, pedal.z),
        scale(0.16, 0.06, 0.12),
    );
}
