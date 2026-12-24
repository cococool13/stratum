import { ShaderMount } from "@paper-design/shaders-react";
import { useEffect, useState } from "react";
import type { Direction } from "./direction";

const hexToVec3 = (h: string): [number, number, number] =>
  [1, 3, 5].map((i) => parseInt(h.slice(i, i + 2), 16) / 255) as [number, number, number];

/**
 * The far plate. One fragment shader, two treatments read straight off the palette cards:
 *  - Moon haze: a five-stop ladder (#3A404E, #A19D98, #E2D8C7, #747883, #232836) laid across a
 *    diagonal band of moonlight, with film grain at 5% lightness.
 *  - Shrine gate: the ladder (#10121E to #E2D3CE) as light rising from below, seen through an
 *    18 px RGB phosphor triad with staggered scan gaps.
 */
const FRAG = /* glsl */ `#version 300 es
precision highp float;
// Shared with Paper's vertex shader, which declares them mediump: precisions must match.
uniform mediump vec2 u_resolution;
uniform mediump float u_pixelRatio;
uniform float u_time;
uniform vec3 u_c0; uniform vec3 u_c1; uniform vec3 u_c2; uniform vec3 u_c3; uniform vec3 u_c4;
uniform float u_shape;     // 0 band, 1 radial from light
uniform vec2 u_range;      // ladder window
uniform float u_exposure;
uniform float u_mode;      // 0 film grain, 1 CRT triad
uniform float u_grain;     // lightness amplitude
uniform float u_triad;     // triad width in css px
uniform vec2 u_light;      // light origin, uv with y down
uniform float u_angle;
uniform float u_spread;
out vec4 fragColor;

vec3 ladder(float t) {
  t = clamp(t, 0., 1.) * 4.;
  vec3 c = mix(u_c0, u_c1, smoothstep(0., 1., clamp(t, 0., 1.)));
  c = mix(c, u_c2, smoothstep(0., 1., clamp(t - 1., 0., 1.)));
  c = mix(c, u_c3, smoothstep(0., 1., clamp(t - 2., 0., 1.)));
  c = mix(c, u_c4, smoothstep(0., 1., clamp(t - 3., 0., 1.)));
  return c;
}
float hash(vec2 p) {
  vec3 p3 = fract(vec3(p.xyx) * .1031);
  p3 += dot(p3, p3.yzx + 33.33);
  return fract((p3.x + p3.y) * p3.z);
}

void main() {
  vec2 res = u_resolution / u_pixelRatio;
  vec2 px = gl_FragCoord.xy / u_pixelRatio;
  vec2 uv = vec2(px.x / res.x, 1. - px.y / res.y);
  float aspect = res.x / res.y;
  vec2 d = (uv - u_light) * vec2(aspect, 1.);
  float slow = u_time * .06;
  float t;
  if (u_shape < .5) {
    vec2 dir = vec2(sin(u_angle), cos(u_angle));
    float s = dot(d, dir) + .018 * sin(slow + uv.x * 2.4) + .012 * sin(slow * 1.7 + uv.y * 3.1);
    t = .5 + s * u_spread;
  } else {
    float r = length(d * vec2(.62, 1.)) + .015 * sin(slow + uv.x * 3.);
    t = 1. - r * u_spread;
  }
  t = mix(u_range.x, u_range.y, clamp(t, 0., 1.));
  vec3 col = ladder(t) * u_exposure;

  if (u_mode > .5) {
    float cell = u_triad;
    float column = floor(px.x / cell);
    float fy = fract((px.y + mod(column, 2.) * cell * .5) / cell);
    float fx = fract(px.x / cell);
    float k = floor(fx * 3.);
    vec3 m = k < .5 ? vec3(1., .22, .2) : (k < 1.5 ? vec3(.3, 1., .45) : vec3(.35, .45, 1.));
    float sx = fract(fx * 3.);
    float ex = smoothstep(.0, .2, sx) * smoothstep(1., .8, sx);
    float ey = smoothstep(.0, .14, fy) * smoothstep(1., .86, fy);
    vec3 mask = m * ex * ey;
    float lum = dot(col, vec3(.299, .587, .114));
    // Dark areas keep a faint lattice; bright areas light their phosphors.
    col = mix(col * .5, col * mask * 2.3, .55 + .4 * smoothstep(.05, .5, lum));
    col *= 1. + .035 * sin(px.y * .045 - u_time * 1.6);
  }

  float frame = floor(u_time * 24.);
  float n = hash(px * 1.31 + frame * vec2(17.3, 7.7)) + hash(px.yx * .97 - frame * 3.1);
  col += (n * .5 - .5) * 2. * u_grain;
  fragColor = vec4(clamp(col, 0., 1.), 1.);
}
`;

export function HazeShader({ className, direction }: { className?: string; direction: Direction }) {
  const s = direction.shader;
  const [reduced, setReduced] = useState(false);
  useEffect(() => {
    const mq = window.matchMedia("(prefers-reduced-motion: reduce)");
    const on = () => setReduced(mq.matches);
    on();
    mq.addEventListener("change", on);
    return () => mq.removeEventListener("change", on);
  }, []);
  const [c0, c1, c2, c3, c4] = s.ladder.map(hexToVec3);
  return (
    <ShaderMount
      className={className}
      fragmentShader={FRAG}
      speed={reduced ? 0 : 1}
      frame={4200}
      maxPixelCount={1920 * 1200 * 2}
      uniforms={{
        u_c0: c0,
        u_c1: c1,
        u_c2: c2,
        u_c3: c3,
        u_c4: c4,
        u_shape: s.shape,
        u_range: s.range,
        u_exposure: s.exposure,
        u_mode: s.mode,
        u_grain: s.grain,
        u_triad: 18,
        u_light: s.light,
        u_angle: s.angle,
        u_spread: s.spread,
      }}
    />
  );
}
