import { assignHues, hueFor, ROOT_HUE } from "./atlas.js";

function escapeHtml(text) {
  return String(text)
    .replaceAll("&", "&amp;")
    .replaceAll("<", "&lt;")
    .replaceAll(">", "&gt;")
    .replaceAll('"', "&quot;");
}

// Small deterministic PRNG so the sky looks the same on every visit.
function rng(seed) {
  let s = seed >>> 0 || 1;
  return () => {
    s ^= s << 13;
    s ^= s >>> 17;
    s ^= s << 5;
    return (s >>> 0) / 4294967296;
  };
}

function hexToRgb(hex) {
  const value = parseInt(hex.slice(1), 16);
  return [(value >> 16) & 255, (value >> 8) & 255, value & 255];
}

const SPRITES = new Map();
// A soft star: white core, coloured corona, fading to nothing.
function starSprite(hue) {
  if (SPRITES.has(hue)) return SPRITES.get(hue);
  const size = 96;
  const canvas = document.createElement("canvas");
  canvas.width = canvas.height = size;
  const ctx = canvas.getContext("2d");
  const [r, g, b] = hexToRgb(hue);
  const grad = ctx.createRadialGradient(size / 2, size / 2, 0, size / 2, size / 2, size / 2);
  grad.addColorStop(0, "rgba(255,255,255,1)");
  grad.addColorStop(0.12, `rgba(${r},${g},${b},0.95)`);
  grad.addColorStop(0.32, `rgba(${r},${g},${b},0.28)`);
  grad.addColorStop(0.6, `rgba(${r},${g},${b},0.07)`);
  grad.addColorStop(1, `rgba(${r},${g},${b},0)`);
  ctx.fillStyle = grad;
  ctx.fillRect(0, 0, size, size);
  SPRITES.set(hue, canvas);
  return canvas;
}

const reducedMotion = () => window.matchMedia("(prefers-reduced-motion: reduce)").matches;

export class GraphView {
  constructor(canvas, tooltip, data, options = {}) {
    this.canvas = canvas;
    this.ctx = canvas.getContext("2d");
    this.tooltip = tooltip;
    this.onOpen = options.onOpen || (() => {});
    this.wheelZoom = options.wheelZoom !== false;
    this.insetLeft = options.insetLeft || null;
    this.insetTop = options.insetTop || null;
    this.fitPad = options.fitPad || null;
    this.labelDegree = options.labelDegree || null;
    this.view = { x: 0, y: 0, k: 1 };
    this.query = "";
    this.hover = null;
    this.dragNode = null;
    this.dragStart = null;
    this.panning = false;
    this.moved = false;
    this.last = { x: 0, y: 0 };
    this.alpha = 1;
    this.raf = null;
    this.destroyed = false;
    this.dpr = Math.min(window.devicePixelRatio || 1, 2);
    this.totalNotes = data.nodes.length;
    this.time = 0;
    this.spin = 0;
    // Star brightness chosen by the reader: 0.3 (faint) to 2 (blazing).
    this.brightness = clampBrightness(options.brightness ?? 1);
    this.lastFrame = performance.now();

    let nodes = data.nodes;
    let dropped = 0;
    if (nodes.length > 900) {
      nodes = [...nodes].sort((a, b) => b.degree - a.degree).slice(0, 900);
      dropped = data.nodes.length - nodes.length;
    }
    this.dropped = dropped;

    // Constellations: one per top-level folder, the root notes form the core.
    assignHues(data.nodes.map((node) => (node.folder || "").split("/")[0]));
    const groups = new Map();
    for (const node of nodes) {
      const top = (node.folder || "").split("/")[0];
      if (!groups.has(top)) groups.set(top, { name: top || "Raíz", key: top, hue: top ? hueFor(top) : ROOT_HUE, count: 0 });
      groups.get(top).count++;
    }
    const ordered = [...groups.values()].sort((a, b) => (a.key === "" ? -1 : b.key === "" ? 1 : b.count - a.count));
    this.constellations = ordered;
    const scale = 70 + Math.sqrt(nodes.length) * 16;
    let armIndex = 0;
    for (const group of ordered) {
      if (group.key === "") {
        group.ax = 0;
        group.ay = 0;
        continue;
      }
      const arm = armIndex % 2;
      const step = 1 + Math.floor(armIndex / 2);
      const angle = arm * Math.PI + step * 1.15;
      const radius = scale * (0.95 + step * 0.7);
      group.ax = Math.cos(angle) * radius;
      group.ay = Math.sin(angle) * radius;
      armIndex++;
    }
    this.galaxyRadius = scale * (1.5 + Math.ceil(armIndex / 2) * 0.7);

    const random = rng(nodes.length * 7919 + 17);
    this.nodes = nodes.map((node, index) => {
      const top = (node.folder || "").split("/")[0];
      const group = groups.get(top);
      const a = random() * Math.PI * 2;
      const d = 20 + random() * 60;
      return {
        ...node,
        index,
        group,
        x: group.ax + Math.cos(a) * d,
        y: group.ay + Math.sin(a) * d,
        vx: 0,
        vy: 0,
        r: Math.min(9, 2.6 + Math.sqrt(node.degree) * 1.5),
        color: group.hue,
        phase: random() * Math.PI * 2,
        match: true,
      };
    });
    const byId = new Map(this.nodes.map((n) => [n.id, n]));
    this.links = [];
    for (const link of data.links) {
      const source = byId.get(link.source);
      const target = byId.get(link.target);
      if (source && target) this.links.push({ source, target });
    }
    this.adjacency = new Map();
    for (const link of this.links) {
      if (!this.adjacency.has(link.source.id)) this.adjacency.set(link.source.id, new Set());
      if (!this.adjacency.has(link.target.id)) this.adjacency.set(link.target.id, new Set());
      this.adjacency.get(link.source.id).add(link.target.id);
      this.adjacency.get(link.target.id).add(link.source.id);
    }

    this.buildSky();

    this.onPointerDown = this.pointerDown.bind(this);
    this.onPointerMove = this.pointerMove.bind(this);
    this.onPointerUp = this.pointerUp.bind(this);
    this.onWheel = this.wheel.bind(this);
    this.onLeave = this.pointerLeave.bind(this);
    this.onDouble = this.doubleClick.bind(this);
    this.canvas.addEventListener("pointerdown", this.onPointerDown);
    this.canvas.addEventListener("pointermove", this.onPointerMove);
    this.canvas.addEventListener("pointerup", this.onPointerUp);
    this.canvas.addEventListener("pointercancel", this.onPointerUp);
    this.canvas.addEventListener("pointerleave", this.onLeave);
    this.canvas.addEventListener("wheel", this.onWheel, { passive: false });
    this.canvas.addEventListener("dblclick", this.onDouble);

    this.resizeObserver = new ResizeObserver(() => this.resize());
    this.resizeObserver.observe(this.canvas.parentElement);
    this.resize();
    for (let i = 0; i < 200; i++) this.step();
    this.alpha = 0.3;
    this.fit();
    this.tick();
  }

  // Background stars (screen space, three parallax depths) and spiral-arm dust
  // (world space, turning slowly around the core).
  buildSky() {
    const random = rng(4242);
    this.stars = [];
    const layers = [
      { count: 260, depth: 0.04, size: [0.4, 0.9], alpha: [0.25, 0.55] },
      { count: 120, depth: 0.1, size: [0.6, 1.3], alpha: [0.35, 0.75] },
      { count: 40, depth: 0.2, size: [1, 1.8], alpha: [0.5, 0.95] },
    ];
    for (const layer of layers) {
      for (let i = 0; i < layer.count; i++) {
        const tint = random();
        this.stars.push({
          x: random() * 2400,
          y: random() * 1600,
          depth: layer.depth,
          size: layer.size[0] + random() * (layer.size[1] - layer.size[0]),
          alpha: layer.alpha[0] + random() * (layer.alpha[1] - layer.alpha[0]),
          color: tint < 0.15 ? "#ffd9a8" : tint < 0.3 ? "#bcd3ff" : "#e9eef5",
          twinkle: layer.depth > 0.15 ? 0.8 + random() * 2 : 0,
          phase: random() * Math.PI * 2,
        });
      }
    }
    this.dust = [];
    const R = this.galaxyRadius;
    for (let i = 0; i < 900; i++) {
      const arm = i % 2;
      const t = Math.pow(random(), 0.8);
      const spread = (random() - 0.5) * (0.35 + t * 0.5);
      const angle = arm * Math.PI + t * 4.4 + spread;
      const radius = R * (0.06 + t * 0.95) * (0.9 + random() * 0.2);
      const warm = random() < 0.5 - t * 0.35;
      this.dust.push({
        a: angle,
        r: radius,
        size: 0.6 + random() * 1.6,
        alpha: 0.2 + random() * 0.45 * (1 - t * 0.5),
        color: warm ? "255,214,160" : "170,196,255",
      });
    }
  }

  get width() {
    return this.canvas.clientWidth || 1;
  }

  get height() {
    return this.canvas.clientHeight || 1;
  }

  resize() {
    const w = this.canvas.clientWidth || 1;
    const h = this.canvas.clientHeight || 1;
    this.dpr = Math.min(window.devicePixelRatio || 1, 2);
    this.canvas.width = Math.round(w * this.dpr);
    this.canvas.height = Math.round(h * this.dpr);
  }

  fit() {
    if (!this.nodes.length) return;
    let minX = Infinity, minY = Infinity, maxX = -Infinity, maxY = -Infinity;
    for (const node of this.nodes) {
      minX = Math.min(minX, node.x);
      minY = Math.min(minY, node.y);
      maxX = Math.max(maxX, node.x);
      maxY = Math.max(maxY, node.y);
    }
    const pad = this.fitPad ? this.fitPad() : Math.min(140, Math.min(this.width, this.height) * 0.18);
    // Room taken by an overlay on the left (the landing's title).
    const inset = Math.max(0, Math.min(this.width * 0.5, this.insetLeft ? this.insetLeft() : 0));
    const top = Math.max(0, Math.min(this.height * 0.5, this.insetTop ? this.insetTop() : 0));
    const w = Math.max(1, this.width - inset - pad * 2);
    const h = Math.max(1, this.height - top - pad * 2);
    const spanX = Math.max(1, maxX - minX);
    const spanY = Math.max(1, maxY - minY);
    const k = Math.min(w / spanX, h / spanY, 2.2);
    this.view.k = Math.max(0.12, k);
    const cx = (minX + maxX) / 2;
    const cy = (minY + maxY) / 2;
    this.view.x = inset + (this.width - inset) / 2 - cx * this.view.k;
    this.view.y = top + (this.height - top) / 2 - cy * this.view.k;
    this.draw();
  }

  zoomBy(factor) {
    this.zoomAt(this.width / 2, this.height / 2, factor);
  }

  zoomAt(sx, sy, factor) {
    const next = Math.min(5, Math.max(0.12, this.view.k * factor));
    const wx = (sx - this.view.x) / this.view.k;
    const wy = (sy - this.view.y) / this.view.k;
    this.view.k = next;
    this.view.x = sx - wx * next;
    this.view.y = sy - wy * next;
    this.draw();
  }

  setBrightness(value) {
    this.brightness = clampBrightness(value);
  }

  setFilter(query) {
    this.query = query.trim().toLowerCase();
    for (const node of this.nodes) {
      node.match =
        !this.query ||
        node.title.toLowerCase().includes(this.query) ||
        node.id.toLowerCase().includes(this.query) ||
        node.folder.toLowerCase().includes(this.query);
    }
    this.draw();
  }

  screenToWorld(x, y) {
    return { x: (x - this.view.x) / this.view.k, y: (y - this.view.y) / this.view.k };
  }

  nodeAt(x, y) {
    const world = this.screenToWorld(x, y);
    const radius = 14 / this.view.k;
    let best = null;
    let bestDist = Infinity;
    for (const node of this.nodes) {
      const dist = Math.hypot(node.x - world.x, node.y - world.y);
      if (dist < Math.max(node.r * 1.6, radius) && dist < bestDist) {
        best = node;
        bestDist = dist;
      }
    }
    return best;
  }

  pointerDown(event) {
    if (event.button !== 0) return;
    const rect = this.canvas.getBoundingClientRect();
    const x = event.clientX - rect.left;
    const y = event.clientY - rect.top;
    const node = this.nodeAt(x, y);
    this.canvas.setPointerCapture(event.pointerId);
    this.moved = false;
    this.last = { x, y };
    if (node) {
      this.dragNode = node;
      this.dragStart = { x, y, nx: node.x, ny: node.y };
      this.alpha = Math.max(this.alpha, 0.35);
    } else {
      this.panning = true;
      this.dragStart = { x, y, vx: this.view.x, vy: this.view.y };
    }
  }

  pointerMove(event) {
    const rect = this.canvas.getBoundingClientRect();
    const x = event.clientX - rect.left;
    const y = event.clientY - rect.top;
    const dx = x - this.last.x;
    const dy = y - this.last.y;
    if (Math.abs(dx) + Math.abs(dy) > 2) this.moved = true;
    this.last = { x, y };

    if (this.dragNode) {
      const world = this.screenToWorld(x, y);
      this.dragNode.x = world.x;
      this.dragNode.y = world.y;
      this.dragNode.vx = 0;
      this.dragNode.vy = 0;
      this.alpha = Math.max(this.alpha, 0.3);
      this.canvas.classList.add("dragging");
      this.hideTooltip();
      return;
    }
    if (this.panning && this.dragStart) {
      this.view.x = this.dragStart.vx + (x - this.dragStart.x);
      this.view.y = this.dragStart.vy + (y - this.dragStart.y);
      this.canvas.classList.add("dragging");
      return;
    }
    const node = this.nodeAt(x, y);
    this.hover = node;
    this.canvas.style.cursor = node ? "pointer" : "grab";
    if (node) {
      const folder = node.folder ? node.folder : "raíz";
      this.tooltip.innerHTML = `<strong>${escapeHtml(node.title)}</strong>${escapeHtml(folder)} · ${node.degree} ${node.degree === 1 ? "enlace" : "enlaces"}`;
      this.tooltip.style.left = `${event.clientX}px`;
      this.tooltip.style.top = `${event.clientY - 14}px`;
      this.tooltip.classList.add("visible");
    } else {
      this.hideTooltip();
    }
  }

  pointerUp() {
    if (this.dragNode) {
      const node = this.dragNode;
      this.dragNode = null;
      this.dragStart = null;
      this.canvas.classList.remove("dragging");
      if (!this.moved) this.onOpen(node.id);
      return;
    }
    if (this.panning) {
      this.panning = false;
      this.dragStart = null;
      this.canvas.classList.remove("dragging");
    }
  }

  pointerLeave() {
    this.hover = null;
    this.hideTooltip();
  }

  doubleClick(event) {
    if (event.target !== this.canvas) return;
    this.fit();
  }

  hideTooltip() {
    this.tooltip.classList.remove("visible");
  }

  wheel(event) {
    // On the public page the wheel scrolls the page; zoom stays on the buttons.
    if (this.wheelZoom === false) return;
    event.preventDefault();
    const rect = this.canvas.getBoundingClientRect();
    const factor = Math.exp(-event.deltaY * 0.0016);
    this.zoomAt(event.clientX - rect.left, event.clientY - rect.top, factor);
  }

  step() {
    const nodes = this.nodes;
    if (!nodes.length) return;
    const cell = 120;
    const grid = new Map();
    for (const node of nodes) {
      const key = `${Math.floor(node.x / cell)},${Math.floor(node.y / cell)}`;
      let bucket = grid.get(key);
      if (!bucket) grid.set(key, (bucket = []));
      bucket.push(node);
    }
    const REPULSION = 4200;
    for (const node of nodes) {
      if (node === this.dragNode) continue;
      const gx = Math.floor(node.x / cell);
      const gy = Math.floor(node.y / cell);
      for (let ox = -1; ox <= 1; ox++) {
        for (let oy = -1; oy <= 1; oy++) {
          const bucket = grid.get(`${gx + ox},${gy + oy}`);
          if (!bucket) continue;
          for (const other of bucket) {
            if (other === node) continue;
            let dx = node.x - other.x;
            let dy = node.y - other.y;
            let dist2 = dx * dx + dy * dy;
            if (dist2 < 1) {
              dx = (Math.random() - 0.5) * 2;
              dy = (Math.random() - 0.5) * 2;
              dist2 = 4;
            }
            if (dist2 > cell * cell * 4) continue;
            const dist = Math.sqrt(dist2);
            const force = REPULSION / Math.max(dist2, 160);
            node.vx += (dx / dist) * force;
            node.vy += (dy / dist) * force;
          }
        }
      }
      // Each star is held by its constellation, which sits on a spiral arm.
      node.vx += (node.group.ax - node.x) * 0.009;
      node.vy += (node.group.ay - node.y) * 0.009;
      node.vx *= 0.84;
      node.vy *= 0.84;
      node.x += node.vx;
      node.y += node.vy;
    }
    const REST = 85;
    const SPRING = 0.004;
    for (const link of this.links) {
      const a = link.source;
      const b = link.target;
      const dx = b.x - a.x;
      const dy = b.y - a.y;
      const dist = Math.hypot(dx, dy) || 1;
      // Links across constellations stay as long lines instead of merging them.
      const same = a.group === b.group;
      const force = same ? (dist - REST) * SPRING : (dist - REST * 3) * SPRING * 0.15;
      const fx = (dx / dist) * force;
      const fy = (dy / dist) * force;
      if (a !== this.dragNode) {
        a.vx += fx;
        a.vy += fy;
      }
      if (b !== this.dragNode) {
        b.vx -= fx;
        b.vy -= fy;
      }
    }
  }

  tick() {
    if (this.destroyed) return;
    const now = performance.now();
    const dt = Math.min(64, now - this.lastFrame);
    this.lastFrame = now;
    if (!reducedMotion()) {
      this.time += dt / 1000;
      this.spin += dt * 0.000012;
    }
    if (this.alpha > 0.004) {
      this.step();
      this.alpha *= 0.993;
    }
    this.draw();
    this.raf = requestAnimationFrame(() => this.tick());
  }

  drawSky(ctx, w, h) {
    const bg = ctx.createRadialGradient(w / 2, h * 0.45, 0, w / 2, h * 0.45, Math.max(w, h) * 0.75);
    bg.addColorStop(0, "#14233b");
    bg.addColorStop(0.55, "#0b1525");
    bg.addColorStop(1, "#060b15");
    ctx.fillStyle = bg;
    ctx.fillRect(0, 0, w, h);

    for (const star of this.stars) {
      const x = (((star.x + this.view.x * star.depth) % w) + w) % w;
      const y = (((star.y + this.view.y * star.depth) % h) + h) % h;
      let alpha = Math.min(1, star.alpha * this.brightness);
      if (star.twinkle) alpha *= 0.65 + 0.35 * Math.sin(this.time * star.twinkle + star.phase);
      ctx.globalAlpha = alpha;
      ctx.fillStyle = star.color;
      ctx.fillRect(x, y, star.size, star.size);
    }
    ctx.globalAlpha = 1;
  }

  draw() {
    const ctx = this.ctx;
    const dpr = this.dpr;
    const w = this.width;
    const h = this.height;
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    ctx.globalCompositeOperation = "source-over";
    this.drawSky(ctx, w, h);

    ctx.translate(this.view.x, this.view.y);
    ctx.scale(this.view.k, this.view.k);
    const k = this.view.k;
    const query = this.query;
    const hoverId = this.hover ? this.hover.id : null;
    const neighbors = hoverId ? this.adjacency.get(hoverId) : null;
    const dim = query || hoverId ? 0.45 : 1;

    // Galactic core.
    ctx.globalCompositeOperation = "lighter";
    const coreR = this.galaxyRadius * 0.42;
    const core = ctx.createRadialGradient(0, 0, 0, 0, 0, coreR);
    core.addColorStop(0, `rgba(255,236,200,${0.34 * dim})`);
    core.addColorStop(0.25, `rgba(240,200,140,${0.12 * dim})`);
    core.addColorStop(1, "rgba(120,140,200,0)");
    ctx.fillStyle = core;
    ctx.beginPath();
    ctx.arc(0, 0, coreR, 0, Math.PI * 2);
    ctx.fill();

    // Spiral-arm dust, turning slowly.
    for (const mote of this.dust) {
      const a = mote.a + this.spin;
      ctx.fillStyle = `rgba(${mote.color},${mote.alpha * dim})`;
      const s = mote.size / Math.max(k, 0.5);
      ctx.fillRect(Math.cos(a) * mote.r, Math.sin(a) * mote.r, s, s);
    }

    // One nebula per constellation, centred on where its stars actually are.
    const centroids = new Map();
    for (const node of this.nodes) {
      const c = centroids.get(node.group) || { x: 0, y: 0, n: 0, spread: 0 };
      c.x += node.x;
      c.y += node.y;
      c.n++;
      centroids.set(node.group, c);
    }
    for (const node of this.nodes) {
      const c = centroids.get(node.group);
      c.spread = Math.max(c.spread, Math.hypot(node.x - c.x / c.n, node.y - c.y / c.n));
    }
    for (const [group, c] of centroids) {
      const cx = c.x / c.n;
      const cy = c.y / c.n;
      const radius = c.spread + 90;
      const [r, g, b] = hexToRgb(group.hue);
      const strength = (group.key === "" ? 0.07 : 0.13) * dim * (0.4 + 0.6 * this.brightness);
      for (const [ox, oy, f] of [[0, 0, 1], [radius * 0.35, -radius * 0.2, 0.65], [-radius * 0.3, radius * 0.25, 0.55]]) {
        const nr = radius * f;
        const neb = ctx.createRadialGradient(cx + ox, cy + oy, 0, cx + ox, cy + oy, nr);
        neb.addColorStop(0, `rgba(${r},${g},${b},${strength})`);
        neb.addColorStop(0.6, `rgba(${r},${g},${b},${strength * 0.35})`);
        neb.addColorStop(1, `rgba(${r},${g},${b},0)`);
        ctx.fillStyle = neb;
        ctx.beginPath();
        ctx.arc(cx + ox, cy + oy, nr, 0, Math.PI * 2);
        ctx.fill();
      }
    }
    ctx.globalCompositeOperation = "source-over";

    // Constellation lines.
    ctx.lineWidth = 1 / k;
    for (const link of this.links) {
      const { source, target } = link;
      // Lines inside a folder are its constellation, in its colour; lines
      // between folders stay faint so the sky does not become a web.
      const same = source.group === target.group;
      let alpha = same ? 0.26 : 0.07;
      let color = same ? hexToRgb(source.color).join(",") : "216,225,234";
      if (query) alpha = source.match && target.match ? 0.3 : 0.03;
      if (hoverId) {
        const touches = source.id === hoverId || target.id === hoverId;
        alpha = touches ? 0.75 : 0.04;
        if (touches) color = "224,195,106";
      }
      ctx.strokeStyle = `rgba(${color},${alpha})`;
      ctx.beginPath();
      ctx.moveTo(source.x, source.y);
      ctx.lineTo(target.x, target.y);
      ctx.stroke();
    }

    // Stars.
    ctx.globalCompositeOperation = "lighter";
    const labels = [];
    for (const node of this.nodes) {
      const isHover = node.id === hoverId;
      const isNeighbor = neighbors && neighbors.has(node.id);
      let alpha = 1;
      if (query && !node.match) alpha = 0.15;
      else if (hoverId && !isHover && !isNeighbor) alpha = 0.3;
      const twinkle = 0.88 + 0.12 * Math.sin(this.time * 1.7 + node.phase);
      ctx.globalAlpha = Math.min(1, alpha * twinkle * Math.min(1, this.brightness));
      const halo = (isHover ? node.r * 9 : node.r * 7) * Math.max(1, 0.9 / Math.sqrt(k)) * Math.sqrt(this.brightness);
      ctx.drawImage(starSprite(node.color), node.x - halo / 2, node.y - halo / 2, halo, halo);
      ctx.globalAlpha = 1;
      const minDegree = this.labelDegree ? this.labelDegree() : null;
      const showLabel =
        isHover ||
        isNeighbor ||
        (node.match && minDegree !== null && (node.degree >= minDegree || k > 1.35)) ||
        (node.match && minDegree === null &&
          (this.width < 620
            ? node.degree >= 6 || k > 1.6
            : node.degree >= 4 || k > 1.35 || this.nodes.length <= 120));
      if (showLabel && (!query || node.match)) labels.push({ node, isHover, alpha });
    }
    ctx.globalCompositeOperation = "source-over";

    if (this.hover) {
      const node = this.hover;
      ctx.strokeStyle = "rgba(224,195,106,0.9)";
      ctx.lineWidth = 1.2 / k;
      ctx.beginPath();
      ctx.arc(node.x, node.y, node.r * 1.9 + 4 / k, 0, Math.PI * 2);
      ctx.stroke();
    }

    labels.sort((a, b) => (b.isHover ? 1 : 0) - (a.isHover ? 1 : 0) || b.node.degree - a.node.degree);
    const limit = 70;
    ctx.font = `500 ${11.5 / k}px system-ui, -apple-system, "Segoe UI", sans-serif`;
    ctx.textBaseline = "middle";
    ctx.shadowColor = "rgba(4,8,16,0.9)";
    ctx.shadowBlur = 4;
    // Greedy placement: most connected first; try right, then left; a label
    // that would overlap one already drawn is skipped (hover and neighbours win).
    const lineH = 15 / k;
    // Stars count as occupied too, so a label never runs across another star.
    const taken = this.nodes.map((n) => {
      const pad = n.r * 1.4 + 2 / k;
      return { x: n.x - pad, y: n.y - pad, w: pad * 2, h: pad * 2 };
    });
    const overlaps = (box) =>
      taken.some((t) => box.x < t.x + t.w && box.x + box.w > t.x && box.y < t.y + t.h && box.y + box.h > t.y);
    const rightEdge = (this.width - this.view.x) / k - 6 / k;
    let drawn = 0;
    for (const { node, isHover, alpha } of labels) {
      if (drawn >= limit) break;
      const forced = isHover || (neighbors && neighbors.has(node.id));
      const label = node.title.length > 30 ? `${node.title.slice(0, 29)}…` : node.title;
      const labelWidth = ctx.measureText(label).width;
      const gap = node.r * 1.6 + 6 / k;
      const right = { x: node.x + gap, y: node.y - lineH / 2, w: labelWidth, h: lineH };
      const left = { x: node.x - gap - labelWidth, y: node.y - lineH / 2, w: labelWidth, h: lineH };
      let box = right.x + labelWidth > rightEdge ? left : right;
      if (overlaps(box)) box = box === right ? left : right;
      if (overlaps(box) && !forced) continue;
      taken.push(box);
      drawn++;
      ctx.globalAlpha = isHover ? 1 : 0.7 * alpha + 0.1;
      ctx.fillStyle = isHover ? "#fff6dc" : "#c9d5e2";
      ctx.fillText(label, box.x, node.y);
    }
    ctx.shadowBlur = 0;
    ctx.globalAlpha = 1;
  }

  destroy() {
    this.destroyed = true;
    if (this.raf) cancelAnimationFrame(this.raf);
    this.resizeObserver.disconnect();
    this.canvas.removeEventListener("pointerdown", this.onPointerDown);
    this.canvas.removeEventListener("pointermove", this.onPointerMove);
    this.canvas.removeEventListener("pointerup", this.onPointerUp);
    this.canvas.removeEventListener("pointercancel", this.onPointerUp);
    this.canvas.removeEventListener("pointerleave", this.onLeave);
    this.canvas.removeEventListener("wheel", this.onWheel);
    this.canvas.removeEventListener("dblclick", this.onDouble);
  }
}

function clampBrightness(value) {
  const n = Number(value);
  return Number.isFinite(n) ? Math.min(2, Math.max(0.3, n)) : 1;
}
