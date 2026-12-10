// Two tiles drawn once on a canvas and handed to CSS as data URLs:
// film grain (Moon haze: 5% lightness) and the phosphor triad (Shrine gate: 18 px).
// No SVG turbulence: real per-pixel noise and a real subpixel mask.

function seeded(seed: number) {
  let s = seed;
  return () => (s = (s * 16807) % 2147483647) / 2147483647;
}

export function grainTile(size = 160, amount = 0.05): string {
  const c = document.createElement("canvas");
  c.width = c.height = size;
  const ctx = c.getContext("2d");
  if (!ctx) return "";
  const img = ctx.createImageData(size, size);
  const rnd = seeded(7);
  for (let i = 0; i < img.data.length; i += 4) {
    // Gaussian-ish: average of three uniforms, centred on mid grey.
    const n = (rnd() + rnd() + rnd()) / 3 - 0.5;
    const v = 128 + n * 255 * amount * 4;
    img.data[i] = img.data[i + 1] = img.data[i + 2] = v;
    img.data[i + 3] = 255;
  }
  ctx.putImageData(img, 0, 0);
  return c.toDataURL("image/png");
}

/** One 18 px triad: three 6 px phosphor stripes (R, G, B) with a dark gap, staggered every other column. */
export function triadTile(triad = 18): string {
  const w = triad * 2;
  const h = triad;
  const c = document.createElement("canvas");
  c.width = w;
  c.height = h;
  const ctx = c.getContext("2d");
  if (!ctx) return "";
  const sub = triad / 3;
  const colors = ["rgba(255,70,60,1)", "rgba(80,255,120,1)", "rgba(90,120,255,1)"];
  for (let col = 0; col < 2; col++) {
    const yOff = col === 1 ? h / 2 : 0;
    for (let k = 0; k < 3; k++) {
      ctx.fillStyle = colors[k];
      const x = col * triad + k * sub + 1;
      for (const dy of [-h, 0]) ctx.fillRect(x, yOff + dy + 2, sub - 2, h - 4);
    }
  }
  return c.toDataURL("image/png");
}

let done = false;
export function installTextures() {
  if (done || typeof document === "undefined") return;
  done = true;
  const root = document.documentElement;
  const g = grainTile();
  const t = triadTile(18);
  if (g) root.style.setProperty("--tex-grain", `url("${g}")`);
  if (t) root.style.setProperty("--tex-triad", `url("${t}")`);
}
