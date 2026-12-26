import { useEffect, useRef } from "preact/hooks";
import { useDirection } from "./direction";

/**
 * Layers of rock, one per setting. A layer that still needs work is folded and rough. Once its
 * setting is right it settles into a flat line. It draws only while something moves and is visible.
 *
 * Uses a 2-pass WebGL2 pipeline with a core `R32UI` integer FBO:
 *  - Pass 1 evaluates `top(i, x)` once per column (w x n), storing the exact IEEE-754 float32
 *    bit-pattern (`floatBitsToUint(y)`) in `R32UI`, skipping trig/noise when `u_rough[i] == 0.0`.
 *  - Pass 2 reads `uintBitsToFloat(texelFetch(u_tops, ivec2(col, i), 0).r)` instead of recomputing
 *    `top(i, x)` on every vertical pixel (~1,440x fewer evaluations at 1440p, 0 quantization error).
 */
const MOST = 48;
const VERT = `#version 300 es
void main() { vec2 p = vec2(gl_VertexID & 1, gl_VertexID >> 1); gl_Position = vec4(p * 4. - 1., 0., 1.); }`;

const TOP_FRAG = `#version 300 es
precision highp float;
uniform vec2 u_size;
uniform float u_scale, u_time;
uniform int u_count;
uniform float u_edge[${MOST}], u_rough[${MOST}];
out uvec4 color;
float hash(vec2 p) { vec3 q = fract(vec3(p.xyx) * .1031); q += dot(q, q.yzx + 33.33); return fract((q.x + q.y) * q.z); }
float noise(vec2 p) {
  vec2 i = floor(p), f = fract(p); f = f * f * (3. - 2. * f);
  return mix(mix(hash(i), hash(i + vec2(1, 0)), f.x), mix(hash(i + vec2(0, 1)), hash(i + 1.), f.x), f.y);
}
void main() {
  int i = int(gl_FragCoord.y);
  float r = u_rough[i];
  float y = u_edge[i] * u_size.y;
  if (r > 0.) {
    float x = gl_FragCoord.x / u_scale;
    float s = float(i) * 7.31, thick = u_size.y / float(u_count);
    float fold = sin(x * .0052 + s * .21 + u_time * .16) + .55 * sin(x * .0137 + s - u_time * .11);
    float jag = (noise(vec2(x * .021 + s, s + u_time * .05)) - .5) * 2.2 + (noise(vec2(x * .11, s)) - .5) * .5;
    y += r * thick * (fold * .95 + jag * .8);
  }
  color = uvec4(floatBitsToUint(y), 0u, 0u, 1u);
}`;

const MAIN_FRAG = `#version 300 es
precision highp float;
precision highp usampler2D;
uniform usampler2D u_tops;
uniform vec2 u_size;
uniform float u_scale, u_dots, u_pick;
uniform int u_count;
uniform float u_rough[${MOST}];
uniform vec3 u_ladder[5], u_seam, u_sky;
out vec4 color;
float hash(vec2 p) { vec3 q = fract(vec3(p.xyx) * .1031); q += dot(q, q.yzx + 33.33); return fract((q.x + q.y) * q.z); }
float noise(vec2 p) {
  vec2 i = floor(p), f = fract(p); f = f * f * (3. - 2. * f);
  return mix(mix(hash(i), hash(i + vec2(1, 0)), f.x), mix(hash(i + vec2(0, 1)), hash(i + 1.), f.x), f.y);
}
vec3 ladder(float t) {
  t = clamp(t, 0., .999) * 4.; int i = int(t);
  return mix(u_ladder[i], u_ladder[i + 1], smoothstep(0., 1., fract(t)));
}
void main() {
  int col = int(gl_FragCoord.x);
  vec2 p = vec2(gl_FragCoord.x, u_size.y * u_scale - gl_FragCoord.y) / u_scale;
  int layer = 0; float above = 1e4, below = 1e4;
  for (int i = 1; i < u_count; i++) {
    float top_y = uintBitsToFloat(texelFetch(u_tops, ivec2(col, i), 0).r);
    float d = p.y - top_y;
    if (d >= 0.) { layer = i; above = d; below = 1e4; } else { below = min(below, -d); }
  }
  if (layer == 0) { color = vec4(u_sky, 1.); return; }
  float id = float(layer), h = hash(vec2(id, 3.7)), rough = u_rough[layer];
  vec3 c = ladder(id / float(u_count) * .86 + h * .26);
  if (mod(id * 5. + 3., 11.) < 1.5) c = mix(c, u_seam, .88);
  // Fine bedding inside each layer, straight once it has settled.
  float bed = noise(vec2(p.x * mix(.004, .02, rough) + id * 9., above * .55));
  c *= .93 + .14 * bed;
  c *= 1. + .16 * exp(-above * .9) + .05 * exp(-above * .07);
  c *= 1. - .42 * exp(-below * .16) - .16 * exp(-below * .03);
  if (u_pick >= 0.) c *= abs(id - u_pick) < .5 ? 1.12 : .5;
  if (u_dots > .5) {
    vec2 cell = fract(vec2(p.x, p.y + mod(floor(p.x / 6.), 2.) * 3.) / 6.); float k = floor(cell.x * 3.);
    vec3 m = k < .5 ? vec3(1.5, .6, .6) : k < 1.5 ? vec3(.7, 1.3, .8) : vec3(.7, .8, 1.5);
    c = mix(c, c * m * (.55 + smoothstep(0., .25, cell.y) * smoothstep(1., .75, cell.y) * .8), .7);
  }
  c += (hash(gl_FragCoord.xy + 1.3) - .5) * .055;
  color = vec4(c, 1.);
}`;

const rgb = (h: string) => [1, 3, 5].map((i) => parseInt(h.slice(i, i + 2), 16) / 255);

function linkProgram(gl: WebGL2RenderingContext, fragSource: string): WebGLProgram | null {
  const vs = gl.createShader(gl.VERTEX_SHADER);
  const fs = gl.createShader(gl.FRAGMENT_SHADER);
  const program = gl.createProgram();
  if (!vs || !fs || !program) return null;
  gl.shaderSource(vs, VERT);
  gl.compileShader(vs);
  gl.shaderSource(fs, fragSource);
  gl.compileShader(fs);
  gl.attachShader(program, vs);
  gl.attachShader(program, fs);
  gl.linkProgram(program);
  gl.deleteShader(vs);
  gl.deleteShader(fs);
  if (!gl.getProgramParameter(program, gl.LINK_STATUS)) {
    gl.deleteProgram(program);
    return null;
  }
  return program;
}

type Props = {
  /** One number per layer from the top: 1 is rough, 0 is settled. Above them all is the page itself. */
  rough: number[];
  /** The layer to point out. */
  pick?: number;
  className?: string;
};

export function Strata({ rough, pick = -1, className }: Props) {
  const canvas = useRef<HTMLCanvasElement>(null);
  const { strata, tokens } = useDirection();
  const goal = useRef({ rough: [0, ...rough], pick: pick < 0 ? -1 : pick + 1, strata, tokens });
  const wake = useRef<(reanimate: boolean) => void>(() => {});
  const paintTheme = useRef<() => void>(() => {});
  const themeMounted = useRef(false);
  goal.current = { rough: [0, ...rough], pick: pick < 0 ? -1 : pick + 1, strata, tokens };

  useEffect(() => {
    const el = canvas.current;
    if (!el) return;
    const gl = el.getContext("webgl2", { antialias: false, alpha: false, powerPreference: "low-power" });
    if (!gl) return;

    type GpuState = {
      topProg: WebGLProgram;
      mainProg: WebGLProgram;
      tex: WebGLTexture;
      fbo: WebGLFramebuffer;
      topLoc: Record<"size" | "scale" | "time" | "count" | "rough" | "edge", WebGLUniformLocation | null>;
      mainLoc: Record<"tops" | "size" | "scale" | "dots" | "pick" | "count" | "rough" | "ladder" | "seam" | "sky", WebGLUniformLocation | null>;
    };

    let gpu: GpuState | null = null;
    const destroyGpu = () => {
      if (!gpu) return;
      gl.deleteFramebuffer(gpu.fbo);
      gl.deleteTexture(gpu.tex);
      gl.deleteProgram(gpu.topProg);
      gl.deleteProgram(gpu.mainProg);
      gpu = null;
    };

    const uploadTheme = () => {
      if (!gpu) return;
      const { strata: st, tokens: tk } = goal.current;
      gl.useProgram(gpu.mainProg);
      gl.uniform1i(gpu.mainLoc.tops, 0);
      gl.uniform3fv(gpu.mainLoc.ladder, st.ladder.flatMap(rgb));
      gl.uniform3fv(gpu.mainLoc.seam, rgb(st.seam));
      gl.uniform3fv(gpu.mainLoc.sky, rgb(tk.bg));
      gl.uniform1f(gpu.mainLoc.dots, st.dots);
    };

    // Preallocated uniform buffers (0 allocations/frame).
    const roughBuf = new Float32Array(MOST);
    const edgeBuf = new Float32Array(MOST);
    const now = goal.current.rough.slice(0, MOST);
    const still = matchMedia("(prefers-reduced-motion: reduce)");

    let frame = 0, last = 0, time = 40, pace = 1;
    let texW = 0, lastN = -1, topsDirty = true;
    let visible = true;
    let lost = false;

    const initGpu = (): boolean => {
      destroyGpu();
      const topProg = linkProgram(gl, TOP_FRAG);
      const mainProg = linkProgram(gl, MAIN_FRAG);
      if (!topProg || !mainProg) {
        if (topProg) gl.deleteProgram(topProg);
        if (mainProg) gl.deleteProgram(mainProg);
        return false;
      }
      const tex = gl.createTexture();
      const fbo = gl.createFramebuffer();
      if (!tex || !fbo) {
        gl.deleteProgram(topProg);
        gl.deleteProgram(mainProg);
        if (tex) gl.deleteTexture(tex);
        if (fbo) gl.deleteFramebuffer(fbo);
        return false;
      }
      gl.activeTexture(gl.TEXTURE0);
      gl.bindTexture(gl.TEXTURE_2D, tex);
      gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.NEAREST);
      gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.NEAREST);
      gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE);
      gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE);
      gl.texImage2D(gl.TEXTURE_2D, 0, gl.R32UI, 1, MOST, 0, gl.RED_INTEGER, gl.UNSIGNED_INT, null);
      gl.bindFramebuffer(gl.FRAMEBUFFER, fbo);
      gl.framebufferTexture2D(gl.FRAMEBUFFER, gl.COLOR_ATTACHMENT0, gl.TEXTURE_2D, tex, 0);
      const complete = gl.checkFramebufferStatus(gl.FRAMEBUFFER) === gl.FRAMEBUFFER_COMPLETE;
      gl.bindFramebuffer(gl.FRAMEBUFFER, null);
      if (!complete) {
        gl.deleteFramebuffer(fbo);
        gl.deleteTexture(tex);
        gl.deleteProgram(topProg);
        gl.deleteProgram(mainProg);
        return false;
      }
      gpu = {
        topProg,
        mainProg,
        tex,
        fbo,
        topLoc: {
          size: gl.getUniformLocation(topProg, "u_size"),
          scale: gl.getUniformLocation(topProg, "u_scale"),
          time: gl.getUniformLocation(topProg, "u_time"),
          count: gl.getUniformLocation(topProg, "u_count"),
          rough: gl.getUniformLocation(topProg, "u_rough"),
          edge: gl.getUniformLocation(topProg, "u_edge"),
        },
        mainLoc: {
          tops: gl.getUniformLocation(mainProg, "u_tops"),
          size: gl.getUniformLocation(mainProg, "u_size"),
          scale: gl.getUniformLocation(mainProg, "u_scale"),
          dots: gl.getUniformLocation(mainProg, "u_dots"),
          pick: gl.getUniformLocation(mainProg, "u_pick"),
          count: gl.getUniformLocation(mainProg, "u_count"),
          rough: gl.getUniformLocation(mainProg, "u_rough"),
          ladder: gl.getUniformLocation(mainProg, "u_ladder"),
          seam: gl.getUniformLocation(mainProg, "u_seam"),
          sky: gl.getUniformLocation(mainProg, "u_sky"),
        },
      };
      texW = 1;
      lastN = -1;
      topsDirty = true;
      uploadTheme();
      return true;
    };

    if (!initGpu()) return;

    const draw = (t: number) => {
      if (lost || !gpu || !visible) {
        frame = 0;
        return;
      }
      const dt = Math.min(Math.max((t - last) / 1000, 0), 0.05);
      last = t;
      const { rough: target, pick: picked } = goal.current;
      const n = Math.max(2, Math.min(target.length, MOST));
      if (now.length > n) now.length = n;

      const scale = Math.min(devicePixelRatio, 2);
      const w = Math.round(el.clientWidth * scale), h = Math.round(el.clientHeight * scale);
      if (w <= 0 || h <= 0) {
        frame = 0;
        return;
      }
      if (el.width !== w || el.height !== h) {
        el.width = w;
        el.height = h;
        topsDirty = true;
      }
      if (texW !== w) {
        texW = w;
        gl.activeTexture(gl.TEXTURE0);
        gl.bindTexture(gl.TEXTURE_2D, gpu.tex);
        gl.texImage2D(gl.TEXTURE_2D, 0, gl.R32UI, w, MOST, 0, gl.RED_INTEGER, gl.UNSIGNED_INT, null);
        topsDirty = true;
      }
      if (n !== lastN) {
        lastN = n;
        for (let i = 0; i < MOST; i++) edgeBuf[i] = (i + 0.32 * Math.sin(i * 2.4)) / n;
        topsDirty = true;
      }

      let moving = false;
      let anyRough = false;
      for (let i = 0; i < n; i++) {
        const want = target[i] ?? 0;
        const prev = now[i] ?? want;
        let next = still.matches ? want : prev + (want - prev) * (1 - Math.exp(-dt * 5));
        if (Math.abs(next - want) < 0.002) next = want;
        else moving = true;
        if (next !== prev) topsDirty = true;
        now[i] = next;
        roughBuf[i] = next;
        if (next > 0) anyRough = true;
      }
      for (let i = n; i < MOST; i++) roughBuf[i] = 0;

      // Folds drift for a few seconds, slow down and stop, so an open window costs nothing.
      pace = still.matches || !anyRough ? 0 : moving ? 1 : Math.max(0, pace - dt / 7);
      const dTime = dt * pace;
      if (dTime > 0) {
        time += dTime;
        topsDirty = true;
      }

      const cssW = w / scale, cssH = h / scale;
      // Pass 1: compute 1D layer heights into w x n R32UI FBO (skipped when only pick/theme changes).
      if (topsDirty) {
        topsDirty = false;
        gl.bindFramebuffer(gl.FRAMEBUFFER, gpu.fbo);
        gl.viewport(0, 0, w, n);
        gl.useProgram(gpu.topProg);
        gl.uniform2f(gpu.topLoc.size, cssW, cssH);
        gl.uniform1f(gpu.topLoc.scale, scale);
        gl.uniform1f(gpu.topLoc.time, time);
        gl.uniform1i(gpu.topLoc.count, n);
        gl.uniform1fv(gpu.topLoc.rough, roughBuf);
        gl.uniform1fv(gpu.topLoc.edge, edgeBuf);
        gl.drawArrays(gl.TRIANGLES, 0, 3);
        gl.bindFramebuffer(gl.FRAMEBUFFER, null);
      }

      // Pass 2: shade screen pixels reading exact float32 tops from u_tops.
      gl.viewport(0, 0, w, h);
      gl.useProgram(gpu.mainProg);
      gl.uniform2f(gpu.mainLoc.size, cssW, cssH);
      gl.uniform1f(gpu.mainLoc.scale, scale);
      gl.uniform1f(gpu.mainLoc.pick, picked);
      gl.uniform1i(gpu.mainLoc.count, n);
      gl.uniform1fv(gpu.mainLoc.rough, roughBuf);
      gl.drawArrays(gl.TRIANGLES, 0, 3);

      frame = moving || pace > 0 ? requestAnimationFrame(draw) : 0;
    };

    wake.current = (reanimate: boolean) => {
      if (reanimate) {
        pace = 1;
        topsDirty = true;
      }
      if (!frame && visible && !lost && gpu) {
        last = performance.now();
        frame = requestAnimationFrame(draw);
      }
    };
    paintTheme.current = () => {
      uploadTheme();
      wake.current(false);
    };

    // Recover automatically when Stratum's own graphics driver tool resets the GPU device.
    const onLost = (e: Event) => {
      e.preventDefault();
      lost = true;
      cancelAnimationFrame(frame);
      frame = 0;
    };
    const onRestored = () => {
      lost = false;
      if (initGpu()) wake.current(true);
    };
    el.addEventListener("webglcontextlost", onLost);
    el.addEventListener("webglcontextrestored", onRestored);

    // Pause rAF while scrolled off-screen; redraw on DPI changes between monitors.
    const seen =
      typeof IntersectionObserver === "function"
        ? new IntersectionObserver((entries) => {
            visible = entries.some((e) => e.isIntersecting);
            if (visible) wake.current(false);
            else {
              cancelAnimationFrame(frame);
              frame = 0;
            }
          })
        : null;
    seen?.observe(el);

    let dprMql: MediaQueryList | null = null;
    const watchDpr = () => {
      dprMql?.removeEventListener("change", onDpr);
      dprMql = matchMedia(`(resolution: ${devicePixelRatio}dppx)`);
      dprMql.addEventListener("change", onDpr, { once: true });
    };
    const onDpr = () => {
      watchDpr();
      wake.current(true);
    };
    watchDpr();

    const size = new ResizeObserver(() => wake.current(true));
    size.observe(el);
    wake.current(true);

    return () => {
      cancelAnimationFrame(frame);
      size.disconnect();
      seen?.disconnect();
      dprMql?.removeEventListener("change", onDpr);
      el.removeEventListener("webglcontextlost", onLost);
      el.removeEventListener("webglcontextrestored", onRestored);
      wake.current = () => {};
      paintTheme.current = () => {};
      destroyGpu();
    };
  }, []);

  useEffect(() => {
    if (themeMounted.current) paintTheme.current();
    else themeMounted.current = true;
  }, [strata, tokens]);
  const key = rough.join();
  useEffect(() => wake.current(true), [key]);
  useEffect(() => wake.current(false), [pick]);

  return <canvas ref={canvas} className={className} aria-hidden style={{ background: `linear-gradient(${strata.ladder.join()})` }} />;
}
