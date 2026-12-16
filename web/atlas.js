// Shared atlas vocabulary: one star hue per top-level folder and a catalog
// designation per note ("SIS 003"), used by the tree, the top bar and the graph.

// Star colours, roughly along the stellar classes, tuned for the chart blue ground.
export const STAR_HUES = [
  "#e0c36a", // G, gold
  "#8fb8ff", // B, blue-white
  "#f08a64", // K, orange
  "#b9a3ff", // violet
  "#7fd6c2", // teal
  "#ff9db0", // rose
  "#d8e1ea", // A, white
  "#c7d96b", // lime
];

export const ROOT_HUE = "#f4e4b0";

export function topFolder(path) {
  const index = path.indexOf("/");
  return index === -1 ? "" : path.slice(0, index);
}

function hash(text) {
  let value = 0;
  for (let i = 0; i < text.length; i++) value = (value * 31 + text.charCodeAt(i)) >>> 0;
  return value;
}

// Folders seen in the index get hues in alphabetical order, so neighbours never
// share a colour; unknown folders fall back to a hash.
const assigned = new Map();

export function assignHues(folders) {
  assigned.clear();
  [...new Set(folders.filter(Boolean))]
    .sort((a, b) => a.localeCompare(b, "es"))
    .forEach((folder, index) => assigned.set(folder.toLowerCase(), STAR_HUES[index % STAR_HUES.length]));
}

export function hueFor(folder) {
  const top = folder.split("/")[0];
  if (!top) return ROOT_HUE;
  const key = top.toLowerCase();
  return assigned.get(key) || STAR_HUES[hash(key) % STAR_HUES.length];
}

// A quiet, static night sky painted once and used as the page ground behind
// notes. Small dim stars, a faint band of dust and two or three soft clouds in
// the constellation hues. It never moves, so it never competes with the text.
export function paintSky(root = document.documentElement) {
  const W = Math.min(2200, Math.max(1200, Math.round(window.screen.width || 1600)));
  const H = Math.min(1400, Math.max(800, Math.round(window.screen.height || 1000)));
  const canvas = document.createElement("canvas");
  canvas.width = W;
  canvas.height = H;
  const ctx = canvas.getContext("2d");
  if (!ctx) return;
  let seed = 0x5e71a;
  const rnd = () => {
    seed ^= seed << 13; seed ^= seed >>> 17; seed ^= seed << 5;
    return ((seed >>> 0) % 100000) / 100000;
  };
  ctx.fillStyle = "#0e1a2b";
  ctx.fillRect(0, 0, W, H);

  // Soft clouds, very low alpha.
  ctx.globalCompositeOperation = "lighter";
  const clouds = [
    [0.18, 0.22, 0.32, "#8fb8ff", 0.05],
    [0.82, 0.7, 0.36, "#b9a3ff", 0.045],
    [0.62, 0.12, 0.22, "#7fd6c2", 0.03],
  ];
  for (const [cx, cy, r, hue, a] of clouds) {
    const g = ctx.createRadialGradient(cx * W, cy * H, 0, cx * W, cy * H, r * W);
    const [R, G, B] = [1, 3, 5].map((i) => parseInt(hue.slice(i, i + 2), 16));
    g.addColorStop(0, `rgba(${R},${G},${B},${a})`);
    g.addColorStop(1, `rgba(${R},${G},${B},0)`);
    ctx.fillStyle = g;
    ctx.fillRect(0, 0, W, H);
  }

  // A diagonal band of dust, like a far arm of the galaxy.
  for (let i = 0; i < 1400; i++) {
    const t = rnd();
    const spread = (rnd() + rnd() + rnd() - 1.5) * 0.16 * H;
    const x = t * W * 1.2 - W * 0.1;
    const y = H * 0.85 - t * H * 0.7 + spread;
    ctx.fillStyle = `rgba(200,214,235,${0.05 + rnd() * 0.12})`;
    ctx.fillRect(x, y, 1, 1);
  }

  // Stars: mostly faint pin-pricks, a few brighter ones with a tiny glow.
  const count = Math.round((W * H) / 2600);
  for (let i = 0; i < count; i++) {
    const x = rnd() * W;
    const y = rnd() * H;
    const m = rnd();
    const alpha = m > 0.985 ? 0.65 : m > 0.9 ? 0.35 : 0.08 + rnd() * 0.16;
    const size = m > 0.985 ? 1.6 : m > 0.9 ? 1.1 : 0.8;
    const warm = rnd() > 0.82;
    const color = warm ? "244,228,176" : "216,225,234";
    if (m > 0.985) {
      const g = ctx.createRadialGradient(x, y, 0, x, y, 6);
      g.addColorStop(0, `rgba(${color},0.18)`);
      g.addColorStop(1, `rgba(${color},0)`);
      ctx.fillStyle = g;
      ctx.fillRect(x - 6, y - 6, 12, 12);
    }
    ctx.fillStyle = `rgba(${color},${alpha})`;
    ctx.beginPath();
    ctx.arc(x, y, size / 2, 0, Math.PI * 2);
    ctx.fill();
  }
  root.style.setProperty("--sky", `url("${canvas.toDataURL("image/webp", 0.9)}")`);
}
