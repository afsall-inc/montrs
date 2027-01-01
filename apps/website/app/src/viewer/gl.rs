// This file is part of montrs.
// Copyright (C) 2026-Present Afsall Inc.
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Thin WebGL1 wrapper used by the website 3D viewer.
//!
//! The shaders are the same simple Lambert + specular + rim model the previous
//! JavaScript viewer used, so the visual output is unchanged while every line
//! of glue code is now Rust.

use crate::viewer::mesh::MeshData;
use js_sys::Float32Array;
use montrs_math::{Mat4, Vec3};
use wasm_bindgen::{JsCast, JsValue};
use web_sys::{
    WebGlBuffer, WebGlProgram, WebGlRenderingContext as Gl, WebGlShader,
    WebGlUniformLocation,
};

const MESH_VS: &str = r#"
attribute vec3 aPos;
attribute vec3 aNormal;
uniform mat4 uModel;
uniform mat4 uViewProj;
varying vec3 vNormal;
varying vec3 vWorld;
void main() {
  vec4 w = uModel * vec4(aPos, 1.0);
  vWorld = w.xyz;
  vNormal = mat3(uModel) * aNormal;
  gl_Position = uViewProj * w;
}
"#;

const MESH_FS: &str = r#"
precision mediump float;
varying vec3 vNormal;
varying vec3 vWorld;
uniform vec3 uColor;
uniform vec3 uLightDir;
uniform vec3 uEye;
void main() {
  vec3 n = normalize(vNormal);
  if (!gl_FrontFacing) n = -n;
  vec3 l = normalize(uLightDir);
  float d = max(dot(n, l), 0.0);
  vec3 v = normalize(uEye - vWorld);
  vec3 h = normalize(l + v);
  float s = pow(max(dot(n, h), 0.0), 48.0) * 0.45;
  float rim = pow(1.0 - max(dot(n, v), 0.0), 2.5) * 0.35;
  vec3 c = uColor * (0.25 + 0.8 * d) + vec3(1.0, 0.98, 0.94) * s + uColor * rim;
  gl_FragColor = vec4(c, 1.0);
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
    u_model: Option<WebGlUniformLocation>,
    u_view_proj: Option<WebGlUniformLocation>,
    u_color: Option<WebGlUniformLocation>,
    u_light_dir: Option<WebGlUniformLocation>,
    u_eye: Option<WebGlUniformLocation>,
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
            u_model: gl.get_uniform_location(&program, "uModel"),
            u_view_proj: gl.get_uniform_location(&program, "uViewProj"),
            u_color: gl.get_uniform_location(&program, "uColor"),
            u_light_dir: gl.get_uniform_location(&program, "uLightDir"),
            u_eye: gl.get_uniform_location(&program, "uEye"),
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

/// GPU buffers for one primitive (solid mesh + wireframe line list).
pub struct Prim {
    pos: WebGlBuffer,
    nor: WebGlBuffer,
    wire: WebGlBuffer,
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
            count: (mesh.positions.len() / 3) as i32,
            wire_count: (mesh.positions.len() / 9 * 6) as i32,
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
            count: 0,
            wire_count: (lines.len() / 3) as i32,
        })
    }

    /// Draw the solid mesh with the Lambert shader.
    pub fn draw_mesh(
        &self,
        gl: &Gl,
        program: &MeshProgram,
        model: &Mat4,
        view_proj: &Mat4,
        color: [f32; 3],
        eye: Vec3,
    ) {
        gl.use_program(Some(&program.program));
        gl.uniform_matrix4fv_with_f32_array(
            program.u_model.as_ref(),
            false,
            &model.to_array(),
        );
        gl.uniform_matrix4fv_with_f32_array(
            program.u_view_proj.as_ref(),
            false,
            &view_proj.to_array(),
        );
        gl.uniform3f(program.u_color.as_ref(), color[0], color[1], color[2]);
        gl.uniform3f(program.u_light_dir.as_ref(), 0.55, 0.85, 0.65);
        gl.uniform3f(program.u_eye.as_ref(), eye.x, eye.y, eye.z);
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
            &model.to_array(),
        );
        gl.uniform_matrix4fv_with_f32_array(
            program.u_view_proj.as_ref(),
            false,
            &view_proj.to_array(),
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
