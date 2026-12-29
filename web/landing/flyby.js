// Lightweight renderer for the two single-mesh GLBs produced by icewing-pack.
// Keep the original illustrations visible until the complete scene is ready.
(() => {
  "use strict";
  const vertex = `#version 300 es
    layout(location=0) in vec3 position;
    layout(location=1) in vec3 normal;
    layout(location=2) in vec2 uv;
    uniform mat3 rotation;
    uniform vec4 frame;
    uniform vec3 origin;
    out vec3 n;
    out vec3 eye;
    out vec2 tex;
    void main() {
      vec3 pos = rotation * position + vec3(origin.xy, 0.0);
      float depth = origin.z - pos.z;
      gl_Position = vec4(pos.xy * frame.xy + depth * frame.zw, -pos.z, depth);
      n = rotation * normal;
      eye = vec3(-pos.xy, depth);
      tex = uv;
    }`;
  const fragment = `#version 300 es
    precision highp float;
    in vec3 n;
    in vec3 eye;
    in vec2 tex;
    uniform sampler2D paint;
    uniform bool droid;
    out vec4 color;
    void main() {
      vec3 base = texture(paint, tex).rgb;
      vec3 N = normalize(n);
      vec3 V = normalize(eye);
      vec3 L = normalize(vec3(-0.45, 0.87, 0.52));
      vec3 R = normalize(vec3(0.94, 0.75, -0.75));
      float fresnel = pow(max(1.0 - abs(dot(N, V)), 0.0), 4.5);
      vec3 light = vec3(0.045, 0.093, 0.195)
                 + vec3(0.18, 0.57, 1.21) * max(dot(N, L), 0.0)
                 + vec3(2.3, 3.25, 4.4) * max(dot(N, R), 0.0)
                 + vec3(0.65, 0.11, 0.024) * max(dot(N, vec3(-0.4,-0.8,0.2)), 0.0);
      vec3 shine = vec3(0.09, 0.27, 0.56) * pow(max(dot(N, normalize(L+V)), 0.0), 36.0)
                 + vec3(1.6) * pow(max(dot(N, normalize(R+V)), 0.0), 22.0)
                 + vec3(0.63, 0.84, 1.0) * fresnel * (0.018 + 0.98 * max(dot(N,R),0.0));
      vec3 lit = base * light + shine;
      vec3 rgb = pow(lit / (0.88 + 0.30 * lit), vec3(0.48));
      if (droid) {
        float glow = smoothstep(0.13, 0.52, base.r - base.g);
        rgb = mix(rgb, vec3(1.0, 0.035, 0.05) + vec3(0.0,0.27,0.23) * glow, glow);
      }
      color = vec4(rgb, 1.0);
    }`;

  // Camera orbit in glTF coordinates (+Y up, nose along -Z), then roll.
  function rotation(azimuth, elevation, bank) {
    const rad = Math.PI / 180;
    const a = azimuth * rad, e = elevation * rad, b = bank * rad;
    const ca = Math.cos(a), sa = Math.sin(a), ce = Math.cos(e), se = Math.sin(e);
    const c = Math.cos(b), s = Math.sin(b);
    return [
      -c * ca - s * se * sa, s * ca - c * se * sa, ce * sa,
      s * ce, c * ce, se,
      -c * sa + s * se * ca, s * sa + c * se * ca, -ce * ca
    ];
  }

  // Fit the projected silhouette, including long wingtips at the closest point
  // of the turn. All size and centre parameters use fractions of the canvas.
  function framing(xyz, m, [dx, dy, distance], aspect, width, height, x, y) {
    let l = Infinity, r = -Infinity, t = -Infinity, b = Infinity;
    for (let i = 0; i < xyz.length; i += 3) {
      const px = xyz[i], py = xyz[i+1], pz = xyz[i+2];
      const z = distance - m[2]*px - m[5]*py - m[8]*pz;
      const u = (dx + m[0]*px + m[3]*py + m[6]*pz) / z;
      const v = (dy + m[1]*px + m[4]*py + m[7]*pz) / z;
      l = Math.min(l, u);
      r = Math.max(r, u);
      t = Math.max(t, v);
      b = Math.min(b, v);
    }
    const scale = Math.min(width / (r-l), height / ((t-b) * aspect));
    return [2*scale, 2*scale*aspect, x*2 - 1 - (l+r)*scale, 1 - y*2 - (t+b)*scale*aspect];
  }

  function setup(gl, bytes, images, solo) {
    const program = gl.createProgram();
    function attach(type, source) {
      const shader = gl.createShader(type);
      gl.shaderSource(shader, source);
      gl.compileShader(shader);
      gl.attachShader(program, shader);
      gl.deleteShader(shader);
    }
    attach(gl.VERTEX_SHADER, vertex);
    attach(gl.FRAGMENT_SHADER, fragment);
    gl.linkProgram(program);
    if (!gl.getProgramParameter(program, gl.LINK_STATUS)) throw Error("Shader link failed");
    gl.useProgram(program);
    const uniform = key => gl.getUniformLocation(program, key);
    const matrix = uniform("rotation"), frame = uniform("frame"), origin = uniform("origin");
    gl.uniform1i(uniform("droid"), solo ? 1 : 0);

    const size = new DataView(bytes).getUint32(12, true);
    const {meshes, accessors, bufferViews} = JSON.parse(new TextDecoder().decode(new Uint8Array(bytes, 20, size)));
    const {attributes, indices} = meshes[0].primitives[0];
    function bind(id, target, type) {
      const a = accessors[id];
      const view = bufferViews[a.bufferView];
      if (a.componentType !== type || view.byteStride) throw Error("Unsupported ship format");
      const offset = 28 + size + (view.byteOffset || 0) + (a.byteOffset || 0);
      gl.bindBuffer(target, gl.createBuffer());
      gl.bufferData(target, new Uint8Array(bytes, offset, view.byteLength), gl.STATIC_DRAW);
      return offset;
    }
    let xyz;
    for (const [location, key] of ["POSITION", "NORMAL", "TEXCOORD_0"].entries()) {
      const id = attributes[key];
      const offset = bind(id, gl.ARRAY_BUFFER, gl.FLOAT);
      if (key === "POSITION") xyz = new Float32Array(bytes, offset, 3 * accessors[id].count);
      gl.enableVertexAttribArray(location);
      gl.vertexAttribPointer(location, location === 2 ? 2 : 3, gl.FLOAT, false, 0, 0);
    }
    bind(indices, gl.ELEMENT_ARRAY_BUFFER, gl.UNSIGNED_INT);
    const textures = images.map(image => {
      const texture = gl.createTexture();
      gl.bindTexture(gl.TEXTURE_2D, texture);
      gl.texImage2D(gl.TEXTURE_2D, 0, gl.SRGB8_ALPHA8, gl.RGBA, gl.UNSIGNED_BYTE, image);
      gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.LINEAR_MIPMAP_LINEAR);
      gl.generateMipmap(gl.TEXTURE_2D);
      return texture;
    });
    gl.enable(gl.DEPTH_TEST);
    const canvas = gl.canvas;
    return p => {
      const t = 2 * p - 1;
      const aspect = canvas.width / canvas.height;
      gl.viewport(0, 0, canvas.width, canvas.height);
      gl.clear(gl.COLOR_BUFFER_BIT | gl.DEPTH_BUFFER_BIT);
      function ship(texture, az, el, roll, position, w, h, x, y) {
        const m = rotation(az, el, roll);
        gl.uniformMatrix3fv(matrix, false, m);
        gl.uniform3fv(origin, position);
        gl.uniform4fv(frame, framing(xyz, m, position, aspect, w, h, x, y));
        gl.bindTexture(gl.TEXTURE_2D, textures[texture]);
        gl.drawElements(gl.TRIANGLES, accessors[indices].count, gl.UNSIGNED_INT, 0);
      }
      if (solo) {
        ship(0, -18 + 44*t + 14*t*t, 16 - 9*t + 16*t*t, -14 - 24*t, [.192, .166, 2.18], .90, .92, .50, .50);
      } else {
        ship(0, 36 + 45*t, 16 - 9*t, 24 - 32*t, [-.84, .066, 6.66], .58, .86, .365, .54);
        ship(1, 30 + 39*t, 10 - 7*t, 19 - 29*t, [3.2, 1.97, 15.57], .26, .37, .82, .255);
        ship(0, 33 + 42*t, 8 - 7*t, 21 - 32*t, [5.28, -.43, 29.25], .145, .22, .765, .55);
      }
    };
  }

  window.icewingFlyby = (canvas, kind) => {
    const skip = () => {};
    if (!canvas.dataset.pack || !window.WebGL2RenderingContext) return skip;
    let gl;
    try {
      gl = canvas.getContext("webgl2", {alpha:true, antialias:true, powerPreference:"low-power"});
    } catch { return skip; }
    if (!gl) return skip;
    const solo = kind === "solo";
    const name = solo ? "vultureclassdroidfighter" : "tieininterceptor";
    const base = canvas.dataset.pack.replace(/\/$/, "") + "/media/ships/" + name + "/";
    const files = solo ? ["dfs081"] : ["grey", "the181"];
    let render, previous, current = .5;
    function draw(p) {
      current = p;
      if (!render) return;
      const cssWidth = canvas.clientWidth, cssHeight = canvas.clientHeight;
      const scale = Math.min(2, window.devicePixelRatio || 1, 1280 / cssWidth);
      const width = Math.round(cssWidth * scale);
      const height = Math.round(cssHeight * scale);
      if (!width || !height) return;
      if (width !== canvas.width || height !== canvas.height) {
        canvas.width = width;
        canvas.height = height;
      } else if (p === previous) return;
      render(p);
      previous = p;
      if (!canvas.classList.contains("ready")) {
        if (gl.isContextLost() || gl.getError() !== gl.NO_ERROR) render = undefined;
        else canvas.classList.add("ready");
      }
    }
    canvas.addEventListener("webglcontextlost", () => {
      render = undefined;
      canvas.classList.remove("ready");
    });
    Promise.all([
      fetch(base + "model.glb").then(response => {
        if (!response.ok) throw Error("Missing model");
        return response.arrayBuffer();
      }),
      ...files.map(async file => {
        const image = new Image();
        image.src = base + "tex/" + file + ".jpg";
        await image.decode();
        return image;
      })
    ]).then(([bytes, ...images]) => {
      render = setup(gl, bytes, images, solo);
      draw(current);
    }).catch(() => canvas.classList.remove("ready"));
    return draw;
  };
})();
