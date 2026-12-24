import { useEffect, useRef } from "react";
import { useDirection } from "./direction";

/**
 * Layers of rock, one per setting. A layer that still needs work is folded and rough. Once its
 * setting is right it settles into a flat line. It draws only while something moves.
 */
const MOST = 48;
const FRAG = `#version 300 es
precision highp float;
uniform vec2 u_size; uniform float u_scale, u_time, u_dots, u_pick;
uniform int u_count;
uniform float u_edge[${MOST}], u_rough[${MOST}];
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
float top(int i, float x) {
  float s = float(i) * 7.31, thick = u_size.y / float(u_count);
  float fold = sin(x * .0052 + s * .21 + u_time * .16) + .55 * sin(x * .0137 + s - u_time * .11);
  float jag = (noise(vec2(x * .021 + s, s + u_time * .05)) - .5) * 2.2 + (noise(vec2(x * .11, s)) - .5) * .5;
  return u_edge[i] * u_size.y + u_rough[i] * thick * (fold * .95 + jag * .8);
}
void main() {
  vec2 p = vec2(gl_FragCoord.x, u_size.y * u_scale - gl_FragCoord.y) / u_scale;
  int layer = 0; float above = 1e4, below = 1e4;
  for (int i = 1; i < u_count; i++) {
    float d = p.y - top(i, p.x);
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
const VERT = `#version 300 es
void main() { vec2 p = vec2(gl_VertexID & 1, gl_VertexID >> 1); gl_Position = vec4(p * 4. - 1., 0., 1.); }`;

const rgb = (h: string) => [1, 3, 5].map((i) => parseInt(h.slice(i, i + 2), 16) / 255);

function compile(gl: WebGL2RenderingContext) {
  const program = gl.createProgram();
  for (const [kind, text] of [[gl.VERTEX_SHADER, VERT], [gl.FRAGMENT_SHADER, FRAG]] as const) {
    const s = gl.createShader(kind)!;
    gl.shaderSource(s, text);
    gl.compileShader(s);
    gl.attachShader(program, s);
  }
  gl.linkProgram(program);
  if (!gl.getProgramParameter(program, gl.LINK_STATUS)) return null;
  gl.useProgram(program);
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
  const goal = useRef({ rough, pick });
  const wake = useRef(() => {});
  const { strata, tokens } = useDirection();
  goal.current = { rough: [0, ...rough], pick: pick < 0 ? -1 : pick + 1 };

  useEffect(() => {
    const el = canvas.current!;
    const gl = el.getContext("webgl2", { antialias: false, alpha: false, powerPreference: "low-power" });
    const program = gl && compile(gl);
    // Without WebGL the plain gradient from the style sheet stays.
    if (!gl || !program) return;
    const at = (n: string) => gl.getUniformLocation(program, n);
    const still = matchMedia("(prefers-reduced-motion: reduce)");
    const now: number[] = goal.current.rough.slice(0, MOST);
    let frame = 0, last = 0, time = 40, pace = 1;
    const draw = (t: number) => {
      const dt = Math.min((t - last) / 1000, 0.05);
      last = t;
      const { rough, pick } = goal.current;
      const n = Math.max(2, Math.min(rough.length, MOST));
      let moving = false;
      for (let i = 0; i < n; i++) {
        const want = rough[i] ?? 0;
        now[i] = still.matches ? want : (now[i] ?? want) + (want - (now[i] ?? want)) * (1 - Math.exp(-dt * 5));
        if (Math.abs(now[i] - want) < 0.002) now[i] = want;
        else moving = true;
      }
      // Folds drift for a few seconds, slow down and stop, so an open window costs nothing.
      pace = still.matches ? 0 : moving ? 1 : Math.max(0, pace - dt / 7);
      time += dt * pace;
      const scale = Math.min(devicePixelRatio, 2);
      const w = Math.round(el.clientWidth * scale), h = Math.round(el.clientHeight * scale);
      if (el.width !== w || el.height !== h) {
        el.width = w;
        el.height = h;
      }
      gl.viewport(0, 0, w, h);
      gl.uniform2f(at("u_size"), w / scale, h / scale);
      gl.uniform1f(at("u_scale"), scale);
      gl.uniform1f(at("u_time"), time);
      gl.uniform1f(at("u_pick"), pick);
      gl.uniform1i(at("u_count"), n);
      gl.uniform1fv(at("u_rough"), Float32Array.from({ length: MOST }, (_, i) => now[i] ?? 0));
      gl.uniform1fv(at("u_edge"), Float32Array.from({ length: MOST }, (_, i) => (i + 0.32 * Math.sin(i * 2.4)) / n));
      gl.drawArrays(gl.TRIANGLES, 0, 3);
      frame = moving || pace > 0 ? requestAnimationFrame(draw) : 0;
    };
    wake.current = () => {
      pace = 1;
      if (!frame) {
        last = performance.now();
        frame = requestAnimationFrame(draw);
      }
    };
    gl.uniform3fv(at("u_ladder"), strata.ladder.flatMap(rgb));
    gl.uniform3fv(at("u_seam"), rgb(strata.seam));
    gl.uniform3fv(at("u_sky"), rgb(tokens.bg));
    gl.uniform1f(at("u_dots"), strata.dots);
    const size = new ResizeObserver(() => wake.current());
    size.observe(el);
    return () => {
      cancelAnimationFrame(frame);
      size.disconnect();
      wake.current = () => {};
    };
  }, [strata, tokens]);

  const key = rough.join();
  useEffect(() => wake.current(), [key, pick]);

  return <canvas ref={canvas} className={className} aria-hidden style={{ background: `linear-gradient(${strata.ladder.join()})` }} />;
}

