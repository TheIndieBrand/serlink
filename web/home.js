// Public landing page: a sample galaxy and the real origin in the agent snippet.
import { GraphView } from "./graph.js";

// A made-up brain. Folders become constellations, links become lines.
const SAMPLE = {
  "": ["Inicio"],
  Diario: ["2026-12-10", "2026-12-12", "2026-12-13", "2026-12-15", "2026-12-16"],
  Ideas: ["Bot de música", "Juego de cartas", "Mapa de recuerdos", "Plantilla semanal", "Agentes que se hablan"],
  Proyectos: ["DisChord", "Web personal", "SerLink", "Huerto en el balcón", "LoginServer"],
  Personas: ["Lucía", "Marcos", "Ana", "Comunidad IA"],
  Referencias: ["Bots de audio", "Zettelkasten", "MCP", "Building a Second Brain"],
  Sistema: ["Protocolo IA", "Convenciones"],
};

const LINKS = [
  ["Inicio", "Protocolo IA"], ["Inicio", "Convenciones"], ["Inicio", "SerLink"], ["Inicio", "2026-12-16"],
  ["Protocolo IA", "Convenciones"], ["Protocolo IA", "MCP"],
  ["2026-12-10", "Juego de cartas"], ["2026-12-12", "Marcos"], ["2026-12-13", "Web personal"],
  ["2026-12-15", "Bot de música"], ["2026-12-15", "Lucía"], ["2026-12-16", "Huerto en el balcón"],
  ["2026-12-12", "2026-12-13"], ["2026-12-15", "2026-12-16"], ["2026-12-10", "2026-12-12"],
  ["Bot de música", "DisChord"], ["Bot de música", "Bots de audio"], ["Bot de música", "Lucía"],
  ["Juego de cartas", "Ana"], ["Juego de cartas", "Comunidad IA"], ["Mapa de recuerdos", "Ana"],
  ["Mapa de recuerdos", "Web personal"], ["Plantilla semanal", "Zettelkasten"], ["Plantilla semanal", "2026-12-16"],
  ["Agentes que se hablan", "MCP"], ["Agentes que se hablan", "Comunidad IA"], ["Agentes que se hablan", "SerLink"],
  ["SerLink", "MCP"], ["SerLink", "LoginServer"], ["SerLink", "Building a Second Brain"], ["SerLink", "Zettelkasten"],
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
  setupTabs(root);
  setupCopy(root);

  const stage = root.querySelector(".galaxy-stage");
  const canvas = stage?.querySelector("canvas");
  if (!canvas) return;
  // The title sits on the galaxy: beside the stars on wide screens, above on narrow ones.
  const title = stage.querySelector("h1");
  const narrow = () => canvas.clientWidth <= 820;
  const start = () => {
    if (galaxy) return;
    galaxy = new GraphView(canvas, stage.querySelector(".graph-tooltip"), sampleGraph(), {
      onOpen: () => {},
      wheelZoom: false,
      insetLeft: () => (narrow() ? 0 : title.offsetLeft + title.offsetWidth + 40),
      insetTop: () => (narrow() ? title.offsetTop + title.offsetHeight : 0),
      // Phones: fill the plate and name the busiest stars; desktop names them all.
      fitPad: () => (canvas.clientWidth < 620 ? 34 : Math.min(120, canvas.clientHeight * 0.16)),
      labelDegree: () => (canvas.clientWidth < 620 ? 4 : 0),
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

// "Dáselo a tu agente": two ways, as tabs (arrow keys move between them).
function setupTabs(root) {
  const tabs = [...root.querySelectorAll('.agent-tablist [role="tab"]')];
  const select = (tab, focus) => {
    for (const other of tabs) {
      const on = other === tab;
      other.setAttribute("aria-selected", String(on));
      other.tabIndex = on ? 0 : -1;
      root.querySelector(`#${other.getAttribute("aria-controls")}`).hidden = !on;
    }
    if (focus) tab.focus();
  };
  tabs.forEach((tab, i) => {
    tab.addEventListener("click", () => select(tab, false));
    tab.addEventListener("keydown", (event) => {
      const step = { ArrowRight: 1, ArrowLeft: -1 }[event.key];
      if (event.key === "Home") select(tabs[0], true);
      else if (event.key === "End") select(tabs[tabs.length - 1], true);
      else if (step) select(tabs[(i + step + tabs.length) % tabs.length], true);
      else return;
      event.preventDefault();
    });
  });
}

function setupCopy(root) {
  for (const button of root.querySelectorAll("[data-copy]")) {
    button.addEventListener("click", async () => {
      const code = button.parentElement.querySelector("code");
      try {
        await navigator.clipboard.writeText(code.textContent);
        button.textContent = "Copiado";
        button.classList.add("done");
      } catch {
        button.textContent = "No se pudo copiar";
      }
      setTimeout(() => {
        button.textContent = "Copiar";
        button.classList.remove("done");
      }, 1800);
    });
  }
}
