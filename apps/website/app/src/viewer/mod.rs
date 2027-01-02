// This file is part of montrs.
// Copyright (C) 2026-Present Afsall Inc.
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Pure-Rust 3D viewer for the website demos.
//!
//! Replaces the previous hand-written JavaScript WebGL1 viewer. The module is
//! compiled only for `wasm32` (the hydrate build): after hydration it scans the
//! DOM for `[data-3d-viewer]` hosts, creates a WebGL canvas for each one and
//! drives the orbit camera, wireframe toggle, spin, mesh loading and the
//! animated pelican scene. All maths comes from `montrs-math`; the shaders are
//! the same Lambert + specular + rim model the JavaScript viewer used.

mod gl;
mod mesh;
mod orbit;
mod pelican;
mod scene_file;

use crate::viewer::{
    gl::{
        LineProgram, MeshProgram, Prim, SceneLight, palette_wire_color,
        scene_light,
    },
    mesh::{MeshData, make_box, make_cylinder, make_grid, make_sphere},
    orbit::{HomeView, OrbitCam},
    pelican::PelicanState,
    scene_file::SceneData,
};
use js_sys::Reflect;
use montrs_math::{Mat4, Vec3};
use std::{
    any::Any,
    cell::{Cell, RefCell},
    rc::{Rc, Weak},
};
use wasm_bindgen::{JsCast, JsValue, closure::Closure};
use web_sys::{
    AddEventListenerOptions, Blob, BlobEvent, Document, Element, Event,
    HtmlAnchorElement, HtmlCanvasElement, HtmlElement, IntersectionObserver,
    IntersectionObserverEntry, IntersectionObserverInit, KeyboardEvent,
    MediaRecorder, MediaRecorderOptions, MutationObserver,
    MutationObserverInit, PointerEvent, Url, WebGlRenderingContext as Gl,
    WheelEvent,
};

/// One drawable instance: shared GPU primitive, colour and model transform.
pub struct Part {
    pub prim: Rc<Prim>,
    pub color: [f32; 3],
    pub model: Mat4,
}

/// GPU primitives shared between parts.
pub struct Prims {
    pub sphere: Rc<Prim>,
    pub box_prim: Rc<Prim>,
    pub cylinder: Rc<Prim>,
    pub cone: Rc<Prim>,
    pub pelican_tire: Option<Rc<Prim>>,
    pub pelican_rim: Option<Rc<Prim>>,
    pub pelican_chainring: Option<Rc<Prim>>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SceneKind {
    Mesh,
    Pelican,
    /// A pre-exported `M3D1` demo scene rendered with per-vertex materials.
    SceneFile,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum DragMode {
    Rotate,
    Pan,
}

#[derive(Clone, Copy)]
struct Drag {
    mode: DragMode,
    x: f64,
    y: f64,
}

/// One live viewer instance bound to a host element.
pub struct Viewer {
    pub host: Element,
    pub canvas: HtmlCanvasElement,
    pub gl: Gl,
    mesh_prog: MeshProgram,
    line_prog: LineProgram,
    pub prims: Prims,
    pub parts: Vec<Part>,
    /// Translucent scene triangles, drawn after the opaque pass.
    glass_parts: Vec<Part>,
    /// Lighting derived from the scene file (or defaults for primitives).
    light: SceneLight,
    /// Background colour for `clear`.
    clear_color: [f32; 3],
    /// Wireframe tint.
    wire_color: [f32; 3],
    /// File name used when saving a WebM recording.
    download_name: String,
    /// Set when the viewer has scrolled out of view and should free its GL
    /// context (browsers cap the number of live WebGL contexts).
    release: bool,
    grid: Option<Rc<Prim>>,
    scene: SceneKind,
    pub cam: OrbitCam,
    pub home: Option<HomeView>,
    visible: bool,
    dirty: bool,
    pub auto_rotate: bool,
    pub wireframe: bool,
    pub playing: bool,
    recording: bool,
    recorder: Option<MediaRecorder>,
    pub start_time: f64,
    pointers: Vec<(i32, f64, f64)>,
    drag: Option<Drag>,
    last_pinch: f64,
    pub pelican: Option<PelicanState>,
    pub spin_btn: Option<HtmlElement>,
    pub wire_btn: Option<HtmlElement>,
    pub rec_btn: Option<HtmlElement>,
    #[allow(dead_code)]
    listeners: Vec<Box<dyn Any>>,
    #[allow(dead_code)]
    observer: Option<IntersectionObserver>,
    me: Weak<RefCell<Viewer>>,
}

#[derive(serde::Deserialize)]
struct MeshJson {
    positions: Vec<f32>,
    normals: Vec<f32>,
}

type FrameClosure = Rc<RefCell<Option<Closure<dyn FnMut(f64)>>>>;

thread_local! {
    static INSTANCES: RefCell<Vec<Rc<RefCell<Viewer>>>> = const { RefCell::new(Vec::new()) };
    static STARTED: Cell<bool> = const { Cell::new(false) };
    static LAST_FRAME: Cell<f64> = const { Cell::new(0.0) };
    static LOOP_CLOSURE: RefCell<Option<FrameClosure>> = const { RefCell::new(None) };
    static DOM_CLOSURE: RefCell<Option<Box<dyn Any>>> = const { RefCell::new(None) };
    static DOM_OBSERVER: RefCell<Option<MutationObserver>> = const { RefCell::new(None) };
    static LAZY_CLOSURE: RefCell<Option<Box<dyn Any>>> = const { RefCell::new(None) };
    static LAZY_OBSERVER: RefCell<Option<IntersectionObserver>> =
        const { RefCell::new(None) };
}

/// Start the viewer runtime. Safe to call more than once.
pub fn start() {
    if STARTED.with(|s| s.replace(true)) {
        return;
    }
    scan();
    observe_dom();
    start_loop();
}

fn now_ms() -> f64 {
    web_sys::window()
        .and_then(|w| w.performance())
        .map(|p| p.now())
        .unwrap_or(0.0)
}

fn set_style(el: &HtmlElement, props: &[(&str, &str)]) {
    let style = el.style();
    for (name, value) in props {
        let _ = style.set_property(name, value);
    }
}

fn make_button(
    doc: &Document,
    bar: &HtmlElement,
    label: &str,
) -> Result<HtmlElement, JsValue> {
    let node = doc.create_element("button")?;
    let button: HtmlElement = node.dyn_into()?;
    button.set_attribute("type", "button")?;
    set_style(
        &button,
        &[
            ("border", "1px solid rgba(148,163,184,0.35)"),
            ("background", "rgba(15,23,42,0.72)"),
            ("color", "#e2e8f0"),
            ("border-radius", "6px"),
            ("padding", "4px 8px"),
            ("font-size", "11px"),
            ("line-height", "1.2"),
            ("cursor", "pointer"),
            ("backdrop-filter", "blur(6px)"),
        ],
    );
    button.set_text_content(Some(label));
    bar.append_child(&button)?;
    Ok(button)
}

impl Viewer {
    fn create(host: Element) -> Result<Rc<RefCell<Viewer>>, JsValue> {
        let window =
            web_sys::window().ok_or_else(|| JsValue::from_str("no window"))?;
        let document = window
            .document()
            .ok_or_else(|| JsValue::from_str("no document"))?;

        let canvas_node = document.create_element("canvas")?;
        let canvas: HtmlCanvasElement = canvas_node.dyn_into()?;
        canvas.set_attribute("tabindex", "0")?;
        canvas.set_attribute("aria-label", "Interactive 3D model viewer")?;
        set_style(
            &canvas,
            &[
                ("width", "100%"),
                ("height", "100%"),
                ("display", "block"),
                ("cursor", "grab"),
                ("touch-action", "none"),
                ("outline", "none"),
            ],
        );
        host.append_child(&canvas)?;

        let Some(gl) = gl::context(&canvas) else {
            let _ = host.class_list().add_1("viewer-unavailable");
            let _ = canvas.style().set_property("display", "none");
            return Err(JsValue::from_str("WebGL is not available"));
        };

        let mesh_prog = MeshProgram::new(&gl)?;
        let line_prog = LineProgram::new(&gl)?;
        gl.enable(Gl::DEPTH_TEST);
        gl.depth_func(Gl::LEQUAL);
        gl.disable(Gl::CULL_FACE);
        gl.clear_color(0.055, 0.07, 0.10, 1.0);

        let prims = Prims {
            sphere: Rc::new(Prim::upload(&gl, &make_sphere(48, 32))?),
            box_prim: Rc::new(Prim::upload(&gl, &make_box())?),
            cylinder: Rc::new(Prim::upload(&gl, &make_cylinder(32, 1.0, 1.0))?),
            cone: Rc::new(Prim::upload(&gl, &make_cylinder(32, 0.04, 1.0))?),
            pelican_tire: None,
            pelican_rim: None,
            pelican_chainring: None,
        };

        let scene_name = host
            .get_attribute("data-scene")
            .unwrap_or_else(|| "mesh".to_string());
        let scene = if scene_name == "pelican" {
            SceneKind::Pelican
        } else if scene_name == "file" {
            SceneKind::SceneFile
        } else {
            SceneKind::Mesh
        };
        let src = host.get_attribute("data-src");
        let download_name = host
            .get_attribute("data-slug")
            .map(|slug| format!("montrs-{slug}.webm"))
            .unwrap_or_else(|| "montrs-3d.webm".to_string());

        let viewer = Rc::new(RefCell::new(Viewer {
            host: host.clone(),
            canvas,
            gl,
            mesh_prog,
            line_prog,
            prims,
            parts: Vec::new(),
            glass_parts: Vec::new(),
            light: SceneLight::default(),
            clear_color: [0.055, 0.07, 0.10],
            wire_color: [0.48, 0.68, 1.0],
            download_name,
            release: false,
            grid: None,
            scene,
            cam: OrbitCam::initial(),
            home: None,
            visible: true,
            dirty: true,
            auto_rotate: false,
            wireframe: false,
            playing: true,
            recording: false,
            recorder: None,
            start_time: now_ms(),
            pointers: Vec::new(),
            drag: None,
            last_pinch: 0.0,
            pelican: None,
            spin_btn: None,
            wire_btn: None,
            rec_btn: None,
            listeners: Vec::new(),
            observer: None,
            me: Weak::new(),
        }));
        viewer.borrow_mut().me = Rc::downgrade(&viewer);

        if let Err(err) = Viewer::init_instance(&viewer, &document, scene, src)
        {
            let _ = host.class_list().add_1("viewer-unavailable");
            web_sys::console::warn_1(&JsValue::from_str(&format!(
                "montrs 3d viewer: {err:?}"
            )));
            return Err(err);
        }
        Ok(viewer)
    }

    fn init_instance(
        rc: &Rc<RefCell<Viewer>>,
        document: &Document,
        scene: SceneKind,
        src: Option<String>,
    ) -> Result<(), JsValue> {
        build_controls(rc, document, scene)?;
        bind_events(rc)?;
        observe_visibility(rc)?;
        if scene == SceneKind::Pelican {
            let now = now_ms();
            {
                let mut v = rc.borrow_mut();
                v.build_pelican()?;
                v.update_pelican(now);
                v.mark_ready();
                v.render();
                v.dirty = false;
            }
        } else if scene == SceneKind::SceneFile {
            if let Some(src) = src {
                load_scene(rc, src);
            }
        } else if let Some(src) = src {
            load_mesh(rc, src);
        }
        Ok(())
    }

    fn set_grid(&mut self, lines: &[f32]) -> Result<(), JsValue> {
        let prim = Prim::upload_lines(&self.gl, lines)?;
        self.grid = Some(Rc::new(prim));
        Ok(())
    }

    /// Restore the scene's default camera framing.
    pub fn reset_view(&mut self) {
        if let Some(home) = self.home {
            self.cam.yaw = home.yaw;
            self.cam.pitch = home.pitch;
            self.cam.dist = home.dist;
            self.cam.target = home.target;
            self.cam.fov = home.fov;
            self.dirty = true;
        }
    }

    fn mark_ready(&self) {
        let _ = self.host.class_list().add_1("viewer-ready");
        let Some(parent) = self.host.parent_element() else {
            return;
        };
        let Ok(nodes) =
            parent.query_selector_all(".demo-preview,.viewer-fallback")
        else {
            return;
        };
        for i in 0..nodes.length() {
            if let Some(node) = nodes.item(i)
                && let Ok(el) = node.dyn_into::<HtmlElement>()
            {
                let _ = el.style().set_property("opacity", "0");
                let _ = el.style().set_property("pointer-events", "none");
            }
        }
    }

    fn resize(&mut self) {
        let dpr = web_sys::window()
            .map(|w| w.device_pixel_ratio())
            .unwrap_or(1.0)
            .min(2.0);
        let width = ((self.canvas.client_width() as f64 * dpr).round() as i64)
            .max(1) as u32;
        let height = ((self.canvas.client_height() as f64 * dpr).round() as i64)
            .max(1) as u32;
        if self.canvas.width() != width || self.canvas.height() != height {
            self.canvas.set_width(width);
            self.canvas.set_height(height);
            self.dirty = true;
        }
    }

    /// Draw one frame.
    pub fn render(&mut self) {
        self.resize();
        let width = (self.canvas.width() as i32).max(1);
        let height = (self.canvas.height() as i32).max(1);
        let aspect = width as f32 / height as f32;
        let (eye, view_proj) = self.cam.view_projection(aspect);
        let gl = self.gl.clone();
        gl.viewport(0, 0, width, height);
        gl.clear_color(
            self.clear_color[0],
            self.clear_color[1],
            self.clear_color[2],
            1.0,
        );
        gl.clear(Gl::COLOR_BUFFER_BIT | Gl::DEPTH_BUFFER_BIT);
        let identity = Mat4::identity();
        if let Some(grid) = self.grid.clone() {
            grid.draw_wire(
                &gl,
                &self.line_prog,
                &identity,
                &view_proj,
                [0.16, 0.22, 0.34],
                0.32,
            );
        }
        let scene_file = self.scene == SceneKind::SceneFile;
        if self.wireframe {
            for part in self.parts.iter().chain(self.glass_parts.iter()) {
                part.prim.draw_wire(
                    &gl,
                    &self.line_prog,
                    &part.model,
                    &view_proj,
                    self.wire_color,
                    0.55,
                );
            }
            return;
        }
        for part in &self.parts {
            if scene_file {
                part.prim.draw_scene(
                    &gl,
                    &self.mesh_prog,
                    &part.model,
                    &view_proj,
                    eye,
                    &self.light,
                    1.0,
                );
            } else {
                part.prim.draw_mesh(
                    &gl,
                    &self.mesh_prog,
                    &part.model,
                    &view_proj,
                    part.color,
                    eye,
                );
            }
        }
        if !self.glass_parts.is_empty() {
            gl.enable(Gl::BLEND);
            gl.blend_func(Gl::SRC_ALPHA, Gl::ONE_MINUS_SRC_ALPHA);
            gl.depth_mask(false);
            for part in &self.glass_parts {
                part.prim.draw_scene(
                    &gl,
                    &self.mesh_prog,
                    &part.model,
                    &view_proj,
                    eye,
                    &self.light,
                    0.38,
                );
            }
            gl.depth_mask(true);
            gl.disable(Gl::BLEND);
        }
    }

    fn tick(&mut self, now: f64, dt: f64) {
        if !self.visible {
            return;
        }
        let animating = self.scene == SceneKind::Pelican && self.playing;
        if animating {
            self.update_pelican(now);
        }
        let rotating = self.auto_rotate
            && (self.scene != SceneKind::SceneFile || self.playing);
        if rotating {
            self.cam.yaw += (dt * 0.35) as f32;
            self.dirty = true;
        }
        if animating || rotating || self.dirty {
            self.render();
            self.dirty = false;
        }
    }

    fn install_mesh(&mut self, mesh: &MeshJson) -> Result<(), JsValue> {
        let data = MeshData {
            positions: mesh.positions.clone(),
            normals: mesh.normals.clone(),
        };
        let prim = Rc::new(Prim::upload(&self.gl, &data)?);
        let mut min = Vec3::splat(f32::INFINITY);
        let mut max = Vec3::splat(f32::NEG_INFINITY);
        for chunk in mesh.positions.chunks_exact(3) {
            let p = Vec3::new(chunk[0], chunk[1], chunk[2]);
            min = min.min_components(p);
            max = max.max_components(p);
        }
        let center = (min + max) * 0.5;
        let dx = max.x - min.x;
        let dy = max.y - min.y;
        let dz = max.z - min.z;
        let radius = ((dx * dx + dy * dy + dz * dz).sqrt() * 0.5).max(0.2);
        self.cam.target = center;
        self.cam.dist = radius * 2.75;
        self.cam.min_dist = radius * 0.55;
        self.cam.max_dist = radius * 9.0;
        self.home = Some(HomeView {
            yaw: 0.7,
            pitch: 0.3,
            dist: self.cam.dist,
            target: center,
            fov: core::f32::consts::FRAC_PI_4,
        });
        self.auto_rotate = true;
        if let Some(btn) = &self.spin_btn {
            btn.set_text_content(Some("Spin on"));
        }
        self.parts = vec![Part {
            prim,
            color: [0.48, 0.68, 1.0],
            model: Mat4::identity(),
        }];
        let grid = make_grid(center, min.y - radius * 0.02, radius * 1.7, 14);
        self.set_grid(&grid)?;
        self.mark_ready();
        self.render();
        self.dirty = false;
        Ok(())
    }

    /// Install a decoded `M3D1` demo scene: per-vertex materials, translucent
    /// pass, the path tracer's framing and a turntable animation.
    fn install_scene(&mut self, scene: &SceneData) -> Result<(), JsValue> {
        let mut parts = Vec::new();
        let mut glass_parts = Vec::new();
        if !scene.opaque.is_empty() {
            let prim = Rc::new(Prim::upload_scene(&self.gl, &scene.opaque)?);
            parts.push(Part {
                prim,
                color: [0.8, 0.8, 0.8],
                model: Mat4::identity(),
            });
        }
        if !scene.glass.is_empty() {
            let prim = Rc::new(Prim::upload_scene(&self.gl, &scene.glass)?);
            glass_parts.push(Part {
                prim,
                color: [0.8, 0.9, 1.0],
                model: Mat4::identity(),
            });
        }
        if parts.is_empty() && glass_parts.is_empty() {
            return Err(JsValue::from_str("scene file has no geometry"));
        }
        self.parts = parts;
        self.glass_parts = glass_parts;
        self.grid = None;
        self.light =
            scene_light(scene.environment, scene.key_dir, scene.key_color);
        self.wire_color = palette_wire_color(&scene.materials);

        let tone = |x: f32| -> f32 {
            let x = x.max(0.0) * 1.15;
            let mapped =
                (x * (2.51 * x + 0.03)) / (x * (2.43 * x + 0.59) + 0.14);
            mapped.clamp(0.0, 1.0).powf(1.0 / 2.2)
        };
        self.clear_color = [
            tone(scene.environment[0]),
            tone(scene.environment[1]),
            tone(scene.environment[2]),
        ];

        let dx = scene.bounds_max[0] - scene.bounds_min[0];
        let dy = scene.bounds_max[1] - scene.bounds_min[1];
        let dz = scene.bounds_max[2] - scene.bounds_min[2];
        let radius = ((dx * dx + dy * dy + dz * dz).sqrt() * 0.5).max(0.2);
        let target = Vec3::new(
            scene.cam_target[0],
            scene.cam_target[1],
            scene.cam_target[2],
        );
        let dist = scene.cam_dist.max(radius * 0.1);
        let yaw = scene.cam_yaw;
        let pitch = scene.cam_pitch.clamp(-1.45, 1.45);
        let fov = scene.cam_fov.clamp(0.15, 2.4);
        self.cam = OrbitCam {
            yaw,
            pitch,
            dist,
            target,
            min_dist: (radius * 0.06).max(0.05),
            max_dist: (radius * 8.0).max(dist * 2.5),
            fov,
        };
        self.home = Some(HomeView {
            yaw,
            pitch,
            dist,
            target,
            fov,
        });
        self.auto_rotate = true;
        self.playing = true;
        if let Some(btn) = &self.spin_btn {
            btn.set_text_content(Some("Spin on"));
        }
        self.mark_ready();
        self.render();
        self.dirty = false;
        Ok(())
    }

    fn toggle_recording(&mut self) {
        if self.recording {
            if let Some(recorder) = self.recorder.take() {
                let _ = recorder.stop();
            }
            return;
        }
        let has_recorder = web_sys::window()
            .map(|w| {
                Reflect::has(
                    &JsValue::from(w),
                    &JsValue::from_str("MediaRecorder"),
                )
                .unwrap_or(false)
            })
            .unwrap_or(false);
        if !has_recorder {
            if let Some(btn) = &self.rec_btn {
                btn.set_text_content(Some("Record unsupported"));
            }
            return;
        }
        let Ok(stream) = self.canvas.capture_stream() else {
            if let Some(btn) = &self.rec_btn {
                btn.set_text_content(Some("Record unsupported"));
            }
            return;
        };
        let mut mime = "";
        for option in [
            "video/webm;codecs=vp9",
            "video/webm;codecs=vp8",
            "video/webm",
        ] {
            if MediaRecorder::is_type_supported(option) {
                mime = option;
                break;
            }
        }
        let created = if mime.is_empty() {
            MediaRecorder::new_with_media_stream(&stream)
        } else {
            let options = MediaRecorderOptions::new();
            options.set_mime_type(mime);
            MediaRecorder::new_with_media_stream_and_media_recorder_options(
                &stream, &options,
            )
        };
        let Ok(recorder) = created else {
            if let Some(btn) = &self.rec_btn {
                btn.set_text_content(Some("Record failed"));
            }
            return;
        };

        let chunks: Rc<RefCell<Vec<Blob>>> = Rc::new(RefCell::new(Vec::new()));
        let chunks_data = chunks.clone();
        let on_data = Closure::wrap(Box::new(move |ev: BlobEvent| {
            if let Some(blob) = ev.data() {
                chunks_data.borrow_mut().push(blob);
            }
        }) as Box<dyn FnMut(BlobEvent)>);
        recorder.set_ondataavailable(Some(on_data.as_ref().unchecked_ref()));

        let weak = self.me.clone();
        let rec_btn = self.rec_btn.clone();
        let chunks_stop = chunks.clone();
        let download_name = self.download_name.clone();
        let on_stop = Closure::wrap(Box::new(move |_ev: Event| {
            if let Some(rc) = weak.upgrade()
                && let Ok(mut v) = rc.try_borrow_mut()
            {
                v.recording = false;
                v.recorder = None;
            }
            if let Some(btn) = &rec_btn {
                btn.set_text_content(Some("Record video"));
            }
            download_chunks(&chunks_stop.borrow(), &download_name);
        }) as Box<dyn FnMut(Event)>);
        recorder.set_onstop(Some(on_stop.as_ref().unchecked_ref()));

        self.recorder = Some(recorder.clone());
        self.recording = true;
        if let Some(btn) = &self.rec_btn {
            btn.set_text_content(Some("Stop recording"));
        }
        let _ = recorder.start();

        let weak = self.me.clone();
        let auto_stop = Closure::wrap(Box::new(move || {
            if let Some(rc) = weak.upgrade()
                && let Ok(v) = rc.try_borrow()
                && let Some(recorder) = &v.recorder
            {
                let _ = recorder.stop();
            }
        }) as Box<dyn FnMut()>);
        if let Some(window) = web_sys::window() {
            let _ = window
                .set_timeout_with_callback_and_timeout_and_arguments_0(
                    auto_stop.as_ref().unchecked_ref(),
                    6000,
                );
        }
        self.listeners.push(Box::new(on_data));
        self.listeners.push(Box::new(on_stop));
        self.listeners.push(Box::new(auto_stop));
    }
}

fn download_chunks(chunks: &[Blob], name: &str) {
    if chunks.is_empty() {
        return;
    }
    let parts = js_sys::Array::new();
    for chunk in chunks {
        parts.push(chunk);
    }
    let Ok(blob) = Blob::new_with_blob_sequence(&JsValue::from(parts)) else {
        return;
    };
    let Ok(url) = Url::create_object_url_with_blob(&blob) else {
        return;
    };
    let Some(window) = web_sys::window() else {
        return;
    };
    if let Some(document) = window.document()
        && let Ok(node) = document.create_element("a")
        && let Ok(anchor) = node.dyn_into::<HtmlAnchorElement>()
    {
        anchor.set_href(&url);
        anchor.set_download(name);
        if let Some(body) = document.body() {
            let _ = body.append_child(&anchor);
        }
        anchor.click();
        let _ = anchor.remove();
    }
    let revoke_url = url.clone();
    let revoke = Closure::once_into_js(move || {
        let _ = Url::revoke_object_url(&revoke_url);
    });
    let _ = window.set_timeout_with_callback_and_timeout_and_arguments_0(
        revoke.unchecked_ref::<js_sys::Function>(),
        15000,
    );
}

fn build_controls(
    rc: &Rc<RefCell<Viewer>>,
    document: &Document,
    scene: SceneKind,
) -> Result<(), JsValue> {
    let host = rc.borrow().host.clone();
    let bar_node = document.create_element("div")?;
    let bar: HtmlElement = bar_node.dyn_into()?;
    set_style(
        &bar,
        &[
            ("position", "absolute"),
            ("top", "8px"),
            ("right", "8px"),
            ("display", "flex"),
            ("gap", "6px"),
            ("flex-wrap", "wrap"),
            ("justify-content", "flex-end"),
            ("z-index", "5"),
            ("pointer-events", "auto"),
        ],
    );
    host.append_child(&bar)?;

    let reset = make_button(document, &bar, "Reset")?;
    {
        let weak = Rc::downgrade(rc);
        let cb = Closure::wrap(Box::new(move |ev: Event| {
            ev.prevent_default();
            ev.stop_propagation();
            if let Some(v) = weak.upgrade()
                && let Ok(mut v) = v.try_borrow_mut()
            {
                v.reset_view();
            }
        }) as Box<dyn FnMut(Event)>);
        reset.add_event_listener_with_callback(
            "click",
            cb.as_ref().unchecked_ref(),
        )?;
        rc.borrow_mut().listeners.push(Box::new(cb));
    }

    let spin = make_button(document, &bar, "Spin")?;
    {
        let weak = Rc::downgrade(rc);
        let label = spin.clone();
        let cb = Closure::wrap(Box::new(move |ev: Event| {
            ev.prevent_default();
            ev.stop_propagation();
            if let Some(v) = weak.upgrade()
                && let Ok(mut v) = v.try_borrow_mut()
            {
                v.auto_rotate = !v.auto_rotate;
                v.dirty = true;
                label.set_text_content(Some(if v.auto_rotate {
                    "Spin on"
                } else {
                    "Spin"
                }));
            }
        }) as Box<dyn FnMut(Event)>);
        spin.add_event_listener_with_callback(
            "click",
            cb.as_ref().unchecked_ref(),
        )?;
        rc.borrow_mut().listeners.push(Box::new(cb));
    }
    rc.borrow_mut().spin_btn = Some(spin);

    let wire = make_button(document, &bar, "Wire")?;
    {
        let weak = Rc::downgrade(rc);
        let label = wire.clone();
        let cb = Closure::wrap(Box::new(move |ev: Event| {
            ev.prevent_default();
            ev.stop_propagation();
            if let Some(v) = weak.upgrade()
                && let Ok(mut v) = v.try_borrow_mut()
            {
                v.wireframe = !v.wireframe;
                v.dirty = true;
                label.set_text_content(Some(if v.wireframe {
                    "Wire on"
                } else {
                    "Wire"
                }));
            }
        }) as Box<dyn FnMut(Event)>);
        wire.add_event_listener_with_callback(
            "click",
            cb.as_ref().unchecked_ref(),
        )?;
        rc.borrow_mut().listeners.push(Box::new(cb));
    }
    rc.borrow_mut().wire_btn = Some(wire);

    if scene == SceneKind::Pelican || scene == SceneKind::SceneFile {
        let play = make_button(document, &bar, "Pause")?;
        {
            let weak = Rc::downgrade(rc);
            let label = play.clone();
            let cb = Closure::wrap(Box::new(move |ev: Event| {
                ev.prevent_default();
                ev.stop_propagation();
                if let Some(v) = weak.upgrade()
                    && let Ok(mut v) = v.try_borrow_mut()
                {
                    v.playing = !v.playing;
                    label.set_text_content(Some(if v.playing {
                        "Pause"
                    } else {
                        "Play"
                    }));
                }
            }) as Box<dyn FnMut(Event)>);
            play.add_event_listener_with_callback(
                "click",
                cb.as_ref().unchecked_ref(),
            )?;
            rc.borrow_mut().listeners.push(Box::new(cb));
        }
        let rec = make_button(document, &bar, "Record video")?;
        {
            let weak = Rc::downgrade(rc);
            let cb = Closure::wrap(Box::new(move |ev: Event| {
                ev.prevent_default();
                ev.stop_propagation();
                if let Some(v) = weak.upgrade()
                    && let Ok(mut v) = v.try_borrow_mut()
                {
                    v.toggle_recording();
                }
            }) as Box<dyn FnMut(Event)>);
            rec.add_event_listener_with_callback(
                "click",
                cb.as_ref().unchecked_ref(),
            )?;
            rc.borrow_mut().listeners.push(Box::new(cb));
        }
        rc.borrow_mut().rec_btn = Some(rec);
    }

    let hint_node = document.create_element("div")?;
    let hint: HtmlElement = hint_node.dyn_into()?;
    set_style(
        &hint,
        &[
            ("position", "absolute"),
            ("left", "8px"),
            ("bottom", "8px"),
            ("padding", "3px 7px"),
            ("border-radius", "6px"),
            ("background", "rgba(15,23,42,0.66)"),
            ("color", "rgba(226,232,240,0.85)"),
            ("font-size", "10px"),
            ("line-height", "1.35"),
            ("pointer-events", "none"),
            ("z-index", "5"),
        ],
    );
    hint.set_text_content(Some(
        "Drag: rotate \u{00b7} Right-drag: pan \u{00b7} Wheel: zoom \u{00b7} \
         Arrows/WASD: move \u{00b7} R: reset",
    ));
    host.append_child(&hint)?;
    Ok(())
}

fn bind_events(rc: &Rc<RefCell<Viewer>>) -> Result<(), JsValue> {
    let canvas = rc.borrow().canvas.clone();

    // pointerdown
    {
        let weak = Rc::downgrade(rc);
        let cb = Closure::wrap(Box::new(move |ev: PointerEvent| {
            let Some(v) = weak.upgrade() else {
                return;
            };
            let Ok(mut v) = v.try_borrow_mut() else {
                return;
            };
            let _ = v.canvas.focus();
            let _ = v.canvas.set_pointer_capture(ev.pointer_id());
            v.pointers.push((
                ev.pointer_id(),
                ev.client_x() as f64,
                ev.client_y() as f64,
            ));
            v.drag = Some(Drag {
                mode: if ev.button() == 2 || ev.shift_key() {
                    DragMode::Pan
                } else {
                    DragMode::Rotate
                },
                x: ev.client_x() as f64,
                y: ev.client_y() as f64,
            });
            let _ = v.canvas.style().set_property("cursor", "grabbing");
        }) as Box<dyn FnMut(PointerEvent)>);
        canvas.add_event_listener_with_callback(
            "pointerdown",
            cb.as_ref().unchecked_ref(),
        )?;
        rc.borrow_mut().listeners.push(Box::new(cb));
    }

    // pointermove
    {
        let weak = Rc::downgrade(rc);
        let cb = Closure::wrap(Box::new(move |ev: PointerEvent| {
            let Some(v) = weak.upgrade() else {
                return;
            };
            let Ok(mut v) = v.try_borrow_mut() else {
                return;
            };
            let id = ev.pointer_id();
            let x = ev.client_x() as f64;
            let y = ev.client_y() as f64;
            let Some(entry) = v.pointers.iter_mut().find(|p| p.0 == id) else {
                return;
            };
            entry.1 = x;
            entry.2 = y;
            if v.pointers.len() == 2 {
                let (x0, y0) = (v.pointers[0].1, v.pointers[0].2);
                let (x1, y1) = (v.pointers[1].1, v.pointers[1].2);
                let dist = ((x0 - x1).powi(2) + (y0 - y1).powi(2)).sqrt();
                if v.last_pinch > 0.0 && dist > 0.0 {
                    v.cam.dist *= (v.last_pinch / dist) as f32;
                    v.cam.clamp_dist();
                    v.dirty = true;
                }
                v.last_pinch = dist;
                return;
            }
            let Some(drag) = v.drag else {
                return;
            };
            let mx = x - drag.x;
            let my = y - drag.y;
            if let Some(state) = v.drag.as_mut() {
                state.x = x;
                state.y = y;
            }
            match drag.mode {
                DragMode::Rotate => {
                    v.cam.yaw -= (mx * 0.008) as f32;
                    v.cam.pitch =
                        (v.cam.pitch - (my * 0.008) as f32).clamp(-1.45, 1.45);
                }
                DragMode::Pan => {
                    let right = v.cam.right();
                    let k = v.cam.dist * 0.0016;
                    v.cam.target.x -= right.x * mx as f32 * k;
                    v.cam.target.z -= right.z * mx as f32 * k;
                    v.cam.target.y += my as f32 * k;
                }
            }
            v.dirty = true;
        }) as Box<dyn FnMut(PointerEvent)>);
        canvas.add_event_listener_with_callback(
            "pointermove",
            cb.as_ref().unchecked_ref(),
        )?;
        rc.borrow_mut().listeners.push(Box::new(cb));
    }

    // pointerup / pointercancel
    for event_name in ["pointerup", "pointercancel"] {
        let weak = Rc::downgrade(rc);
        let cb = Closure::wrap(Box::new(move |ev: PointerEvent| {
            let Some(v) = weak.upgrade() else {
                return;
            };
            let Ok(mut v) = v.try_borrow_mut() else {
                return;
            };
            let id = ev.pointer_id();
            v.pointers.retain(|p| p.0 != id);
            if v.pointers.len() < 2 {
                v.last_pinch = 0.0;
            }
            if v.pointers.is_empty() {
                v.drag = None;
                let _ = v.canvas.style().set_property("cursor", "grab");
            }
        }) as Box<dyn FnMut(PointerEvent)>);
        canvas.add_event_listener_with_callback(
            event_name,
            cb.as_ref().unchecked_ref(),
        )?;
        rc.borrow_mut().listeners.push(Box::new(cb));
    }

    // contextmenu
    {
        let cb = Closure::wrap(Box::new(move |ev: Event| {
            ev.prevent_default();
        }) as Box<dyn FnMut(Event)>);
        canvas.add_event_listener_with_callback(
            "contextmenu",
            cb.as_ref().unchecked_ref(),
        )?;
        rc.borrow_mut().listeners.push(Box::new(cb));
    }

    // dblclick
    {
        let weak = Rc::downgrade(rc);
        let cb = Closure::wrap(Box::new(move |_ev: Event| {
            if let Some(v) = weak.upgrade()
                && let Ok(mut v) = v.try_borrow_mut()
            {
                v.reset_view();
            }
        }) as Box<dyn FnMut(Event)>);
        canvas.add_event_listener_with_callback(
            "dblclick",
            cb.as_ref().unchecked_ref(),
        )?;
        rc.borrow_mut().listeners.push(Box::new(cb));
    }

    // wheel
    {
        let weak = Rc::downgrade(rc);
        let cb = Closure::wrap(Box::new(move |ev: WheelEvent| {
            ev.prevent_default();
            if let Some(v) = weak.upgrade()
                && let Ok(mut v) = v.try_borrow_mut()
            {
                v.cam.dist *= (ev.delta_y() * 0.0012).exp() as f32;
                v.cam.clamp_dist();
                v.dirty = true;
            }
        }) as Box<dyn FnMut(WheelEvent)>);
        let options = AddEventListenerOptions::new();
        options.set_passive(false);
        canvas
            .add_event_listener_with_callback_and_add_event_listener_options(
                "wheel",
                cb.as_ref().unchecked_ref(),
                &options,
            )?;
        rc.borrow_mut().listeners.push(Box::new(cb));
    }

    // keydown
    {
        let weak = Rc::downgrade(rc);
        let cb = Closure::wrap(Box::new(move |ev: KeyboardEvent| {
            let Some(v) = weak.upgrade() else {
                return;
            };
            let Ok(mut v) = v.try_borrow_mut() else {
                return;
            };
            let pan = v.cam.dist * 0.08;
            let mut handled = true;
            match ev.code().as_str() {
                "ArrowLeft" => v.cam.yaw += 0.14,
                "ArrowRight" => v.cam.yaw -= 0.14,
                "ArrowUp" => {
                    v.cam.pitch = (v.cam.pitch + 0.10).clamp(-1.45, 1.45)
                }
                "ArrowDown" => {
                    v.cam.pitch = (v.cam.pitch - 0.10).clamp(-1.45, 1.45)
                }
                "KeyA" => {
                    let right = v.cam.right();
                    v.cam.target.x += right.x * pan;
                    v.cam.target.z += right.z * pan;
                }
                "KeyD" => {
                    let right = v.cam.right();
                    v.cam.target.x -= right.x * pan;
                    v.cam.target.z -= right.z * pan;
                }
                "KeyW" => v.cam.target.y += pan,
                "KeyS" => v.cam.target.y -= pan,
                "KeyQ" => {
                    v.cam.dist *= 0.9;
                    v.cam.clamp_dist();
                }
                "KeyE" => {
                    v.cam.dist *= 1.1;
                    v.cam.clamp_dist();
                }
                "KeyR" => v.reset_view(),
                "KeyF" => {
                    v.wireframe = !v.wireframe;
                    if let Some(btn) = &v.wire_btn {
                        btn.set_text_content(Some(if v.wireframe {
                            "Wire on"
                        } else {
                            "Wire"
                        }));
                    }
                }
                "Space" => {
                    v.auto_rotate = !v.auto_rotate;
                    if let Some(btn) = &v.spin_btn {
                        btn.set_text_content(Some(if v.auto_rotate {
                            "Spin on"
                        } else {
                            "Spin"
                        }));
                    }
                }
                _ => handled = false,
            }
            if handled {
                ev.prevent_default();
                v.dirty = true;
            }
        }) as Box<dyn FnMut(KeyboardEvent)>);
        canvas.add_event_listener_with_callback(
            "keydown",
            cb.as_ref().unchecked_ref(),
        )?;
        rc.borrow_mut().listeners.push(Box::new(cb));
    }
    Ok(())
}

fn observe_visibility(rc: &Rc<RefCell<Viewer>>) -> Result<(), JsValue> {
    let host = rc.borrow().host.clone();
    let weak = Rc::downgrade(rc);
    let cb = Closure::wrap(Box::new(move |entries: js_sys::Array| {
        if entries.length() == 0 {
            return;
        }
        let item = entries.get(0);
        let Some(entry) = item.dyn_ref::<IntersectionObserverEntry>() else {
            return;
        };
        let intersecting = entry.is_intersecting();
        if let Some(v) = weak.upgrade()
            && let Ok(mut v) = v.try_borrow_mut()
        {
            v.visible = intersecting;
            if intersecting {
                v.release = false;
                v.dirty = true;
            } else {
                // Free the WebGL context; the viewer is recreated on return.
                v.release = true;
            }
        }
    }) as Box<dyn FnMut(js_sys::Array)>);
    let init = IntersectionObserverInit::new();
    init.set_root_margin("200px");
    let Ok(observer) = IntersectionObserver::new_with_options(
        cb.as_ref().unchecked_ref(),
        &init,
    ) else {
        return Ok(());
    };
    observer.observe(&host);
    let mut v = rc.borrow_mut();
    v.observer = Some(observer);
    v.listeners.push(Box::new(cb));
    Ok(())
}

fn load_mesh(rc: &Rc<RefCell<Viewer>>, src: String) {
    let weak = Rc::downgrade(rc);
    wasm_bindgen_futures::spawn_local(async move {
        use wasm_bindgen_futures::JsFuture;
        let Some(window) = web_sys::window() else {
            return;
        };
        let Ok(response) = JsFuture::from(window.fetch_with_str(&src)).await
        else {
            return;
        };
        let Ok(response) = response.dyn_into::<web_sys::Response>() else {
            return;
        };
        if !response.ok() {
            return;
        }
        let Ok(text) = response.text() else {
            return;
        };
        let Ok(text) = JsFuture::from(text).await else {
            return;
        };
        let Some(text) = text.as_string() else {
            return;
        };
        let Ok(mesh) = serde_json::from_str::<MeshJson>(&text) else {
            return;
        };
        let Some(rc) = weak.upgrade() else {
            return;
        };
        let Ok(mut v) = rc.try_borrow_mut() else {
            return;
        };
        if v.install_mesh(&mesh).is_err() {
            let _ = v.host.class_list().add_1("viewer-unavailable");
        }
    });
}

fn load_scene(rc: &Rc<RefCell<Viewer>>, src: String) {
    let weak = Rc::downgrade(rc);
    wasm_bindgen_futures::spawn_local(async move {
        use wasm_bindgen_futures::JsFuture;
        let Some(window) = web_sys::window() else {
            return;
        };
        let Ok(response) = JsFuture::from(window.fetch_with_str(&src)).await
        else {
            return;
        };
        let Ok(response) = response.dyn_into::<web_sys::Response>() else {
            return;
        };
        if !response.ok() {
            return;
        }
        let Ok(buffer) = response.array_buffer() else {
            return;
        };
        let Ok(buffer) = JsFuture::from(buffer).await else {
            return;
        };
        let bytes = js_sys::Uint8Array::new(&buffer).to_vec();
        let scene = match scene_file::decode(&bytes) {
            Ok(scene) => scene,
            Err(err) => {
                web_sys::console::warn_1(&JsValue::from_str(&format!(
                    "montrs 3d viewer: {err}"
                )));
                return;
            }
        };
        let Some(rc) = weak.upgrade() else {
            return;
        };
        let Ok(mut v) = rc.try_borrow_mut() else {
            return;
        };
        if v.install_scene(&scene).is_err() {
            let _ = v.host.class_list().add_1("viewer-unavailable");
        }
    });
}

fn try_create(host: Element) {
    if host.has_attribute("data-viewer-init") {
        return;
    }
    let _ = host.set_attribute("data-viewer-init", "1");
    match Viewer::create(host.clone()) {
        Ok(viewer) => INSTANCES.with(|inst| inst.borrow_mut().push(viewer)),
        Err(_) => {
            let _ = host.class_list().add_1("viewer-unavailable");
        }
    }
}

fn observe_pending(host: &Element) {
    LAZY_OBSERVER.with(|slot| {
        if slot.borrow().is_none() {
            let cb = Closure::wrap(Box::new(move |entries: js_sys::Array| {
                for i in 0..entries.length() {
                    let item = entries.get(i);
                    let Some(entry) =
                        item.dyn_ref::<IntersectionObserverEntry>()
                    else {
                        continue;
                    };
                    if !entry.is_intersecting() {
                        continue;
                    }
                    let target = entry.target();
                    let _ = target.remove_attribute("data-viewer-pending");
                    try_create(target);
                }
            })
                as Box<dyn FnMut(js_sys::Array)>);
            let init = IntersectionObserverInit::new();
            init.set_root_margin("200px");
            if let Ok(observer) = IntersectionObserver::new_with_options(
                cb.as_ref().unchecked_ref(),
                &init,
            ) {
                observer.observe(host);
                *slot.borrow_mut() = Some(observer);
                LAZY_CLOSURE.with(|c| *c.borrow_mut() = Some(Box::new(cb)));
            }
        } else if let Some(observer) = slot.borrow().as_ref() {
            observer.observe(host);
        }
    });
}

fn release_viewer(rc: &Rc<RefCell<Viewer>>) {
    let host = {
        let v = rc.borrow();
        // Explicitly lose the GL context so the browser frees a context slot
        // right away instead of waiting for garbage collection.
        if let Ok(Some(ext)) = v.gl.get_extension("WEBGL_lose_context")
            && let Ok(func) =
                Reflect::get(&ext, &JsValue::from_str("loseContext"))
            && let Ok(func) = func.dyn_into::<js_sys::Function>()
        {
            let _ = func.call0(&ext);
        }
        if let Some(observer) = &v.observer {
            observer.disconnect();
        }
        v.host.clone()
    };
    let _ = host.set_inner_html("");
    let _ = host.class_list().remove_1("viewer-ready");
    let _ = host.class_list().remove_1("viewer-unavailable");
    let _ = host.remove_attribute("data-viewer-init");
    if let Some(parent) = host.parent_element()
        && let Ok(nodes) =
            parent.query_selector_all(".demo-preview,.viewer-fallback")
    {
        for i in 0..nodes.length() {
            if let Some(node) = nodes.item(i)
                && let Ok(el) = node.dyn_into::<HtmlElement>()
            {
                let _ = el.style().set_property("opacity", "1");
                let _ = el.style().set_property("pointer-events", "auto");
            }
        }
    }
    let _ = host.set_attribute("data-viewer-pending", "1");
    observe_pending(&host);
}

fn scan() {
    let Some(window) = web_sys::window() else {
        return;
    };
    let Some(document) = window.document() else {
        return;
    };
    let Ok(nodes) = document.query_selector_all(
        "[data-3d-viewer]:not([data-viewer-init]):not([data-viewer-pending])",
    ) else {
        return;
    };
    for i in 0..nodes.length() {
        let Some(node) = nodes.item(i) else {
            continue;
        };
        let Ok(host) = node.dyn_into::<Element>() else {
            continue;
        };
        let _ = host.set_attribute("data-viewer-pending", "1");
        observe_pending(&host);
    }
}

fn observe_dom() {
    let Some(window) = web_sys::window() else {
        return;
    };
    let Some(document) = window.document() else {
        return;
    };
    let Some(body) = document.body() else {
        return;
    };
    let cb = Closure::wrap(Box::new(move |_records: js_sys::Array| {
        scan();
    }) as Box<dyn FnMut(js_sys::Array)>);
    let Ok(observer) = MutationObserver::new(cb.as_ref().unchecked_ref())
    else {
        return;
    };
    let init = MutationObserverInit::new();
    init.set_child_list(true);
    init.set_subtree(true);
    let _ = observer.observe_with_options(&body, &init);
    DOM_CLOSURE.with(|slot| *slot.borrow_mut() = Some(Box::new(cb)));
    DOM_OBSERVER.with(|slot| *slot.borrow_mut() = Some(observer));
}

fn tick_all(now: f64) {
    let last = LAST_FRAME.with(|c| c.replace(now));
    let dt = if last > 0.0 {
        ((now - last) * 0.001).min(0.05)
    } else {
        0.016
    };
    let dt = if dt.is_finite() && dt > 0.0 {
        dt
    } else {
        0.016
    };
    let current: Vec<Rc<RefCell<Viewer>>> =
        INSTANCES.with(|inst| inst.borrow().clone());
    let mut keep = Vec::with_capacity(current.len());
    for rc in current {
        let alive = { rc.borrow().host.is_connected() };
        if !alive {
            continue;
        }
        if let Ok(mut viewer) = rc.try_borrow_mut() {
            viewer.tick(now, dt);
        }
        let release = rc.borrow().release;
        if release {
            release_viewer(&rc);
        } else {
            keep.push(rc);
        }
    }
    INSTANCES.with(|inst| *inst.borrow_mut() = keep);
}

fn start_loop() {
    let Some(window) = web_sys::window() else {
        return;
    };
    let holder: FrameClosure = Rc::new(RefCell::new(None));
    let next = holder.clone();
    *holder.borrow_mut() = Some(Closure::wrap(Box::new(move |now: f64| {
        tick_all(now);
        if let Some(win) = web_sys::window()
            && let Some(cb) = next.borrow().as_ref()
        {
            let _ = win.request_animation_frame(cb.as_ref().unchecked_ref());
        }
    }) as Box<dyn FnMut(f64)>));
    if let Some(cb) = holder.borrow().as_ref() {
        let _ = window.request_animation_frame(cb.as_ref().unchecked_ref());
    }
    LOOP_CLOSURE.with(|slot| *slot.borrow_mut() = Some(holder));
}
