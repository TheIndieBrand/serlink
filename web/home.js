// Public landing page: a sample galaxy and the real origin in the agent snippet.
import { GraphView } from "./graph.js";

// A made-up brain. Folders become constellations, links become lines.
const SAMPLE = {
  "": ["Inicio"],
  Diario: ["2026-12-10", "2026-12-12", "2026-12-13", "2026-12-15", "2026-12-16"],
  Ideas: ["Bot de música", "Juego de cartas", "Mapa de recuerdos", "Plantilla semanal", "Agentes que se hablan"],
  Proyectos: ["DisChord", "Web personal", "Serlink", "Huerto en el balcón", "LoginServer"],
  Personas: ["Lucía", "Marcos", "Ana", "Comunidad IA"],
  Referencias: ["Bots de audio", "Zettelkasten", "MCP", "Building a Second Brain"],
  Sistema: ["Protocolo IA", "Convenciones"],
};

const LINKS = [
  ["Inicio", "Protocolo IA"], ["Inicio", "Convenciones"], ["Inicio", "Serlink"], ["Inicio", "2026-12-16"],
  ["Protocolo IA", "Convenciones"], ["Protocolo IA", "MCP"],
  ["2026-12-10", "Juego de cartas"], ["2026-12-12", "Marcos"], ["2026-12-13", "Web personal"],
  ["2026-12-15", "Bot de música"], ["2026-12-15", "Lucía"], ["2026-12-16", "Huerto en el balcón"],
  ["2026-12-12", "2026-12-13"], ["2026-12-15", "2026-12-16"], ["2026-12-10", "2026-12-12"],
  ["Bot de música", "DisChord"], ["Bot de música", "Bots de audio"], ["Bot de música", "Lucía"],
  ["Juego de cartas", "Ana"], ["Juego de cartas", "Comunidad IA"], ["Mapa de recuerdos", "Ana"],
  ["Mapa de recuerdos", "Web personal"], ["Plantilla semanal", "Zettelkasten"], ["Plantilla semanal", "2026-12-16"],
  ["Agentes que se hablan", "MCP"], ["Agentes que se hablan", "Comunidad IA"], ["Agentes que se hablan", "Serlink"],
  ["Serlink", "MCP"], ["Serlink", "LoginServer"], ["Serlink", "Building a Second Brain"], ["Serlink", "Zettelkasten"],
  ["DisChord", "LoginServer"], ["DisChord", "Comunidad IA"], ["Web personal", "Marcos"],
  ["Zettelkasten", "Building a Second Brain"], ["Comunidad IA", "Marcos"], ["Comunidad IA", "Lucía"],
];

function sampleGraph() {
  const nodes = [];
  for (const [folder, titles] of Object.entries(SAMPLE)) {
    for (const title of titles) {
      nodes.push({ id: folder ? `${folder}/${title}.md` : `${title}.md`, title, folder, degree: 0 });
    }
  }
  const byTitle = new Map(nodes.map((node) => [node.title, node]));
  const links = LINKS.map(([a, b]) => {
    byTitle.get(a).degree++;
    byTitle.get(b).degree++;
    return { source: byTitle.get(a).id, target: byTitle.get(b).id };
  });
  return { nodes, links };
}

let galaxy = null;
let mounted = false;

export function mountHome(root) {
  for (const node of root.querySelectorAll("[data-origin]")) node.textContent = location.origin;
  if (mounted) return;
  mounted = true;
  annotate(root);

  const stage = root.querySelector(".galaxy-stage");
  const canvas = stage?.querySelector("canvas");
  if (!canvas) return;
  const start = () => {
    if (galaxy) return;
    galaxy = new GraphView(canvas, stage.querySelector(".graph-tooltip"), sampleGraph(), {
      onOpen: () => {},
      wheelZoom: false,
      // Phones: fill the plate and name the busiest stars; desktop names them all.
      fitPad: () => (canvas.clientWidth < 620 ? 34 : Math.min(120, canvas.clientHeight * 0.16)),
      labelDegree: () => (canvas.clientWidth < 620 ? 4 : 0),
      insetLeft: () => {
        const copy = stage.querySelector(".galaxy-copy");
        if (!copy || getComputedStyle(copy).position !== "absolute") return 0;
        return copy.getBoundingClientRect().right - stage.getBoundingClientRect().left;
      },
    });
    const legend = stage.querySelector(".galaxy-legend");
    legend.replaceChildren(
      ...galaxy.constellations.map((item) => {
        const li = document.createElement("li");
        li.style.setProperty("--hue", item.hue);
        li.innerHTML = `<span class="star small" aria-hidden="true"></span><span class="c-name"></span><span class="c-n"></span>`;
        li.querySelector(".c-name").textContent = item.name;
        li.querySelector(".c-n").textContent = item.count;
        return li;
      })
    );
    stage.querySelectorAll("[data-zoom]").forEach((button) => {
      button.addEventListener("click", () => {
        if (button.dataset.zoom === "in") galaxy.zoomBy(1.25);
        else if (button.dataset.zoom === "out") galaxy.zoomBy(0.8);
        else galaxy.fit();
      });
    });
  };
  // The galaxy only starts when it is about to be seen.
  if ("IntersectionObserver" in window) {
    const observer = new IntersectionObserver((entries) => {
      if (entries.some((entry) => entry.isIntersecting)) {
        observer.disconnect();
        start();
      }
    }, { rootMargin: "200px" });
    observer.observe(stage);
  } else {
    start();
  }
}

// Dashed leaders from each callout chip to the thing it explains.
function annotate(root) {
  const app = root.querySelector(".demo-app");
  const svg = app?.querySelector(".demo-leaders");
  if (!app || !svg) return;
  const ns = "http://www.w3.org/2000/svg";
  const draw = () => {
    svg.replaceChildren();
    const base = app.getBoundingClientRect();
    // Dock chips beside a short line of the note so they never sit on text.
    for (const chip of app.querySelectorAll(".demo-call")) {
      const dock = app.querySelector(`[data-dock="${chip.dataset.call}"]`);
      if (!dock || chip.offsetParent === null) continue;
      const d = dock.getBoundingClientRect();
      chip.style.top = `${Math.round(d.top - base.top + d.height / 2 - chip.offsetHeight / 2)}px`;
    }
    for (const chip of app.querySelectorAll(".demo-call")) {
      const target = app.querySelector(`[data-target="${chip.dataset.call}"]`);
      if (!target || chip.offsetParent === null) continue;
      const c = chip.getBoundingClientRect();
      // A wrapped phrase points at the end of its last line.
      const lines = target.getClientRects();
      const t = target.dataset.anchor === "right" && lines.length ? lines[lines.length - 1] : target.getBoundingClientRect();
      if (!t.width && !t.height) continue;
      const tx = (target.dataset.anchor === "right" ? t.right + 9 : t.left + t.width / 2) - base.left;
      const ty = (target.dataset.anchor === "top" ? t.top - 7 : t.top + t.height / 2) - base.top;
      // Leave the chip from the side that faces the target.
      const cx = c.left + c.width / 2 - base.left;
      const cy = c.top + c.height / 2 - base.top;
      let sx = cx;
      let sy = cy;
      if (Math.abs(ty - cy) > c.height / 2 + 6) sy = ty < cy ? c.top - base.top : c.bottom - base.top;
      else sx = tx < cx ? c.left - base.left : c.right - base.left;
      const line = document.createElementNS(ns, "line");
      line.setAttribute("x1", sx);
      line.setAttribute("y1", sy);
      line.setAttribute("x2", tx);
      line.setAttribute("y2", ty);
      const ring = document.createElementNS(ns, "circle");
      ring.setAttribute("class", "ring");
      ring.setAttribute("cx", tx);
      ring.setAttribute("cy", ty);
      ring.setAttribute("r", 7);
      const dot = document.createElementNS(ns, "circle");
      dot.setAttribute("class", "dot");
      dot.setAttribute("cx", tx);
      dot.setAttribute("cy", ty);
      dot.setAttribute("r", 2.5);
      svg.append(line, ring, dot);
    }
  };
  draw();
  document.fonts?.ready.then(draw);
  if ("ResizeObserver" in window) new ResizeObserver(draw).observe(app);
}
