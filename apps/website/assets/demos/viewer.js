/* MontRS interactive 3D viewer — no dependencies, WebGL1. */
(function () {
  "use strict";
  if (window.__montrs3d) return;
  window.__montrs3d = true;

  var MESH_VS = [
    "attribute vec3 aPos;",
    "attribute vec3 aNormal;",
    "uniform mat4 uModel;",
    "uniform mat4 uViewProj;",
    "varying vec3 vNormal;",
    "varying vec3 vWorld;",
    "void main() {",
    "  vec4 w = uModel * vec4(aPos, 1.0);",
    "  vWorld = w.xyz;",
    "  vNormal = mat3(uModel) * aNormal;",
    "  gl_Position = uViewProj * w;",
    "}"
  ].join("\n");

  var MESH_FS = [
    "precision mediump float;",
    "varying vec3 vNormal;",
    "varying vec3 vWorld;",
    "uniform vec3 uColor;",
    "uniform vec3 uLightDir;",
    "uniform vec3 uEye;",
    "void main() {",
    "  vec3 n = normalize(vNormal);",
    "  if (!gl_FrontFacing) n = -n;",
    "  vec3 l = normalize(uLightDir);",
    "  float d = max(dot(n, l), 0.0);",
    "  vec3 v = normalize(uEye - vWorld);",
    "  vec3 h = normalize(l + v);",
    "  float s = pow(max(dot(n, h), 0.0), 48.0) * 0.45;",
    "  float rim = pow(1.0 - max(dot(n, v), 0.0), 2.5) * 0.35;",
    "  vec3 c = uColor * (0.25 + 0.8 * d) + vec3(1.0, 0.98, 0.94) * s + uColor * rim;",
    "  gl_FragColor = vec4(c, 1.0);",
    "}"
  ].join("\n");

  var LINE_VS = [
    "attribute vec3 aPos;",
    "uniform mat4 uModel;",
    "uniform mat4 uViewProj;",
    "void main() {",
    "  gl_Position = uViewProj * uModel * vec4(aPos, 1.0);",
    "}"
  ].join("\n");

  var LINE_FS = [
    "precision mediump float;",
    "uniform vec4 uColor;",
    "void main() { gl_FragColor = uColor; }"
  ].join("\n");

  function compile(gl, type, src) {
    var sh = gl.createShader(type);
    gl.shaderSource(sh, src);
    gl.compileShader(sh);
    if (!gl.getShaderParameter(sh, gl.COMPILE_STATUS)) {
      throw new Error(gl.getShaderInfoLog(sh) || "shader compile failed");
    }
    return sh;
  }

  function link(gl, vsSrc, fsSrc) {
    var vs = compile(gl, gl.VERTEX_SHADER, vsSrc);
    var fs = compile(gl, gl.FRAGMENT_SHADER, fsSrc);
    var prog = gl.createProgram();
    gl.attachShader(prog, vs);
    gl.attachShader(prog, fs);
    gl.linkProgram(prog);
    if (!gl.getProgramParameter(prog, gl.LINK_STATUS)) {
      throw new Error(gl.getProgramInfoLog(prog) || "program link failed");
    }
    gl.deleteShader(vs);
    gl.deleteShader(fs);
    return prog;
  }

  function clamp(v, lo, hi) {
    return Math.max(lo, Math.min(hi, v));
  }

  function sub(a, b) {
    return [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
  }
  function add(a, b) {
    return [a[0] + b[0], a[1] + b[1], a[2] + b[2]];
  }
  function scaleV(a, s) {
    return [a[0] * s, a[1] * s, a[2] * s];
  }
  function dot(a, b) {
    return a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
  }
  function cross(a, b) {
    return [
      a[1] * b[2] - a[2] * b[1],
      a[2] * b[0] - a[0] * b[2],
      a[0] * b[1] - a[1] * b[0]
    ];
  }
  function normalize(a) {
    var l = Math.sqrt(dot(a, a));
    return l > 1e-9 ? [a[0] / l, a[1] / l, a[2] / l] : [0, 0, 0];
  }

  function m4Identity() {
    return new Float32Array([1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1]);
  }
  function m4Mul(a, b) {
    var out = new Float32Array(16);
    for (var c = 0; c < 4; c++) {
      for (var r = 0; r < 4; r++) {
        var s = 0;
        for (var k = 0; k < 4; k++) s += a[k * 4 + r] * b[c * 4 + k];
        out[c * 4 + r] = s;
      }
    }
    return out;
  }
  function m4Translate(x, y, z) {
    var m = m4Identity();
    m[12] = x;
    m[13] = y;
    m[14] = z;
    return m;
  }
  function m4Scale(x, y, z) {
    var m = m4Identity();
    m[0] = x;
    m[5] = y;
    m[10] = z;
    return m;
  }
  function m4RotateX(a) {
    var c = Math.cos(a), s = Math.sin(a);
    return new Float32Array([
      1, 0, 0, 0,
      0, c, s, 0,
      0, -s, c, 0,
      0, 0, 0, 1
    ]);
  }
  function m4RotateY(a) {
    var c = Math.cos(a), s = Math.sin(a);
    return new Float32Array([
      c, 0, -s, 0,
      0, 1, 0, 0,
      s, 0, c, 0,
      0, 0, 0, 1
    ]);
  }
  function m4RotateZ(a) {
    var c = Math.cos(a), s = Math.sin(a);
    return new Float32Array([
      c, s, 0, 0,
      -s, c, 0, 0,
      0, 0, 1, 0,
      0, 0, 0, 1
    ]);
  }
  function m4RotateAxis(axis, angle) {
    var a = normalize(axis);
    var x = a[0], y = a[1], z = a[2];
    var c = Math.cos(angle), s = Math.sin(angle), t = 1 - c;
    return new Float32Array([
      t * x * x + c, t * x * y + s * z, t * x * z - s * y, 0,
      t * x * y - s * z, t * y * y + c, t * y * z + s * x, 0,
      t * x * z + s * y, t * y * z - s * x, t * z * z + c, 0,
      0, 0, 0, 1
    ]);
  }
  function m4Perspective(fovy, aspect, near, far) {
    var f = 1 / Math.tan(fovy / 2);
    var nf = 1 / (near - far);
    return new Float32Array([
      f / aspect, 0, 0, 0,
      0, f, 0, 0,
      0, 0, (far + near) * nf, -1,
      0, 0, 2 * far * near * nf, 0
    ]);
  }
  function m4LookAt(eye, target, up) {
    var z = normalize(sub(eye, target));
    var x = normalize(cross(up, z));
    var y = cross(z, x);
    return new Float32Array([
      x[0], y[0], z[0], 0,
      x[1], y[1], z[1], 0,
      x[2], y[2], z[2], 0,
      -dot(x, eye), -dot(y, eye), -dot(z, eye), 1
    ]);
  }

  function boneMatrix(a, b, radius) {
    var d = sub(b, a);
    var len = Math.sqrt(dot(d, d));
    if (len < 1e-6) return m4Identity();
    var dir = scaleV(d, 1 / len);
    var up = [0, 1, 0];
    var dotv = clamp(dot(up, dir), -1, 1);
    var axis = cross(up, dir);
    var rot;
    if (Math.sqrt(dot(axis, axis)) < 1e-6) {
      rot = dotv > 0 ? m4Identity() : m4RotateX(Math.PI);
    } else {
      rot = m4RotateAxis(axis, Math.acos(dotv));
    }
    var mid = scaleV(add(a, b), 0.5);
    return m4Mul(
      m4Translate(mid[0], mid[1], mid[2]),
      m4Mul(rot, m4Scale(radius, len, radius))
    );
  }

  function makeSphere(seg, rings) {
    seg = seg || 18;
    rings = rings || 12;
    var positions = [], normals = [];
    function p(theta, phi) {
      return [
        Math.sin(theta) * Math.cos(phi),
        Math.cos(theta),
        Math.sin(theta) * Math.sin(phi)
      ];
    }
    function tri(a, b, c) {
      [a, b, c].forEach(function (v) {
        positions.push(v[0], v[1], v[2]);
        normals.push(v[0], v[1], v[2]);
      });
    }
    for (var i = 0; i < rings; i++) {
      var t1 = (i / rings) * Math.PI;
      var t2 = ((i + 1) / rings) * Math.PI;
      for (var j = 0; j < seg; j++) {
        var p1 = (j / seg) * Math.PI * 2;
        var p2 = ((j + 1) / seg) * Math.PI * 2;
        var a = p(t1, p1), b = p(t2, p1), c = p(t2, p2), d = p(t1, p2);
        if (i < rings - 1) tri(a, b, c);
        if (i > 0) tri(a, c, d);
      }
    }
    return { positions: positions, normals: normals };
  }

  function makeBox() {
    var p = [], n = [];
    function face(a, b, c, d, normal) {
      [a, b, c, a, c, d].forEach(function (v) {
        p.push(v[0], v[1], v[2]);
        n.push(normal[0], normal[1], normal[2]);
      });
    }
    var s = 0.5;
    face([-s, -s, s], [s, -s, s], [s, s, s], [-s, s, s], [0, 0, 1]);
    face([s, -s, -s], [-s, -s, -s], [-s, s, -s], [s, s, -s], [0, 0, -1]);
    face([-s, s, s], [s, s, s], [s, s, -s], [-s, s, -s], [0, 1, 0]);
    face([-s, -s, -s], [s, -s, -s], [s, -s, s], [-s, -s, s], [0, -1, 0]);
    face([s, -s, s], [s, -s, -s], [s, s, -s], [s, s, s], [1, 0, 0]);
    face([-s, -s, -s], [-s, -s, s], [-s, s, s], [-s, s, -s], [-1, 0, 0]);
    return { positions: p, normals: n };
  }

  function makeCylinder(seg, rTop, rBot) {
    seg = seg || 12;
    rTop = rTop === undefined ? 1 : rTop;
    rBot = rBot === undefined ? 1 : rBot;
    var p = [], n = [];
    function push(v, nv) {
      p.push(v[0], v[1], v[2]);
      n.push(nv[0], nv[1], nv[2]);
    }
    for (var i = 0; i < seg; i++) {
      var a1 = (i / seg) * Math.PI * 2;
      var a2 = ((i + 1) / seg) * Math.PI * 2;
      var c1 = Math.cos(a1), s1 = Math.sin(a1);
      var c2 = Math.cos(a2), s2 = Math.sin(a2);
      var t1 = [c1 * rTop, 0.5, s1 * rTop];
      var t2 = [c2 * rTop, 0.5, s2 * rTop];
      var b1 = [c1 * rBot, -0.5, s1 * rBot];
      var b2 = [c2 * rBot, -0.5, s2 * rBot];
      var n1 = normalize([c1, (rBot - rTop) / 1.0, s1]);
      var n2 = normalize([c2, (rBot - rTop) / 1.0, s2]);
      push(t1, n1); push(b1, n1); push(b2, n2);
      push(t1, n1); push(b2, n2); push(t2, n2);
      // top cap
      if (rTop > 0.001) {
        push([0, 0.5, 0], [0, 1, 0]);
        push(t2, [0, 1, 0]);
        push(t1, [0, 1, 0]);
      }
      // bottom cap
      if (rBot > 0.001) {
        push([0, -0.5, 0], [0, -1, 0]);
        push(b1, [0, -1, 0]);
        push(b2, [0, -1, 0]);
      }
    }
    return { positions: p, normals: n };
  }

  function makeTorus(R, r, seg, tube) {
    seg = seg || 36;
    tube = tube || 8;
    var p = [], n = [];
    function pt(u, v) {
      var cu = Math.cos(u), su = Math.sin(u);
      var cv = Math.cos(v), sv = Math.sin(v);
      return {
        pos: [(R + r * cv) * cu, (R + r * cv) * su, r * sv],
        nor: [cv * cu, cv * su, sv]
      };
    }
    function push(v) {
      p.push(v.pos[0], v.pos[1], v.pos[2]);
      n.push(v.nor[0], v.nor[1], v.nor[2]);
    }
    for (var i = 0; i < seg; i++) {
      var u1 = (i / seg) * Math.PI * 2;
      var u2 = ((i + 1) / seg) * Math.PI * 2;
      for (var j = 0; j < tube; j++) {
        var v1 = (j / tube) * Math.PI * 2;
        var v2 = ((j + 1) / tube) * Math.PI * 2;
        var a = pt(u1, v1), b = pt(u1, v2), c = pt(u2, v2), d = pt(u2, v1);
        push(a); push(b); push(c);
        push(a); push(c); push(d);
      }
    }
    return { positions: p, normals: n };
  }

  function wirePositions(positions) {
    var out = [];
    for (var i = 0; i + 8 < positions.length; i += 9) {
      var a = [positions[i], positions[i + 1], positions[i + 2]];
      var b = [positions[i + 3], positions[i + 4], positions[i + 5]];
      var c = [positions[i + 6], positions[i + 7], positions[i + 8]];
      out.push(a[0], a[1], a[2], b[0], b[1], b[2]);
      out.push(b[0], b[1], b[2], c[0], c[1], c[2]);
      out.push(c[0], c[1], c[2], a[0], a[1], a[2]);
    }
    return out;
  }

  function uploadPrimitive(gl, mesh) {
    var pos = new Float32Array(mesh.positions);
    var nor = new Float32Array(mesh.normals);
    var posBuf = gl.createBuffer();
    gl.bindBuffer(gl.ARRAY_BUFFER, posBuf);
    gl.bufferData(gl.ARRAY_BUFFER, pos, gl.STATIC_DRAW);
    var norBuf = gl.createBuffer();
    gl.bindBuffer(gl.ARRAY_BUFFER, norBuf);
    gl.bufferData(gl.ARRAY_BUFFER, nor, gl.STATIC_DRAW);
    var wire = new Float32Array(wirePositions(mesh.positions));
    var wireBuf = gl.createBuffer();
    gl.bindBuffer(gl.ARRAY_BUFFER, wireBuf);
    gl.bufferData(gl.ARRAY_BUFFER, wire, gl.STATIC_DRAW);
    return {
      posBuf: posBuf,
      norBuf: norBuf,
      wireBuf: wireBuf,
      count: pos.length / 3,
      wireCount: wire.length / 3
    };
  }

  function makeGrid(center, y, size, divisions) {
    var out = [];
    var half = size;
    var step = (size * 2) / divisions;
    for (var i = 0; i <= divisions; i++) {
      var v = -half + i * step;
      out.push(center[0] - half, y, center[2] + v, center[0] + half, y, center[2] + v);
      out.push(center[0] + v, y, center[2] - half, center[0] + v, y, center[2] + half);
    }
    return new Float32Array(out);
  }

  function el(tag, styles, text) {
    var node = document.createElement(tag);
    if (styles) {
      for (var k in styles) {
        if (Object.prototype.hasOwnProperty.call(styles, k)) {
          node.style[k] = styles[k];
        }
      }
    }
    if (text) node.textContent = text;
    return node;
  }

  var instances = [];
  var lastFrame = 0;

  function frame(now) {
    var dt = Math.min(0.05, (now - lastFrame) / 1000 || 0.016);
    lastFrame = now;
    for (var i = 0; i < instances.length; i++) {
      instances[i].tick(now, dt);
    }
    requestAnimationFrame(frame);
  }

  function Viewer3D(host) {
    this.host = host;
    this.scene = host.dataset.scene || "mesh";
    this.src = host.dataset.src;
    this.canvas = document.createElement("canvas");
    this.canvas.setAttribute("tabindex", "0");
    this.canvas.setAttribute("aria-label", "Interactive 3D model viewer");
    this.canvas.style.width = "100%";
    this.canvas.style.height = "100%";
    this.canvas.style.display = "block";
    this.canvas.style.cursor = "grab";
    this.canvas.style.touchAction = "none";
    this.canvas.style.outline = "none";
    host.appendChild(this.canvas);

    this.gl = null;
    try {
      this.gl = this.canvas.getContext("webgl", {
        antialias: true,
        alpha: false,
        preserveDrawingBuffer: true
      }) || this.canvas.getContext("experimental-webgl");
    } catch (e) {
      this.gl = null;
    }
    if (!this.gl) {
      host.classList.add("viewer-unavailable");
      this.canvas.style.display = "none";
      return;
    }

    this.visible = true;
    this.dirty = true;
    this.autoRotate = false;
    this.wireframe = false;
    this.playing = true;
    this.recording = false;
    this.recorder = null;
    this.parts = [];
    this.startTime = performance.now();
    this.cam = { yaw: 0.7, pitch: 0.3, dist: 5, target: [0, 0, 0], minDist: 0.8, maxDist: 40 };
    this.home = null;
    this.pointers = new Map();
    this.lastPinch = 0;

    this.initGL();
    this.buildControls();
    this.bindEvents();
    this.observeVisibility();
    this.setup();
  }

  Viewer3D.prototype.initGL = function () {
    var gl = this.gl;
    this.meshProg = link(gl, MESH_VS, MESH_FS);
    this.lineProg = link(gl, LINE_VS, LINE_FS);
    this.meshLoc = {
      aPos: gl.getAttribLocation(this.meshProg, "aPos"),
      aNormal: gl.getAttribLocation(this.meshProg, "aNormal"),
      uModel: gl.getUniformLocation(this.meshProg, "uModel"),
      uViewProj: gl.getUniformLocation(this.meshProg, "uViewProj"),
      uColor: gl.getUniformLocation(this.meshProg, "uColor"),
      uLightDir: gl.getUniformLocation(this.meshProg, "uLightDir"),
      uEye: gl.getUniformLocation(this.meshProg, "uEye")
    };
    this.lineLoc = {
      aPos: gl.getAttribLocation(this.lineProg, "aPos"),
      uModel: gl.getUniformLocation(this.lineProg, "uModel"),
      uViewProj: gl.getUniformLocation(this.lineProg, "uViewProj"),
      uColor: gl.getUniformLocation(this.lineProg, "uColor")
    };
    gl.enable(gl.DEPTH_TEST);
    gl.depthFunc(gl.LEQUAL);
    gl.disable(gl.CULL_FACE);
    gl.clearColor(0.055, 0.07, 0.10, 1.0);
    this.prims = {};
  };

  Viewer3D.prototype.makePrims = function () {
    var gl = this.gl;
    this.prims = {
      sphere: uploadPrimitive(gl, makeSphere(18, 12)),
      box: uploadPrimitive(gl, makeBox()),
      cylinder: uploadPrimitive(gl, makeCylinder(14, 1, 1)),
      cone: uploadPrimitive(gl, makeCylinder(14, 0.04, 1)),
      torus: uploadPrimitive(gl, makeTorus(1, 0.12, 36, 8))
    };
  };

  Viewer3D.prototype.buildControls = function () {
    var self = this;
    var bar = el("div", {
      position: "absolute",
      top: "8px",
      right: "8px",
      display: "flex",
      gap: "6px",
      flexWrap: "wrap",
      justifyContent: "flex-end",
      zIndex: "5",
      pointerEvents: "auto"
    });
    function button(label, handler) {
      var b = el("button", {
        border: "1px solid rgba(148,163,184,0.35)",
        background: "rgba(15,23,42,0.72)",
        color: "#e2e8f0",
        borderRadius: "6px",
        padding: "4px 8px",
        fontSize: "11px",
        lineHeight: "1.2",
        cursor: "pointer",
        backdropFilter: "blur(6px)"
      }, label);
      b.type = "button";
      b.addEventListener("click", function (ev) {
        ev.preventDefault();
        ev.stopPropagation();
        handler();
      });
      b.addEventListener("pointerdown", function (ev) { ev.stopPropagation(); });
      bar.appendChild(b);
      return b;
    }
    button("Reset", function () { self.resetView(); });
    this.spinBtn = button("Spin", function () {
      self.autoRotate = !self.autoRotate;
      self.dirty = true;
      self.spinBtn.textContent = self.autoRotate ? "Spin on" : "Spin";
    });
    this.wireBtn = button("Wire", function () {
      self.wireframe = !self.wireframe;
      self.dirty = true;
      self.wireBtn.textContent = self.wireframe ? "Wire on" : "Wire";
    });
    if (this.scene === "pelican") {
      this.playBtn = button("Pause", function () {
        self.playing = !self.playing;
        self.playBtn.textContent = self.playing ? "Pause" : "Play";
      });
      this.recBtn = button("Record video", function () { self.toggleRecording(); });
    }
    this.host.appendChild(bar);

    var hint = el("div", {
      position: "absolute",
      left: "8px",
      bottom: "8px",
      padding: "3px 7px",
      borderRadius: "6px",
      background: "rgba(15,23,42,0.66)",
      color: "rgba(226,232,240,0.85)",
      fontSize: "10px",
      lineHeight: "1.35",
      pointerEvents: "none",
      zIndex: "5"
    }, "Drag: rotate · Right-drag: pan · Wheel: zoom · Arrows/WASD: move · R: reset");
    this.host.appendChild(hint);
  };

  Viewer3D.prototype.bindEvents = function () {
    var self = this;
    var canvas = this.canvas;

    canvas.addEventListener("pointerdown", function (ev) {
      canvas.focus();
      canvas.setPointerCapture(ev.pointerId);
      self.pointers.set(ev.pointerId, { x: ev.clientX, y: ev.clientY });
      self.drag = {
        mode: (ev.button === 2 || ev.shiftKey) ? "pan" : "rotate",
        x: ev.clientX,
        y: ev.clientY
      };
      canvas.style.cursor = "grabbing";
    });

    canvas.addEventListener("pointermove", function (ev) {
      if (!self.pointers.has(ev.pointerId)) return;
      self.pointers.set(ev.pointerId, { x: ev.clientX, y: ev.clientY });

      if (self.pointers.size === 2) {
        var pts = Array.from(self.pointers.values());
        var dx = pts[0].x - pts[1].x, dy = pts[0].y - pts[1].y;
        var dist = Math.sqrt(dx * dx + dy * dy);
        if (self.lastPinch > 0 && dist > 0) {
          self.cam.dist = clamp(self.cam.dist * (self.lastPinch / dist), self.cam.minDist, self.cam.maxDist);
          self.dirty = true;
        }
        self.lastPinch = dist;
        return;
      }

      var drag = self.drag;
      if (!drag) return;
      var mx = ev.clientX - drag.x;
      var my = ev.clientY - drag.y;
      drag.x = ev.clientX;
      drag.y = ev.clientY;
      if (drag.mode === "rotate") {
        self.cam.yaw -= mx * 0.008;
        self.cam.pitch = clamp(self.cam.pitch - my * 0.008, -1.45, 1.45);
      } else {
        var cam = self.currentCamera();
        var right = normalize(cross([0, 1, 0], sub(cam.eye, self.cam.target)));
        var up = [0, 1, 0];
        var k = self.cam.dist * 0.0016;
        self.cam.target[0] -= right[0] * mx * k;
        self.cam.target[2] -= right[2] * mx * k;
        self.cam.target[1] += up[1] * my * k;
      }
      self.dirty = true;
    });

    function endPointer(ev) {
      self.pointers.delete(ev.pointerId);
      if (self.pointers.size < 2) self.lastPinch = 0;
      if (self.pointers.size === 0) {
        self.drag = null;
        canvas.style.cursor = "grab";
      }
    }
    canvas.addEventListener("pointerup", endPointer);
    canvas.addEventListener("pointercancel", endPointer);
    canvas.addEventListener("contextmenu", function (ev) { ev.preventDefault(); });
    canvas.addEventListener("dblclick", function () { self.resetView(); });

    canvas.addEventListener("wheel", function (ev) {
      ev.preventDefault();
      self.cam.dist = clamp(self.cam.dist * Math.exp(ev.deltaY * 0.0012), self.cam.minDist, self.cam.maxDist);
      self.dirty = true;
    }, { passive: false });

    canvas.addEventListener("keydown", function (ev) {
      var handled = true;
      var pan = self.cam.dist * 0.08;
      var cam = self.currentCamera();
      var right = normalize(cross([0, 1, 0], sub(cam.eye, self.cam.target)));
      switch (ev.code) {
        case "ArrowLeft": self.cam.yaw += 0.14; break;
        case "ArrowRight": self.cam.yaw -= 0.14; break;
        case "ArrowUp": self.cam.pitch = clamp(self.cam.pitch + 0.10, -1.45, 1.45); break;
        case "ArrowDown": self.cam.pitch = clamp(self.cam.pitch - 0.10, -1.45, 1.45); break;
        case "KeyA": self.cam.target[0] += right[0] * pan; self.cam.target[2] += right[2] * pan; break;
        case "KeyD": self.cam.target[0] -= right[0] * pan; self.cam.target[2] -= right[2] * pan; break;
        case "KeyW": self.cam.target[1] += pan; break;
        case "KeyS": self.cam.target[1] -= pan; break;
        case "KeyQ": self.cam.dist = clamp(self.cam.dist * 0.9, self.cam.minDist, self.cam.maxDist); break;
        case "KeyE": self.cam.dist = clamp(self.cam.dist * 1.1, self.cam.minDist, self.cam.maxDist); break;
        case "KeyR": self.resetView(); break;
        case "KeyF": self.wireframe = !self.wireframe; self.wireBtn.textContent = self.wireframe ? "Wire on" : "Wire"; break;
        case "Space": self.autoRotate = !self.autoRotate; self.spinBtn.textContent = self.autoRotate ? "Spin on" : "Spin"; break;
        default: handled = false;
      }
      if (handled) {
        ev.preventDefault();
        self.dirty = true;
      }
    });
  };

  Viewer3D.prototype.observeVisibility = function () {
    var self = this;
    if (!("IntersectionObserver" in window)) return;
    var obs = new IntersectionObserver(function (entries) {
      self.visible = entries[0].isIntersecting;
      if (self.visible) self.dirty = true;
    }, { rootMargin: "120px" });
    obs.observe(this.host);
  };

  Viewer3D.prototype.currentCamera = function () {
    var c = this.cam;
    var cp = Math.cos(c.pitch), sp = Math.sin(c.pitch);
    var eye = [
      c.target[0] + c.dist * cp * Math.sin(c.yaw),
      c.target[1] + c.dist * sp,
      c.target[2] + c.dist * cp * Math.cos(c.yaw)
    ];
    var aspect = (this.canvas.width || 1) / (this.canvas.height || 1);
    var view = m4LookAt(eye, c.target, [0, 1, 0]);
    var proj = m4Perspective(Math.PI / 4, aspect, 0.02, 200);
    return { eye: eye, viewProj: m4Mul(proj, view) };
  };

  Viewer3D.prototype.resetView = function () {
    if (!this.home) return;
    this.cam.yaw = this.home.yaw;
    this.cam.pitch = this.home.pitch;
    this.cam.dist = this.home.dist;
    this.cam.target = this.home.target.slice();
    this.dirty = true;
  };

  Viewer3D.prototype.markReady = function () {
    this.host.classList.add("viewer-ready");
    var parent = this.host.parentElement;
    if (parent) {
      var fallbacks = parent.querySelectorAll(".demo-preview,.viewer-fallback");
      for (var i = 0; i < fallbacks.length; i++) {
        fallbacks[i].style.opacity = "0";
        fallbacks[i].style.pointerEvents = "none";
      }
    }
  };

  Viewer3D.prototype.setup = function () {
    var self = this;
    if (this.scene === "pelican") {
      this.makePrims();
      this.buildPelican();
      this.updatePelican(performance.now());
      this.markReady();
      this.render();
      this.dirty = false;
      return;
    }
    if (!this.src) return;
    fetch(this.src)
      .then(function (r) {
        if (!r.ok) throw new Error("mesh request failed " + r.status);
        return r.json();
      })
      .then(function (data) {
        var gl = self.gl;
        var pos = new Float32Array(data.positions);
        var nor = new Float32Array(data.normals);
        var posBuf = gl.createBuffer();
        gl.bindBuffer(gl.ARRAY_BUFFER, posBuf);
        gl.bufferData(gl.ARRAY_BUFFER, pos, gl.STATIC_DRAW);
        var norBuf = gl.createBuffer();
        gl.bindBuffer(gl.ARRAY_BUFFER, norBuf);
        gl.bufferData(gl.ARRAY_BUFFER, nor, gl.STATIC_DRAW);
        var wire = new Float32Array(wirePositions(data.positions));
        var wireBuf = gl.createBuffer();
        gl.bindBuffer(gl.ARRAY_BUFFER, wireBuf);
        gl.bufferData(gl.ARRAY_BUFFER, wire, gl.STATIC_DRAW);
        self.prims.mesh = {
          posBuf: posBuf,
          norBuf: norBuf,
          wireBuf: wireBuf,
          count: pos.length / 3,
          wireCount: wire.length / 3
        };
        var min = [Infinity, Infinity, Infinity], max = [-Infinity, -Infinity, -Infinity];
        for (var i = 0; i < pos.length; i += 3) {
          for (var k = 0; k < 3; k++) {
            min[k] = Math.min(min[k], pos[i + k]);
            max[k] = Math.max(max[k], pos[i + k]);
          }
        }
        var center = [(min[0] + max[0]) / 2, (min[1] + max[1]) / 2, (min[2] + max[2]) / 2];
        var radius = 0.5 * Math.sqrt(
          Math.pow(max[0] - min[0], 2) +
          Math.pow(max[1] - min[1], 2) +
          Math.pow(max[2] - min[2], 2)
        );
        radius = Math.max(radius, 0.2);
        self.cam.target = center;
        self.cam.dist = radius * 2.75;
        self.cam.minDist = radius * 0.55;
        self.cam.maxDist = radius * 9;
        self.home = { yaw: 0.7, pitch: 0.3, dist: self.cam.dist, target: center.slice() };
        self.autoRotate = true;
        self.spinBtn.textContent = "Spin on";
        self.parts = [{
          prim: self.prims.mesh,
          color: [0.48, 0.68, 1.0],
          model: m4Identity()
        }];
        var grid = new Float32Array(makeGrid(center, min[1] - radius * 0.02, radius * 1.7, 14));
        self.gridBuf = gl.createBuffer();
        gl.bindBuffer(gl.ARRAY_BUFFER, self.gridBuf);
        gl.bufferData(gl.ARRAY_BUFFER, grid, gl.STATIC_DRAW);
        self.gridCount = grid.length / 3;
        self.markReady();
        self.render();
        self.dirty = false;
      })
      .catch(function (err) {
        self.host.classList.add("viewer-unavailable");
        if (window.console && console.warn) console.warn("montrs 3d viewer:", err);
      });
  };

  Viewer3D.prototype.addPelicanPart = function (primName, color, model, bob) {
    var partModel =
      bob && this.pelicanLift ? m4Mul(this.pelicanLift, model) : model;
    var part = { prim: this.prims[primName], color: color, model: partModel };
    this.parts.push(part);
    if (bob) this.pelicanParts.push({ part: part, base: partModel });
    return part;
  };

  Viewer3D.prototype.addTube = function (primName, color, a, b, radius, bob) {
    return this.addPelicanPart(primName, color, boneMatrix(a, b, radius), bob);
  };

  Viewer3D.prototype.buildPelican = function () {
    var self = this;
    this.parts = [];
    this.pelicanParts = [];
    this.pelicanLift = m4Translate(-0.1, 0.22, 0);
    this.wheelGroups = [];
    this.crankParts = [];
    this.dashParts = [];
    this.hips = [[-0.22, 1.94, -0.25], [-0.22, 1.94, 0.25]];
    this.legUpper = [];
    this.legLower = [];
    this.feet = [];

    var white = [0.95, 0.96, 0.98];
    var grey = [0.82, 0.87, 0.93];
    var orange = [1.0, 0.55, 0.12];
    var pouch = [1.0, 0.72, 0.18];
    var black = [0.05, 0.05, 0.08];
    var frame = [0.10, 0.72, 0.86];
    var tire = [0.08, 0.09, 0.12];
    var rim = [0.72, 0.78, 0.86];
    var saddle = [0.12, 0.13, 0.18];

    var rearHub = [-0.95, 0.58, 0];
    var frontHub = [0.95, 0.58, 0];
    var bb = [0, 0.52, 0];
    var seat = [-0.38, 1.5, 0];
    var headTop = [0.66, 1.45, 0];
    var headBottom = [0.6, 1.2, 0];
    var handleCenter = [0.7, 1.72, 0];
    this.bb = bb;

    // Bike frame and cockpit. Rear stays and fork are paired outside the tire
    // thickness so no tube passes through a wheel.
    var side = 0.11;
    function sidePoint(point, z) {
      return [point[0], point[1], z];
    }
    this.addTube("cylinder", frame, sidePoint(rearHub, -side), sidePoint(bb, -side), 0.026);
    this.addTube("cylinder", frame, sidePoint(rearHub, side), sidePoint(bb, side), 0.026);
    this.addTube("cylinder", frame, sidePoint(rearHub, -side), sidePoint(seat, -0.06), 0.024);
    this.addTube("cylinder", frame, sidePoint(rearHub, side), sidePoint(seat, 0.06), 0.024);
    this.addTube("cylinder", frame, bb, seat, 0.03);
    this.addTube("cylinder", frame, seat, headTop, 0.03);
    this.addTube("cylinder", frame, bb, headBottom, 0.03);
    this.addTube("cylinder", frame, headBottom, headTop, 0.045);
    this.addTube("cylinder", frame, headTop, handleCenter, 0.026);
    this.addTube("cylinder", frame, sidePoint(frontHub, -side), sidePoint(headBottom, -0.06), 0.026);
    this.addTube("cylinder", frame, sidePoint(frontHub, side), sidePoint(headBottom, 0.06), 0.026);
    this.addTube("cylinder", frame, sidePoint(headBottom, -side), sidePoint(headBottom, side), 0.035);
    this.addTube("cylinder", frame, [handleCenter[0], handleCenter[1], -0.38], [handleCenter[0], handleCenter[1], 0.38], 0.03);
    this.addTube("cylinder", frame, seat, [-0.4, 1.55, 0], 0.03);
    this.addPelicanPart("box", saddle, m4Mul(m4Translate(-0.4, 1.55, 0), m4Scale(0.42, 0.08, 0.22)));
    // grips
    this.addPelicanPart("cylinder", saddle, m4Mul(
      m4Translate(handleCenter[0], handleCenter[1], -0.38),
      m4Mul(m4RotateX(Math.PI / 2), m4Scale(0.05, 0.16, 0.05))
    ));
    this.addPelicanPart("cylinder", saddle, m4Mul(
      m4Translate(handleCenter[0], handleCenter[1], 0.38),
      m4Mul(m4RotateX(Math.PI / 2), m4Scale(0.05, 0.16, 0.05))
    ));
    // headlight bracket, housing and lens
    this.addTube("cylinder", saddle, [0.665, 1.47, 0], [0.78, 1.5, 0], 0.022);
    this.addPelicanPart("cylinder", saddle, m4Mul(
      m4Translate(0.82, 1.5, 0),
      m4Mul(m4RotateZ(Math.PI / 2), m4Scale(0.09, 0.16, 0.09))
    ));
    this.addPelicanPart("sphere", [1.0, 0.93, 0.45], m4Mul(
      m4Translate(0.91, 1.5, 0),
      m4Scale(0.08, 0.08, 0.08)
    ));
    // chain runs outside the rear tire, with a rear sprocket
    var chain = [0.2, 0.22, 0.28];
    this.addTube("cylinder", chain, [bb[0], bb[1] + 0.15, 0.12], [rearHub[0], rearHub[1] + 0.09, 0.12], 0.012);
    this.addTube("cylinder", chain, [bb[0], bb[1] - 0.15, 0.12], [rearHub[0], rearHub[1] - 0.09, 0.12], 0.012);
    this.addPelicanPart("cylinder", chain, m4Mul(
      m4Translate(rearHub[0], rearHub[1], 0.12),
      m4Mul(m4RotateX(Math.PI / 2), m4Scale(0.08, 0.04, 0.08))
    ));

    // Wheels: torus + spokes + hub, local in XY plane, rotate around Z.
    function addWheel(center, dir) {
      var group = { center: center, dir: dir, parts: [] };
      function add(prim, color, local) {
        var part = self.addPelicanPart(prim, color, m4Identity());
        group.parts.push({ part: part, local: local });
      }
      add("torus", tire, m4Mul(m4Scale(0.55, 0.55, 0.55), m4Identity()));
      // makeTorus(1, 0.12) scaled: outer radius ~0.616; use custom torus for exact fit
      // replace with dedicated tire mesh below
      group.parts.pop();
      self.parts.pop();
      var tireMesh = self.prims.pelicanTire;
      var rimMesh = self.prims.pelicanRim;
      if (!tireMesh) {
        tireMesh = uploadPrimitive(self.gl, makeTorus(0.55, 0.055, 40, 8));
        rimMesh = uploadPrimitive(self.gl, makeTorus(0.47, 0.018, 40, 6));
        self.prims.pelicanTire = tireMesh;
        self.prims.pelicanRim = rimMesh;
      }
      var tirePart = { prim: tireMesh, color: tire, model: m4Identity() };
      self.parts.push(tirePart);
      group.parts.push({ part: tirePart, local: m4Identity() });
      var rimPart = { prim: rimMesh, color: rim, model: m4Identity() };
      self.parts.push(rimPart);
      group.parts.push({ part: rimPart, local: m4Identity() });
      for (var k = 0; k < 8; k++) {
        var a = (k / 8) * Math.PI * 2;
        var end = [Math.cos(a) * 0.47, Math.sin(a) * 0.47, 0];
        var spoke = { prim: self.prims.cylinder, color: rim, model: m4Identity() };
        self.parts.push(spoke);
        group.parts.push({ part: spoke, local: boneMatrix([0, 0, 0], end, 0.012) });
      }
      var hub = { prim: self.prims.cylinder, color: rim, model: m4Identity() };
      self.parts.push(hub);
      group.parts.push({ part: hub, local: m4Mul(m4RotateX(Math.PI / 2), m4Scale(0.06, 0.12, 0.06)) });
      self.wheelGroups.push(group);
    }
    addWheel(rearHub, 1);
    addWheel(frontHub, 1);

    // Crank / chainring group around bottom bracket.
    var chainringMesh = self.prims.pelicanChainring;
    if (!chainringMesh) {
      chainringMesh = uploadPrimitive(self.gl, makeTorus(0.16, 0.025, 28, 6));
      self.prims.pelicanChainring = chainringMesh;
    }
    var chainPart = { prim: chainringMesh, color: rim, model: m4Identity() };
    self.parts.push(chainPart);
    this.crankParts.push({ part: chainPart, local: m4Translate(0, 0, 0.12) });
    var armR = { prim: self.prims.cylinder, color: rim, model: m4Identity() };
    self.parts.push(armR);
    this.crankParts.push({ part: armR, local: boneMatrix([0, 0, -0.18], [0.22, 0, -0.18], 0.022) });
    var armL = { prim: self.prims.cylinder, color: rim, model: m4Identity() };
    self.parts.push(armL);
    this.crankParts.push({ part: armL, local: boneMatrix([0, 0, 0.18], [-0.22, 0, 0.18], 0.022) });
    var pedalR = { prim: self.prims.box, color: saddle, model: m4Identity() };
    self.parts.push(pedalR);
    this.crankParts.push({ part: pedalR, local: m4Mul(m4Translate(0.22, 0, -0.18), m4Scale(0.18, 0.045, 0.12)) });
    var pedalL = { prim: self.prims.box, color: saddle, model: m4Identity() };
    self.parts.push(pedalL);
    this.crankParts.push({ part: pedalL, local: m4Mul(m4Translate(-0.22, 0, 0.18), m4Scale(0.18, 0.045, 0.12)) });

    // Pelican body, tail, wings, neck, head, beak, pouch, eyes.
    this.addPelicanPart("sphere", white, m4Mul(
      m4Translate(0.0, 1.95, 0),
      m4Mul(m4RotateZ(-0.18), m4Scale(0.72, 0.55, 0.52))
    ), true);
    this.addPelicanPart("sphere", white, m4Mul(
      m4Translate(-0.72, 1.82, 0),
      m4Scale(0.4, 0.18, 0.2)
    ), true);
    this.addPelicanPart("sphere", grey, m4Mul(
      m4Translate(0.0, 1.95, -0.48),
      m4Scale(0.52, 0.3, 0.16)
    ), true);
    this.addPelicanPart("sphere", grey, m4Mul(
      m4Translate(0.0, 1.95, 0.48),
      m4Scale(0.52, 0.3, 0.16)
    ), true);
    this.addTube("cylinder", white, [0.3, 2.3, 0], [0.55, 2.65, 0], 0.16, true);
    this.addPelicanPart("sphere", white, m4Mul(
      m4Translate(0.58, 2.72, 0),
      m4Scale(0.28, 0.28, 0.28)
    ), true);
    this.addTube("cone", orange, [0.8, 2.72, 0], [1.48, 2.55, 0], 0.15, true);

    this.addPelicanPart("sphere", pouch, m4Mul(
      m4Translate(1.05, 2.48, 0),
      m4Mul(m4RotateZ(-0.15), m4Scale(0.46, 0.2, 0.24))
    ), true);
    this.addPelicanPart("sphere", black, m4Mul(m4Translate(0.68, 2.82, -0.23), m4Scale(0.05, 0.05, 0.05)), true);
    this.addPelicanPart("sphere", black, m4Mul(m4Translate(0.68, 2.82, 0.23), m4Scale(0.05, 0.05, 0.05)), true);
    // arms to handlebars (shoulders lifted with the pelican, grips stay on the bike)
    this.addTube("cylinder", white, [0.05, 2.27, -0.48], [0.68, 1.76, -0.36], 0.075);
    this.addTube("cylinder", white, [0.05, 2.27, 0.48], [0.68, 1.76, 0.36], 0.075);

    // Legs and feet (dynamic).
    for (var i = 0; i < 2; i++) {
      var upper = { prim: this.prims.cylinder, color: orange, model: m4Identity() };
      var lower = { prim: this.prims.cylinder, color: orange, model: m4Identity() };
      var foot = { prim: this.prims.box, color: orange, model: m4Identity() };
      this.parts.push(upper, lower, foot);
      this.legUpper.push(upper);
      this.legLower.push(lower);
      this.feet.push(foot);
    }

    // Moving road dashes.
    for (var d = 0; d < 10; d++) {
      var dash = { prim: this.prims.box, color: [0.32, 0.42, 0.58], model: m4Identity() };
      this.parts.push(dash);
      this.dashParts.push({ part: dash, x: -4 + d * 0.9, z: d % 2 === 0 ? -1.0 : 1.0 });
    }

    this.cam.target = [0, 1.45, 0];
    this.cam.dist = 5.2;
    this.cam.minDist = 1.5;
    this.cam.maxDist = 16;
    this.home = { yaw: 0.7, pitch: 0.24, dist: 5.2, target: [0, 1.45, 0] };
    this.autoRotate = true;
    this.spinBtn.textContent = "Spin on";

    var grid = new Float32Array(makeGrid([0, 0, 0], 0.0, 4.0, 16));
    this.gridBuf = this.gl.createBuffer();
    this.gl.bindBuffer(this.gl.ARRAY_BUFFER, this.gridBuf);
    this.gl.bufferData(this.gl.ARRAY_BUFFER, grid, this.gl.STATIC_DRAW);
    this.gridCount = grid.length / 3;
  };

  Viewer3D.prototype.updateLeg = function (index, pedal) {
    var hip = this.hips[index];
    var knee = [
      (hip[0] + pedal[0]) / 2 + 0.18,
      (hip[1] + pedal[1]) / 2 + 0.08,
      (hip[2] + pedal[2]) / 2
    ];
    this.legUpper[index].model = boneMatrix(hip, knee, 0.055);
    this.legLower[index].model = boneMatrix(knee, [pedal[0], pedal[1] + 0.06, pedal[2]], 0.045);
    this.feet[index].model = m4Mul(
      m4Translate(pedal[0], pedal[1] + 0.03, pedal[2]),
      m4Scale(0.16, 0.06, 0.12)
    );
  };

  Viewer3D.prototype.updatePelican = function (now) {
    var t = (now - this.startTime) * 0.001;
    var wheelAngle = -t * 3.1;
    for (var w = 0; w < this.wheelGroups.length; w++) {
      var group = this.wheelGroups[w];
      var base = m4Translate(group.center[0], group.center[1], group.center[2]);
      var rot = m4RotateZ(wheelAngle * group.dir);
      for (var i = 0; i < group.parts.length; i++) {
        var item = group.parts[i];
        item.part.model = m4Mul(base, m4Mul(rot, item.local));
      }
    }
    var crankAngle = -t * 2.6;
    var bbBase = m4Translate(this.bb[0], this.bb[1], this.bb[2]);
    var crankRot = m4RotateZ(crankAngle);
    for (var c = 0; c < this.crankParts.length; c++) {
      var cp = this.crankParts[c];
      cp.part.model = m4Mul(bbBase, m4Mul(crankRot, cp.local));
    }
    var R = 0.22;
    var pedalR = [this.bb[0] + Math.cos(crankAngle) * R, this.bb[1] + Math.sin(crankAngle) * R, this.bb[2] - 0.18];
    var pedalL = [this.bb[0] - Math.cos(crankAngle) * R, this.bb[1] - Math.sin(crankAngle) * R, this.bb[2] + 0.18];
    this.updateLeg(0, pedalR);
    this.updateLeg(1, pedalL);

    var bob = Math.sin(t * 4.2) * 0.015;
    var bobM = m4Translate(0, bob, 0);
    for (var p = 0; p < this.pelicanParts.length; p++) {
      var pp = this.pelicanParts[p];
      pp.part.model = m4Mul(bobM, pp.base);
    }
    for (var d = 0; d < this.dashParts.length; d++) {
      var dp = this.dashParts[d];
      var x = ((dp.x - t * 1.7 + 4.5) % 9 + 9) % 9 - 4.5;
      dp.part.model = m4Mul(m4Translate(x, 0.015, dp.z), m4Scale(0.35, 0.02, 0.045));
    }
  };

  Viewer3D.prototype.toggleRecording = function () {
    var self = this;
    if (this.recording && this.recorder) {
      if (this.recorder.state !== "inactive") this.recorder.stop();
      return;
    }
    if (!this.canvas.captureStream || !window.MediaRecorder) {
      this.recBtn.textContent = "Record unsupported";
      return;
    }
    var stream = this.canvas.captureStream(30);
    var mime = "";
    var options = ["video/webm;codecs=vp9", "video/webm;codecs=vp8", "video/webm"];
    for (var i = 0; i < options.length; i++) {
      if (MediaRecorder.isTypeSupported(options[i])) { mime = options[i]; break; }
    }
    var recorder;
    try {
      recorder = new MediaRecorder(stream, mime ? { mimeType: mime } : undefined);
    } catch (e) {
      this.recBtn.textContent = "Record failed";
      return;
    }
    var chunks = [];
    recorder.ondataavailable = function (ev) {
      if (ev.data && ev.data.size) chunks.push(ev.data);
    };
    recorder.onstop = function () {
      self.recording = false;
      self.recorder = null;
      if (self.recBtn) self.recBtn.textContent = "Record video";
      var blob = new Blob(chunks, { type: "video/webm" });
      var a = document.createElement("a");
      a.href = URL.createObjectURL(blob);
      a.download = "montrs-pelican-on-bike.webm";
      document.body.appendChild(a);
      a.click();
      a.remove();
      setTimeout(function () { URL.revokeObjectURL(a.href); }, 15000);
    };
    this.recorder = recorder;
    this.recording = true;
    this.recBtn.textContent = "Stop recording";
    recorder.start();
    setTimeout(function () {
      if (self.recorder === recorder && recorder.state !== "inactive") recorder.stop();
    }, 6000);
  };

  Viewer3D.prototype.resize = function () {
    var dpr = Math.min(window.devicePixelRatio || 1, 2);
    var w = Math.max(1, Math.round(this.canvas.clientWidth * dpr));
    var h = Math.max(1, Math.round(this.canvas.clientHeight * dpr));
    if (this.canvas.width !== w || this.canvas.height !== h) {
      this.canvas.width = w;
      this.canvas.height = h;
      this.dirty = true;
    }
  };

  Viewer3D.prototype.drawPart = function (part, viewProj, eye) {
    var gl = this.gl;
    if (this.wireframe) {
      gl.useProgram(this.lineProg);
      gl.uniformMatrix4fv(this.lineLoc.uModel, false, part.model);
      gl.uniformMatrix4fv(this.lineLoc.uViewProj, false, viewProj);
      gl.uniform4fv(this.lineLoc.uColor, new Float32Array([part.color[0], part.color[1], part.color[2], 0.55]));
      gl.bindBuffer(gl.ARRAY_BUFFER, part.prim.wireBuf);
      gl.enableVertexAttribArray(this.lineLoc.aPos);
      gl.vertexAttribPointer(this.lineLoc.aPos, 3, gl.FLOAT, false, 0, 0);
      gl.drawArrays(gl.LINES, 0, part.prim.wireCount);
      return;
    }
    gl.useProgram(this.meshProg);
    gl.uniformMatrix4fv(this.meshLoc.uModel, false, part.model);
    gl.uniformMatrix4fv(this.meshLoc.uViewProj, false, viewProj);
    gl.uniform3fv(this.meshLoc.uColor, new Float32Array(part.color));
    gl.uniform3fv(this.meshLoc.uLightDir, new Float32Array([0.55, 0.85, 0.65]));
    gl.uniform3fv(this.meshLoc.uEye, new Float32Array(eye));
    gl.bindBuffer(gl.ARRAY_BUFFER, part.prim.posBuf);
    gl.enableVertexAttribArray(this.meshLoc.aPos);
    gl.vertexAttribPointer(this.meshLoc.aPos, 3, gl.FLOAT, false, 0, 0);
    gl.bindBuffer(gl.ARRAY_BUFFER, part.prim.norBuf);
    gl.enableVertexAttribArray(this.meshLoc.aNormal);
    gl.vertexAttribPointer(this.meshLoc.aNormal, 3, gl.FLOAT, false, 0, 0);
    gl.drawArrays(gl.TRIANGLES, 0, part.prim.count);
  };

  Viewer3D.prototype.render = function () {
    var gl = this.gl;
    if (!gl) return;
    this.resize();
    var cam = this.currentCamera();
    gl.viewport(0, 0, this.canvas.width, this.canvas.height);
    gl.clear(gl.COLOR_BUFFER_BIT | gl.DEPTH_BUFFER_BIT);

    if (this.gridBuf) {
      gl.useProgram(this.lineProg);
      gl.uniformMatrix4fv(this.lineLoc.uModel, false, m4Identity());
      gl.uniformMatrix4fv(this.lineLoc.uViewProj, false, cam.viewProj);
      gl.uniform4fv(this.lineLoc.uColor, new Float32Array([0.22, 0.32, 0.48, 0.55]));
      gl.bindBuffer(gl.ARRAY_BUFFER, this.gridBuf);
      gl.enableVertexAttribArray(this.lineLoc.aPos);
      gl.vertexAttribPointer(this.lineLoc.aPos, 3, gl.FLOAT, false, 0, 0);
      gl.drawArrays(gl.LINES, 0, this.gridCount);
    }

    for (var i = 0; i < this.parts.length; i++) {
      this.drawPart(this.parts[i], cam.viewProj, cam.eye);
    }
  };

  Viewer3D.prototype.tick = function (now, dt) {
    if (!this.gl || !this.visible) return;
    var animating = this.scene === "pelican" && this.playing;
    if (animating) this.updatePelican(now);
    if (this.autoRotate) {
      this.cam.yaw += dt * 0.35;
      this.dirty = true;
    }
    if (animating || this.autoRotate || this.dirty) {
      this.render();
      this.dirty = false;
    }
  };

  function scan() {
    var nodes = document.querySelectorAll("[data-3d-viewer]:not([data-viewer-init])");
    for (var i = 0; i < nodes.length; i++) {
      var node = nodes[i];
      node.setAttribute("data-viewer-init", "1");
      try {
        var viewer = new Viewer3D(node);
        if (viewer.gl) instances.push(viewer);
      } catch (err) {
        node.classList.add("viewer-unavailable");
        if (window.console && console.warn) console.warn("montrs 3d viewer:", err);
      }
    }
  }

  function start() {
    scan();
    var observer = new MutationObserver(function () {
      scan();
    });
    observer.observe(document.body, { childList: true, subtree: true });
    requestAnimationFrame(frame);
  }

  if (document.readyState === "loading") {
    document.addEventListener("DOMContentLoaded", start);
  } else {
    start();
  }
})();
