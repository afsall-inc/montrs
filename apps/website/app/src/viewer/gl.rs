// This file is part of montrs.
// Copyright (C) 2026-Present Afsall Inc.
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Thin WebGL1 wrapper used by the website 3D viewer.
//!
//! Matrices are uploaded column-major (WebGL's native layout) and the mesh
//! shader uses a two-light GGX + hemisphere-ambient model with an environment
//! reflection term, filmic tone mapping and gamma encoding, so the interactive
//! models match the look of the pre-rendered gallery stills. Scene files
//! (`M3D1`) additionally carry per-vertex colour, emission and
//! metal/roughness/transmission attributes.

use crate::viewer::{
    mesh::MeshData,
    scene_file::{SceneBuffers, SceneMaterial},
};
use js_sys::Float32Array;
use montrs_math::{Mat4, Vec3};
use wasm_bindgen::{JsCast, JsValue};
use web_sys::{
    WebGlBuffer, WebGlProgram, WebGlRenderingContext as Gl, WebGlShader,
    WebGlUniformLocation,
};

/// Convert a `montrs-math` matrix (column-major storage, row-major
/// `to_array`) into the column-major 16-float layout `uniformMatrix4fv`
/// expects with `transpose = false`.
fn column_major(m: &Mat4) -> [f32; 16] {
    let mut out = [0.0f32; 16];
    for (c, col) in m.cols.iter().enumerate() {
        out[c * 4] = col.x;
        out[c * 4 + 1] = col.y;
        out[c * 4 + 2] = col.z;
        out[c * 4 + 3] = col.w;
    }
    out
}

/// Inverse-transpose of the upper 3x3, used to transform normals under
/// non-uniform scale.
fn normal_matrix(m: &Mat4) -> [f32; 16] {
    let inv = m
        .try_inverse()
        .map(|inv| inv.transpose())
        .unwrap_or_else(Mat4::identity);
    column_major(&inv)
}

/// Lighting environment shared by every draw call in one frame.
#[derive(Clone, Copy, Debug)]
pub struct SceneLight {
    /// Direction from the surface towards the key light (need not be unit).
    pub dir: [f32; 3],
    /// Key light colour (hue normalised).
    pub color: [f32; 3],
    /// Uniform environment radiance used for ambient and reflections.
    pub env: [f32; 3],
}

impl Default for SceneLight {
    fn default() -> Self {
        Self {
            dir: [0.55, 0.85, 0.65],
            color: [1.0, 1.0, 1.0],
            env: [0.10, 0.11, 0.145],
        }
    }
}

const MESH_VS: &str = r#"
attribute vec3 aPos;
attribute vec3 aNormal;
attribute vec3 aColor;
attribute vec3 aEmit;
attribute vec3 aMat;
uniform mat4 uModel;
uniform mat4 uNormalMat;
uniform mat4 uViewProj;
varying vec3 vNormal;
varying vec3 vWorld;
varying vec3 vColor;
varying vec3 vEmit;
varying vec3 vMat;
void main() {
  vec4 w = uModel * vec4(aPos, 1.0);
  vWorld = w.xyz;
  vNormal = mat3(uNormalMat) * aNormal;
  vColor = aColor;
  vEmit = aEmit;
  vMat = aMat;
  gl_Position = uViewProj * w;
}
"#;

const MESH_FS: &str = r#"
#ifdef GL_FRAGMENT_PRECISION_HIGH
precision highp float;
#else
precision mediump float;
#endif
varying vec3 vNormal;
varying vec3 vWorld;
varying vec3 vColor;
varying vec3 vEmit;
varying vec3 vMat;
uniform vec3 uColor;
uniform float uUseVertexMat;
uniform vec3 uLightDir;
uniform vec3 uKeyColor;
uniform vec3 uEnv;
uniform vec3 uEye;
uniform float uOpacity;
void main() {
  vec3 n = normalize(vNormal);
  if (!gl_FrontFacing) n = -n;
  vec3 v = normalize(uEye - vWorld);
  vec3 base = mix(uColor, vColor, uUseVertexMat);
  vec3 emit = vEmit * uUseVertexMat;
  float metal = vMat.x * uUseVertexMat;
  float rough = clamp(mix(0.38, vMat.y, uUseVertexMat), 0.06, 1.0);
  float trans = vMat.z * uUseVertexMat;

  vec3 l = normalize(uLightDir);
  float ndl = max(dot(n, l), 0.0);
  float ndv = max(dot(n, v), 0.001);
  vec3 h = normalize(l + v);
  float ndh = max(dot(n, h), 0.0);
  float vdh = max(dot(v, h), 0.0);

  // GGX specular lobe.
  float a = rough * rough;
  float a2 = a * a;
  float denom = ndh * ndh * (a2 - 1.0) + 1.0;
  float ggx = a2 / (3.14159265 * denom * denom);
  float fres = 0.04 + 0.96 * pow(1.0 - vdh, 5.0);
  vec3 specCol = mix(vec3(0.04), base, metal);
  vec3 spec = specCol * (fres * ggx * ndl * 0.65) * uKeyColor;

  // Diffuse albedo; glass keeps only a little diffuse body colour.
  vec3 diffuseCol = base * (1.0 - metal) * (1.0 - trans * 0.78);

  // Cool fill light from the opposite side.
  vec3 fillDir = normalize(vec3(-l.x, 0.35 + l.y * 0.3, -l.z));
  float fill = max(dot(n, fillDir), 0.0) * 0.26;

  // Hemisphere ambient from the environment.
  vec3 envBase = max(uEnv, vec3(0.015));
  float sky = 0.5 + 0.5 * n.y;
  vec3 ambient = mix(envBase * 0.55, envBase * 2.2, sky);

  // Environment reflection: gradient plus a highlight towards the key light.
  vec3 r = reflect(-v, n);
  float horizon = smoothstep(-0.35, 0.35, r.y);
  vec3 envRefl = mix(envBase * 1.6, envBase * 3.2, horizon);
  envRefl += uKeyColor * pow(max(dot(r, l), 0.0), 24.0) * 1.5;
  float fresV = pow(1.0 - ndv, 5.0);
  vec3 fresnel = mix(specCol, vec3(1.0), fresV * (1.0 - rough * 0.6));
  vec3 refl = envRefl * fresnel * (1.0 - rough * 0.75) * (0.35 + 0.65 * metal);

  float rim = pow(1.0 - ndv, 3.0) * 0.22;
  vec3 c = diffuseCol * (ambient + uKeyColor * 1.15 * ndl + uKeyColor * fill);
  c += spec + refl + vec3(0.32, 0.42, 0.62) * rim * (1.0 - metal * 0.5);
  c += emit;

  // Filmic tone map and sRGB encode.
  c = (c * (2.51 * c + 0.03)) / (c * (2.43 * c + 0.59) + 0.14);
  c = pow(clamp(c, 0.0, 1.0), vec3(1.0 / 2.2));
  gl_FragColor = vec4(c, uOpacity);
}
"#;

const LINE_VS: &str = r#"
attribute vec3 aPos;
uniform mat4 uModel;
uniform mat4 uViewProj;
void main() {
  gl_Position = uViewProj * uModel * vec4(aPos, 1.0);
}
"#;

const LINE_FS: &str = r#"
precision mediump float;
uniform vec4 uColor;
void main() { gl_FragColor = uColor; }
"#;

/// Attribute and uniform locations of the mesh shader.
pub struct MeshProgram {
    pub program: WebGlProgram,
    a_pos: u32,
    a_normal: u32,
    a_color: u32,
    a_emit: u32,
    a_mat: u32,
    u_model: Option<WebGlUniformLocation>,
    u_normal_mat: Option<WebGlUniformLocation>,
    u_view_proj: Option<WebGlUniformLocation>,
    u_color: Option<WebGlUniformLocation>,
    u_use_vertex_mat: Option<WebGlUniformLocation>,
    u_light_dir: Option<WebGlUniformLocation>,
    u_key_color: Option<WebGlUniformLocation>,
    u_env: Option<WebGlUniformLocation>,
    u_eye: Option<WebGlUniformLocation>,
    u_opacity: Option<WebGlUniformLocation>,
}

/// Attribute and uniform locations of the line shader.
pub struct LineProgram {
    pub program: WebGlProgram,
    a_pos: u32,
    u_model: Option<WebGlUniformLocation>,
    u_view_proj: Option<WebGlUniformLocation>,
    u_color: Option<WebGlUniformLocation>,
}

fn compile(gl: &Gl, kind: u32, source: &str) -> Result<WebGlShader, JsValue> {
    let shader = gl
        .create_shader(kind)
        .ok_or_else(|| JsValue::from_str("createShader failed"))?;
    gl.shader_source(&shader, source);
    gl.compile_shader(&shader);
    let ok = gl
        .get_shader_parameter(&shader, Gl::COMPILE_STATUS)
        .as_bool()
        .unwrap_or(false);
    if ok {
        Ok(shader)
    } else {
        Err(JsValue::from_str(
            &gl.get_shader_info_log(&shader)
                .unwrap_or_else(|| "shader compile failed".to_string()),
        ))
    }
}

fn link(
    gl: &Gl,
    vertex: &str,
    fragment: &str,
) -> Result<WebGlProgram, JsValue> {
    let vs = compile(gl, Gl::VERTEX_SHADER, vertex)?;
    let fs = compile(gl, Gl::FRAGMENT_SHADER, fragment)?;
    let program = gl
        .create_program()
        .ok_or_else(|| JsValue::from_str("createProgram failed"))?;
    gl.attach_shader(&program, &vs);
    gl.attach_shader(&program, &fs);
    gl.link_program(&program);
    let ok = gl
        .get_program_parameter(&program, Gl::LINK_STATUS)
        .as_bool()
        .unwrap_or(false);
    gl.delete_shader(Some(&vs));
    gl.delete_shader(Some(&fs));
    if ok {
        Ok(program)
    } else {
        Err(JsValue::from_str(
            &gl.get_program_info_log(&program)
                .unwrap_or_else(|| "program link failed".to_string()),
        ))
    }
}

fn attrib(gl: &Gl, program: &WebGlProgram, name: &str) -> Result<u32, JsValue> {
    let location = gl.get_attrib_location(program, name);
    if location < 0 {
        Err(JsValue::from_str(&format!("missing attribute {name}")))
    } else {
        Ok(location as u32)
    }
}

impl MeshProgram {
    /// Compile and link the mesh shader.
    pub fn new(gl: &Gl) -> Result<Self, JsValue> {
        let program = link(gl, MESH_VS, MESH_FS)?;
        Ok(Self {
            a_pos: attrib(gl, &program, "aPos")?,
            a_normal: attrib(gl, &program, "aNormal")?,
            a_color: attrib(gl, &program, "aColor")?,
            a_emit: attrib(gl, &program, "aEmit")?,
            a_mat: attrib(gl, &program, "aMat")?,
            u_model: gl.get_uniform_location(&program, "uModel"),
            u_normal_mat: gl.get_uniform_location(&program, "uNormalMat"),
            u_view_proj: gl.get_uniform_location(&program, "uViewProj"),
            u_color: gl.get_uniform_location(&program, "uColor"),
            u_use_vertex_mat: gl
                .get_uniform_location(&program, "uUseVertexMat"),
            u_light_dir: gl.get_uniform_location(&program, "uLightDir"),
            u_key_color: gl.get_uniform_location(&program, "uKeyColor"),
            u_env: gl.get_uniform_location(&program, "uEnv"),
            u_eye: gl.get_uniform_location(&program, "uEye"),
            u_opacity: gl.get_uniform_location(&program, "uOpacity"),
            program,
        })
    }
}

impl LineProgram {
    /// Compile and link the line shader.
    pub fn new(gl: &Gl) -> Result<Self, JsValue> {
        let program = link(gl, LINE_VS, LINE_FS)?;
        Ok(Self {
            a_pos: attrib(gl, &program, "aPos")?,
            u_model: gl.get_uniform_location(&program, "uModel"),
            u_view_proj: gl.get_uniform_location(&program, "uViewProj"),
            u_color: gl.get_uniform_location(&program, "uColor"),
            program,
        })
    }
}

fn upload_buffer(gl: &Gl, values: &[f32]) -> Result<WebGlBuffer, JsValue> {
    let buffer = gl
        .create_buffer()
        .ok_or_else(|| JsValue::from_str("createBuffer failed"))?;
    gl.bind_buffer(Gl::ARRAY_BUFFER, Some(&buffer));
    let array = Float32Array::from(values);
    gl.buffer_data_with_array_buffer_view(
        Gl::ARRAY_BUFFER,
        &array,
        Gl::STATIC_DRAW,
    );
    Ok(buffer)
}

/// Build the line list that outlines every triangle edge of a position stream.
pub fn wire_from_positions(positions: &[f32]) -> Vec<f32> {
    let mut out = Vec::with_capacity(positions.len() * 2);
    for chunk in positions.chunks_exact(9) {
        let a = &chunk[0..3];
        let b = &chunk[3..6];
        let c = &chunk[6..9];
        out.extend_from_slice(a);
        out.extend_from_slice(b);
        out.extend_from_slice(b);
        out.extend_from_slice(c);
        out.extend_from_slice(c);
        out.extend_from_slice(a);
    }
    out
}

/// GPU buffers for one primitive (solid mesh + wireframe line list).
///
/// Scene meshes also carry per-vertex material attributes (colour, emission,
/// metal/roughness/transmission); primitive meshes leave them empty.
pub struct Prim {
    pos: WebGlBuffer,
    nor: WebGlBuffer,
    wire: WebGlBuffer,
    color: Option<WebGlBuffer>,
    emission: Option<WebGlBuffer>,
    params: Option<WebGlBuffer>,
    /// Number of vertices in the triangle list.
    pub count: i32,
    /// Number of vertices in the line list.
    pub wire_count: i32,
}

impl Prim {
    /// Upload a CPU mesh and its wireframe to the GPU.
    pub fn upload(gl: &Gl, mesh: &MeshData) -> Result<Self, JsValue> {
        let pos = upload_buffer(gl, &mesh.positions)?;
        let nor = upload_buffer(gl, &mesh.normals)?;
        let wire = upload_buffer(gl, &mesh.wire_positions())?;
        Ok(Self {
            pos,
            nor,
            wire,
            color: None,
            emission: None,
            params: None,
            count: (mesh.positions.len() / 3) as i32,
            wire_count: (mesh.positions.len() / 9 * 6) as i32,
        })
    }

    /// Upload a scene mesh with per-vertex material attributes.
    pub fn upload_scene(
        gl: &Gl,
        buffers: &SceneBuffers,
    ) -> Result<Self, JsValue> {
        let pos = upload_buffer(gl, &buffers.positions)?;
        let nor = upload_buffer(gl, &buffers.normals)?;
        let color = upload_buffer(gl, &buffers.colors)?;
        let emission = upload_buffer(gl, &buffers.emission)?;
        let params = upload_buffer(gl, &buffers.params)?;
        let wire = upload_buffer(gl, &wire_from_positions(&buffers.positions))?;
        Ok(Self {
            pos,
            nor,
            wire,
            color: Some(color),
            emission: Some(emission),
            params: Some(params),
            count: buffers.vertex_count(),
            wire_count: (buffers.positions.len() / 3) as i32,
        })
    }

    /// Upload a raw line list (for example the ground grid).
    pub fn upload_lines(gl: &Gl, lines: &[f32]) -> Result<Self, JsValue> {
        let pos = upload_buffer(gl, lines)?;
        let nor = upload_buffer(gl, &[])?;
        let wire = upload_buffer(gl, lines)?;
        Ok(Self {
            pos,
            nor,
            wire,
            color: None,
            emission: None,
            params: None,
            count: 0,
            wire_count: (lines.len() / 3) as i32,
        })
    }

    /// Draw the solid mesh with the PBR-style mesh shader.
    pub fn draw_mesh(
        &self,
        gl: &Gl,
        program: &MeshProgram,
        model: &Mat4,
        view_proj: &Mat4,
        color: [f32; 3],
        eye: Vec3,
    ) {
        self.draw_inner(
            gl,
            program,
            model,
            view_proj,
            color,
            eye,
            &SceneLight::default(),
            1.0,
            false,
        );
    }

    /// Draw a scene mesh using its per-vertex material attributes.
    pub fn draw_scene(
        &self,
        gl: &Gl,
        program: &MeshProgram,
        model: &Mat4,
        view_proj: &Mat4,
        eye: Vec3,
        light: &SceneLight,
        opacity: f32,
    ) {
        let use_vertex_mat = self.color.is_some();
        self.draw_inner(
            gl,
            program,
            model,
            view_proj,
            [0.8, 0.8, 0.8],
            eye,
            light,
            opacity,
            use_vertex_mat,
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_inner(
        &self,
        gl: &Gl,
        program: &MeshProgram,
        model: &Mat4,
        view_proj: &Mat4,
        color: [f32; 3],
        eye: Vec3,
        light: &SceneLight,
        opacity: f32,
        use_vertex_mat: bool,
    ) {
        gl.use_program(Some(&program.program));
        gl.uniform_matrix4fv_with_f32_array(
            program.u_model.as_ref(),
            false,
            &column_major(model),
        );
        gl.uniform_matrix4fv_with_f32_array(
            program.u_normal_mat.as_ref(),
            false,
            &normal_matrix(model),
        );
        gl.uniform_matrix4fv_with_f32_array(
            program.u_view_proj.as_ref(),
            false,
            &column_major(view_proj),
        );
        gl.uniform3f(program.u_color.as_ref(), color[0], color[1], color[2]);
        gl.uniform1f(
            program.u_use_vertex_mat.as_ref(),
            if use_vertex_mat { 1.0 } else { 0.0 },
        );
        gl.uniform3f(
            program.u_light_dir.as_ref(),
            light.dir[0],
            light.dir[1],
            light.dir[2],
        );
        gl.uniform3f(
            program.u_key_color.as_ref(),
            light.color[0],
            light.color[1],
            light.color[2],
        );
        gl.uniform3f(
            program.u_env.as_ref(),
            light.env[0],
            light.env[1],
            light.env[2],
        );
        gl.uniform3f(program.u_eye.as_ref(), eye.x, eye.y, eye.z);
        gl.uniform1f(program.u_opacity.as_ref(), opacity);

        gl.bind_buffer(Gl::ARRAY_BUFFER, Some(&self.pos));
        gl.enable_vertex_attrib_array(program.a_pos);
        gl.vertex_attrib_pointer_with_i32(
            program.a_pos,
            3,
            Gl::FLOAT,
            false,
            0,
            0,
        );
        gl.bind_buffer(Gl::ARRAY_BUFFER, Some(&self.nor));
        gl.enable_vertex_attrib_array(program.a_normal);
        gl.vertex_attrib_pointer_with_i32(
            program.a_normal,
            3,
            Gl::FLOAT,
            false,
            0,
            0,
        );

        let bind_extra = |buffer: &WebGlBuffer, loc: u32| {
            gl.bind_buffer(Gl::ARRAY_BUFFER, Some(buffer));
            gl.enable_vertex_attrib_array(loc);
            gl.vertex_attrib_pointer_with_i32(loc, 3, Gl::FLOAT, false, 0, 0);
        };
        if use_vertex_mat {
            if let (Some(c), Some(e), Some(p)) =
                (&self.color, &self.emission, &self.params)
            {
                bind_extra(c, program.a_color);
                bind_extra(e, program.a_emit);
                bind_extra(p, program.a_mat);
            }
        } else {
            for loc in [program.a_color, program.a_emit, program.a_mat] {
                gl.disable_vertex_attrib_array(loc);
                gl.vertex_attrib3f(loc, 0.0, 0.0, 0.0);
            }
        }

        gl.draw_arrays(Gl::TRIANGLES, 0, self.count);
    }

    /// Draw the wireframe line list.
    pub fn draw_wire(
        &self,
        gl: &Gl,
        program: &LineProgram,
        model: &Mat4,
        view_proj: &Mat4,
        color: [f32; 3],
        alpha: f32,
    ) {
        gl.use_program(Some(&program.program));
        gl.uniform_matrix4fv_with_f32_array(
            program.u_model.as_ref(),
            false,
            &column_major(model),
        );
        gl.uniform_matrix4fv_with_f32_array(
            program.u_view_proj.as_ref(),
            false,
            &column_major(view_proj),
        );
        gl.uniform4f(
            program.u_color.as_ref(),
            color[0],
            color[1],
            color[2],
            alpha,
        );
        gl.bind_buffer(Gl::ARRAY_BUFFER, Some(&self.wire));
        gl.enable_vertex_attrib_array(program.a_pos);
        gl.vertex_attrib_pointer_with_i32(
            program.a_pos,
            3,
            Gl::FLOAT,
            false,
            0,
            0,
        );
        gl.draw_arrays(Gl::LINES, 0, self.wire_count);
    }
}

/// Light and environment derived from a scene file's material palette.
pub fn scene_light(
    env: [f32; 3],
    key_dir: [f32; 3],
    key_color: [f32; 3],
) -> SceneLight {
    SceneLight {
        dir: key_dir,
        color: key_color,
        env,
    }
}

/// Pick the most common base colour among opaque materials; used for wireframes.
pub fn palette_wire_color(materials: &[SceneMaterial]) -> [f32; 3] {
    for m in materials {
        if m.transmission <= 0.2 {
            return [
                (m.base[0] * 0.6 + 0.35).min(1.0),
                (m.base[1] * 0.6 + 0.4).min(1.0),
                (m.base[2] * 0.6 + 0.55).min(1.0),
            ];
        }
    }
    [0.48, 0.68, 1.0]
}

/// Acquire a WebGL1 context for the canvas.
pub fn context(canvas: &web_sys::HtmlCanvasElement) -> Option<Gl> {
    let options = js_sys::Object::new();
    let _ = js_sys::Reflect::set(
        &options,
        &JsValue::from_str("antialias"),
        &JsValue::TRUE,
    );
    let _ = js_sys::Reflect::set(
        &options,
        &JsValue::from_str("alpha"),
        &JsValue::FALSE,
    );
    let _ = js_sys::Reflect::set(
        &options,
        &JsValue::from_str("preserveDrawingBuffer"),
        &JsValue::TRUE,
    );
    let object = canvas
        .get_context_with_context_options("webgl", &options)
        .ok()
        .flatten()
        .or_else(|| {
            canvas
                .get_context_with_context_options(
                    "experimental-webgl",
                    &options,
                )
                .ok()
                .flatten()
        })?;
    object.dyn_into::<Gl>().ok()
}
