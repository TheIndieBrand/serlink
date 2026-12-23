import { GraphView } from "./graph.js";
import { assignHues, hueFor, paintSky, topFolder } from "./atlas.js";
import { CONNECT, handleConnect } from "./connect.js";
import { BRAIN, brainUrl, handleInvite, loadSpaces, ownBrain, renderBridges, scoped, setupSpaces } from "./spaces.js";

paintSky();

const $ = (selector, root = document) => root.querySelector(selector);
const $$ = (selector, root = document) => [...root.querySelectorAll(selector)];

function stored(key, fallback = "") {
  try {
    return localStorage.getItem(key) ?? fallback;
  } catch {
    return fallback;
  }
}

function lastKey() {
  const brain = new URLSearchParams(location.search).get("brain");
  return brain && brain !== "main" ? `serlink:last:${brain}` : "serlink:last";
}

function storedCollapsed() {
  try {
    const value = JSON.parse(stored("serlink:collapsed", "[]"));
    return new Set(Array.isArray(value) ? value.filter((item) => typeof item === "string") : []);
  } catch {
    // Corrupt localStorage must never prevent the app from booting.
    return new Set();
  }
}

const state = {
  me: null,
  notes: [],
  tags: [],
  stats: null,
  current: null,
  mode: "note",
  viewMode: stored("serlink:view", "split"),
  dirty: false,
  saving: false,
  savedAt: 0,
  lastNote: stored(lastKey()),
  /** What is open: from /api/space. */
  space: null,
  /** Visiting a public share without an account. */
  guest: false,
  inspectorOpen: stored("serlink:inspector", "1") !== "0",
  collapsed: storedCollapsed(),
};

const el = {};
let routeToken = 0;
let saveTimer = null;
let renderTimer = null;
let searchTimer = null;
let searchSeq = 0;
let savePromise = null;
let graphView = null;
let suggestState = { items: [], index: 0, start: 0 };
let paletteState = { items: [], index: 0 };
let searchState = { items: [], index: 0 };
let modalClose = null;

class ApiError extends Error {
  constructor(message, status) {
    super(message);
    this.status = status;
  }
}

function escapeHtml(value) {
  return String(value ?? "")
    .replaceAll("&", "&amp;")
    .replaceAll("<", "&lt;")
    .replaceAll(">", "&gt;")
    .replaceAll('"', "&quot;")
    .replaceAll("'", "&#39;");
}

function escapeRegex(value) {
  return value.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
}

function highlight(text, query) {
  const escaped = escapeHtml(text);
  const tokens = (query || "")
    .toLowerCase()
    .split(/\s+/)
    .filter((token) => token.length > 1);
  if (!tokens.length) return escaped;
  const re = new RegExp(`(${tokens.map(escapeRegex).join("|")})`, "gi");
  return escaped.replace(re, "<mark>$1</mark>");
}

function encodePath(path) {
  return path.split("/").map(encodeURIComponent).join("/");
}

function decodePath(value) {
  try {
    return decodeURIComponent(value);
  } catch {
    return value;
  }
}

function baseName(path) {
  return path.split("/").pop() || path;
}

function titleFromPath(path) {
  return baseName(path).replace(/\.md$/i, "");
}

function countWords(text) {
  const trimmed = text.trim();
  if (!trimmed) return 0;
  return trimmed.split(/\s+/).length;
}

function formatDate(seconds) {
  if (!seconds) return "—";
  const date = new Date(seconds * 1000);
  return new Intl.DateTimeFormat("es", {
    day: "2-digit",
    month: "short",
    year: "numeric",
  }).format(date);
}

function relativeTime(seconds) {
  if (!seconds) return "—";
  const diff = Math.max(0, Date.now() / 1000 - seconds);
  if (diff < 60) return "ahora";
  if (diff < 3600) return `hace ${Math.floor(diff / 60)} min`;
  if (diff < 86400) return `hace ${Math.floor(diff / 3600)} h`;
  if (diff < 86400 * 7) return `hace ${Math.floor(diff / 86400)} d`;
  return formatDate(seconds);
}

function formatSize(bytes) {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
}

async function api(path, options = {}) {
  const { method = "GET", body, signal } = options;
  const headers = {};
  if (body !== undefined) headers["Content-Type"] = "application/json";
  const response = await fetch(scoped(path), {
    method,
    headers,
    body: body === undefined ? undefined : JSON.stringify(body),
    credentials: "same-origin",
    signal,
  });
  const raw = await response.text();
  let data = null;
  if (raw) {
    try {
      data = JSON.parse(raw);
    } catch {
      data = null;
    }
  }
  if (response.status === 401 && path !== "/api/me") {
    if (!state.guest) showLogin();
    throw new ApiError(data?.error || "sesión caducada", 401);
  }
  if (!response.ok) {
    throw new ApiError(data?.error || `Error ${response.status}`, response.status);
  }
  return data;
}

function toast(message, kind = "info", timeout = 3800) {
  const node = document.createElement("div");
  node.className = `toast ${kind}`;
  node.textContent = message;
  el.toastRoot.appendChild(node);
  setTimeout(() => {
    node.classList.add("leaving");
    setTimeout(() => node.remove(), 220);
  }, timeout);
}

/* ------------------------------------------------------------------ */
/* Boot                                                                 */
/* ------------------------------------------------------------------ */
async function init() {
  try {
    cacheElements();
    bindEvents();
    setViewMode(state.viewMode, { silent: true });
    if (window.innerWidth <= 1180) state.inspectorOpen = false;
    applyLayout();
    await checkAuth();
  } catch (error) {
    console.error("SerLink no pudo arrancar", error);
    showBootError();
  }
}

/// Last resort: never leave the user staring at "abriendo el cerebro…".
function showBootError() {
  const text = $("#loading-text");
  if (text) text.textContent = "no se pudo abrir el cerebro";
  const hint = $("#loading-hint");
  if (hint) {
    hint.classList.add("visible");
    hint.innerHTML =
      'La interfaz no cargó bien. <a href="/">Recargar</a>';
  }
}

function cacheElements() {
  el.loading = $("#app-loading");
  el.login = $("#login");
  el.loginDiscord = $("#login-discord");
  el.loginError = $("#login-error");
  el.userChip = $("#user-chip");
  el.userAvatar = $("#user-avatar");
  el.userName = $("#user-name");
  el.userPlus = $("#user-plus");
  el.storage = $("#storage");
  el.storageBar = $("#storage-bar");
  el.storageText = $("#storage-text");
  el.storageBtn = $("#storage-btn");
  el.storagePop = $("#storage-pop");
  el.btnPlus = $("#btn-plus");
  el.planModal = $("#plan-modal");
  el.tokensModal = $("#tokens-modal");
  el.tokenForm = $("#token-form");
  el.tokenName = $("#token-name");
  el.tokenReveal = $("#token-reveal");
  el.tokenValue = $("#token-value");
  el.tokenList = $("#token-list");
  el.shell = $("#shell");
  el.sidebar = $("#sidebar");
  el.sidebarScrim = $("#sidebar-scrim");
  el.inspectorScrim = $("#inspector-scrim");
  el.tree = $("#tree");
  el.notesCount = $("#notes-count");
  el.search = $("#search");
  el.searchResults = $("#search-results");
  el.crumbs = $("#crumbs");
  el.actions = $(".actions");
  el.editorWrap = $("#editor-wrap");
  el.editorSplit = $("#editor-split");
  el.editor = $("#editor");
  el.preview = $("#preview");
  el.custom = $("#custom");
  el.statusPath = $("#status-path");
  el.statusInfo = $("#status-info");
  el.statusSave = $("#status-save");
  el.inspector = $("#inspector");
  el.backlinks = $("#backlinks");
  el.backlinksCount = $("#backlinks-count");
  el.outlinks = $("#outlinks");
  el.outlinksCount = $("#outlinks-count");
  el.noteTags = $("#note-tags");
  el.noteMeta = $("#note-meta");
  el.palette = $("#palette");
  el.paletteInput = $("#palette-input");
  el.paletteList = $("#palette-list");
  el.suggest = $("#wiki-suggest");
  el.modalRoot = $("#modal-root");
  el.toastRoot = $("#toast-root");
  el.dailyBtn = $("#btn-daily");
}

async function checkAuth() {
  const controller = new AbortController();
  const timer = setTimeout(() => controller.abort(), 20000);
  try {
    const response = await fetch("/api/me", {
      credentials: "same-origin",
      signal: controller.signal,
    });
    if (response.status === 401) {
      const data = await response.json().catch(() => ({}));
      if (data.login_url) setLoginLinks(data.login_url);
      if (BRAIN.startsWith("s")) {
        state.guest = true;
        state.me = { authenticated: false, login_url: data.login_url };
        await enterApp();
        return;
      }
      showLogin();
      el.loading.classList.add("hidden");
      return;
    }
    if (response.status === 503) {
      const data = await response.json().catch(() => ({}));
      throw new Error(data.error || "el servicio de login no responde");
    }
    if (!response.ok) throw new Error(`Error ${response.status}`);
    state.me = await response.json();
    if (!state.me.authenticated) {
      if (state.me.login_url) setLoginLinks(state.me.login_url);
      showLogin();
      el.loading.classList.add("hidden");
      return;
    }
    await enterApp();
  } catch (error) {
    const message =
      error.name === "AbortError"
        ? "el servidor no responde; recarga la página"
        : error.message;
    el.loading.classList.add("hidden");
    toast(`No se pudo conectar: ${message}`, "error", 6000);
  } finally {
    clearTimeout(timer);
  }
}

function setLoginLinks(loginUrl) {
  const href = loginHref(loginUrl);
  $$("[data-login]").forEach((link) => { link.href = href; });
}

function loginHref(loginUrl) {
  // Come back to the same brain or invitation after signing in.
  const redirect = `${location.origin}/${location.search}`;
  return `${loginUrl}?redirect=${encodeURIComponent(redirect)}`;
}

async function enterApp() {
  el.login.classList.add("hidden");
  el.loading.classList.add("hidden");
  el.shell.classList.remove("hidden");
  const user = state.me?.user;
  if (user) {
    el.userName.textContent = user.name || "cuenta";
    el.userChip.title = `Sesión de ${user.name || user.id}`;
    if (user.avatar_url) {
      el.userAvatar.src = user.avatar_url;
      el.userAvatar.hidden = false;
    } else {
      el.userAvatar.hidden = true;
    }
  }
  document.title = `${user?.name || "SerLink"} · tu cerebro`;
  try {
    state.space = await api("/api/space");
  } catch (error) {
    if (state.guest) {
      showLogin();
      toast("Esto ya no está publicado o el enlace no es correcto", "error", 7000);
      return;
    }
    if (BRAIN !== "main") {
      toast(`${error.message}. Te llevo a tu cerebro.`, "error", 5000);
      setTimeout(() => (location.href = "/"), 1600);
      return;
    }
    state.space = { ref: "main", name: "Principal", role: "owner", writable: true, kind: "brain", brain: "main" };
  }
  applyAccess();
  await Promise.all([refreshSidebar(), loadSpaces()]);
  await route();
  if (!state.guest && !(await handleConnect({ api, el, escapeHtml, closeModal, toast }))) await handleInvite();
}

/** Read-only places (a share you can only read, a public page, an extra brain
 *  without Plus) hide what would change notes. */
function applyAccess() {
  const space = state.space || {};
  const readonly = !space.writable;
  state.readonly = readonly;
  document.body.classList.toggle("readonly", readonly);
  document.body.classList.toggle("guest", state.guest);
  document.body.classList.toggle("in-share", space.kind !== "brain" || space.role !== "owner");
  document.body.classList.toggle("single-note", space.kind === "note");
  el.editor.readOnly = readonly;
  $("#btn-share").hidden = !ownBrain();
  if (state.guest) {
    el.userName.textContent = "Entrar";
    el.userChip.title = "";
    $("#guest-login").href = loginHref(state.me?.login_url || "");
    document.title = `${space.name} · SerLink`;
  }
  setViewMode(state.viewMode, { silent: true });
}

function blockedWrite() {
  if (!state.readonly) return false;
  toast(state.guest ? "Esto es de solo lectura" : "Aquí solo puedes leer", "info");
  return true;
}

function showLogin() {
  el.shell.classList.add("hidden");
  el.loading.classList.add("hidden");
  el.login.classList.remove("hidden");
  document.title = "SerLink · tu segundo cerebro, y el de tu IA";
  if (CONNECT) toast("Inicia sesión para decidir si das acceso", "info", 12000);
  import("./home.js").then((home) => home.mountHome(el.login)).catch(() => {});
}

/* ------------------------------------------------------------------ */
/* Sidebar                                                              */
/* ------------------------------------------------------------------ */
function formatStorage(bytes) {
  const units = [[1024 ** 3, "GB"], [1024 ** 2, "MB"], [1024, "KB"]];
  const [size, unit] = units.find(([min]) => bytes >= min) || [1, "B"];
  const value = bytes / size;
  return `${value.toLocaleString("es", { maximumFractionDigits: value < 10 ? 1 : 0 })} ${unit}`;
}

// Storage bar, Plus label and the ways into the plan panel.
function renderStorage() {
  const { used_bytes: used = 0, limit_bytes: limit = 0, plus, subscribe_url: url } = state.stats || {};
  el.userPlus.hidden = !plus;
  el.btnPlus.hidden = !url;
  $("#plus-row-size").textContent = url ? `${formatStorage(state.stats.plus_limit_bytes)} de espacio` : "";
  el.storage.hidden = !limit || !ownBrain();
  if (!limit || !ownBrain()) return;
  const percent = Math.min(100, (used / limit) * 100);
  el.storageBar.firstElementChild.style.width = `${used ? Math.max(2, percent) : 0}%`;
  el.storageText.textContent = `${formatStorage(used)} de ${formatStorage(limit)}`;
  el.storage.classList.toggle("high", percent >= 80 && percent < 98);
  el.storage.classList.toggle("full", percent >= 98);
}

// What takes up the space: one entry per top folder, plus files that are not notes.
function storageGroups() {
  const folders = new Map();
  let inNotes = 0;
  state.notes.forEach((note) => {
    const top = topFolder(note.path);
    folders.set(top, (folders.get(top) || 0) + note.size);
    inNotes += note.size;
  });
  const groups = [...folders]
    .map(([folder, size]) => ({
      name: folder || "Sin carpeta",
      hash: folder ? `#/folder/${encodePath(folder)}` : "",
      hue: hueFor(folder),
      size,
    }))
    .sort((a, b) => b.size - a.size);
  if (groups.length > 6) {
    const rest = groups.splice(5);
    groups.push({ name: `Otras ${rest.length} carpetas`, size: rest.reduce((sum, g) => sum + g.size, 0) });
  }
  const other = (state.stats?.used_bytes || 0) - inNotes;
  if (other > 0) groups.push({ name: "Adjuntos y otros archivos", size: other });
  return groups.sort((a, b) => b.size - a.size);
}

function storageItem({ name, hash, hue, size }, dot = true) {
  const row = document.createElement(hash ? "a" : "div");
  row.className = "storage-item";
  if (hash) row.href = hash;
  if (hue) row.style.setProperty("--hue", hue);
  if (dot) row.append(document.createElement("i"));
  const label = document.createElement("span");
  label.textContent = name;
  label.title = name;
  const amount = document.createElement("b");
  amount.textContent = formatStorage(size);
  row.append(label, amount);
  return row;
}

function renderStoragePop() {
  const { used_bytes: used = 0, limit_bytes: limit = 0, subscribe_url: url } = state.stats || {};
  const text = (tag, className, content) => {
    const node = document.createElement(tag);
    node.className = className;
    node.textContent = content;
    return node;
  };
  const groups = storageGroups();
  const split = text("div", "storage-split", "");
  split.setAttribute("aria-hidden", "true");
  groups.forEach((group) => {
    const part = document.createElement("span");
    part.style.flexGrow = group.size;
    if (group.hue) part.style.setProperty("--hue", group.hue);
    split.append(part);
  });
  const nodes = [
    text("p", "storage-total", `${formatStorage(used)} usados de ${formatStorage(limit)}`),
    text("p", "storage-left", used < limit ? `Te quedan ${formatStorage(limit - used)}` : "No te queda espacio"),
  ];
  if (groups.length) nodes.push(split, ...groups.map((group) => storageItem(group)));
  const largest = [...state.notes].sort((a, b) => b.size - a.size).slice(0, 3);
  if (largest.length) {
    nodes.push(text("h3", "", "Notas más grandes"));
    largest.forEach((note) => {
      nodes.push(storageItem({ name: note.title, hash: `#/note/${encodePath(note.path)}`, size: note.size }, false));
    });
  }
  if (url) {
    const button = text("button", "btn primary", "Hazte Plus");
    button.type = "button";
    button.addEventListener("click", () => { toggleStorage(false); openPlan(); });
    nodes.push(button);
  }
  el.storagePop.replaceChildren(...nodes);
}

// Open on hover; a click keeps it open until clicking elsewhere or Escape.
let storagePinned = false;
let storageTimer = null;

function toggleStorage(open, pinned = false) {
  clearTimeout(storageTimer);
  storagePinned = open && pinned;
  if (open && el.storagePop.hidden) renderStoragePop();
  el.storagePop.hidden = !open;
  el.storageBtn.setAttribute("aria-expanded", String(open));
}

function setupStorage() {
  el.storageBtn.addEventListener("click", () => {
    const close = storagePinned;
    toggleStorage(!close, !close);
  });
  el.storage.addEventListener("pointerenter", (event) => {
    if (event.pointerType !== "mouse") return;
    clearTimeout(storageTimer);
    if (el.storagePop.hidden) storageTimer = setTimeout(() => toggleStorage(true), 120);
  });
  el.storage.addEventListener("pointerleave", (event) => {
    if (event.pointerType !== "mouse" || storagePinned) return;
    clearTimeout(storageTimer);
    storageTimer = setTimeout(() => toggleStorage(false), 220);
  });
  document.addEventListener("pointerdown", (event) => {
    if (!el.storagePop.hidden && !el.storage.contains(event.target)) toggleStorage(false);
  });
  el.storagePop.addEventListener("click", (event) => {
    if (event.target.closest("a")) toggleStorage(false);
  });
}

/* Plan panel: what Plus gives and the way to the payment page. */
const PROFILE_URL = "https://theindiebrand.es/perfil/";
let planOpener = null;
let planChecks = 0;
let planTimer = null;

function renderPlan() {
  const { plus, subscribe_url: url, free_limit_bytes: free, plus_limit_bytes: max } = state.stats || {};
  const size = (bytes) => (bytes ? formatStorage(bytes) : "Sin límite");
  el.planModal.firstElementChild.classList.toggle("has-plus", Boolean(plus));
  $("#plan-title").textContent = plus ? "Tienes Plus" : "Hazte Plus";
  $("#plan-lead").textContent = plus
    ? "Gracias por apoyar SerLink."
    : "Más espacio, más cerebros y gente con quien compartirlos.";
  $("#plan-free").textContent = size(free);
  $("#plan-plus").textContent = size(max);
  $("#plan-facts").hidden = Boolean(plus);
  $("#plan-wait").hidden = Boolean(plus) || !planChecks;
  $("#btn-plan-cancel").textContent = plus ? "Cerrar" : "Ahora no";
  const link = $("#plan-go");
  link.textContent = plus ? "Gestionar suscripción" : "Ir a pagar";
  link.href = plus ? PROFILE_URL : url || PROFILE_URL;
}

function openPlan() {
  planOpener = document.activeElement;
  renderPlan();
  closeSidebar();
  el.planModal.classList.remove("hidden");
  $("#plan-go").focus();
}

function closePlan() {
  el.planModal.classList.add("hidden");
  if (planOpener?.isConnected && planOpener.offsetParent) planOpener.focus();
}

// The server trusts a "no" for a minute, so keep asking for a while after paying.
async function checkPlan() {
  clearTimeout(planTimer);
  if (!planChecks || document.hidden) return;
  await refreshSidebar();
  if (state.stats?.plus) {
    planChecks = 0;
    renderPlan();
    toast("Ya tienes Plus", "ok");
    return;
  }
  planChecks -= 1;
  if (planChecks) planTimer = setTimeout(checkPlan, 20000);
  else renderPlan();
}

function setupPlan() {
  el.btnPlus.addEventListener("click", openPlan);
  el.userPlus.addEventListener("click", openPlan);
  $("#btn-plan-close").addEventListener("click", closePlan);
  $("#btn-plan-cancel").addEventListener("click", closePlan);
  el.planModal.addEventListener("click", (event) => {
    if (event.target === el.planModal) closePlan();
  });
  $("#plan-go").addEventListener("click", () => {
    if (state.stats?.plus) return;
    planChecks = 15;
    renderPlan();
  });
  document.addEventListener("visibilitychange", checkPlan);
}

async function refreshSidebar() {
  try {
    const [list, tags, stats] = await Promise.all([
      api("/api/list"),
      api("/api/tags"),
      api("/api/stats"),
    ]);
    state.notes = list.notes || [];
    // Same folder -> colour mapping as the graph, so tree and sky agree.
    assignHues([...new Set(state.notes.map((note) => topFolder(note.path)))]);
    state.tags = tags.tags || [];
    state.stats = stats;
    renderStorage();
    renderTree();
    el.notesCount.textContent = state.notes.length;
  } catch (error) {
    if (error.status !== 401) toast(`No se pudo cargar el índice: ${error.message}`, "error");
  }
}

function buildTree(notes) {
  const root = { folders: new Map(), notes: [] };
  for (const note of notes) {
    const parts = note.path.split("/");
    parts.pop();
    let node = root;
    for (const part of parts) {
      if (!node.folders.has(part)) node.folders.set(part, { folders: new Map(), notes: [] });
      node = node.folders.get(part);
    }
    node.notes.push(note);
  }
  return root;
}

function renderTree() {
  const tree = buildTree(state.notes);
  const fragment = document.createDocumentFragment();
  renderTreeLevel(tree, "", fragment);
  el.tree.replaceChildren(fragment);
}

function renderTreeLevel(node, prefix, parent) {
  const folders = [...node.folders.entries()].sort((a, b) => a[0].localeCompare(b[0], "es"));
  for (const [name, child] of folders) {
    const full = prefix ? `${prefix}/${name}` : name;
    const collapsed = state.collapsed.has(full);
    const row = document.createElement("button");
    row.className = `tree-row folder${collapsed ? " collapsed" : ""}`;
    row.dataset.folder = full;
    row.title = full;
    row.innerHTML = `<svg class="tree-icon chev"><use href="#i-chevron"></use></svg><span class="star" aria-hidden="true"></span><span class="tree-label"></span>`;
    row.style.setProperty("--hue", hueFor(full));
    row.querySelector(".tree-label").textContent = name;
    parent.appendChild(row);
    const children = document.createElement("div");
    children.className = "tree-children";
    children.hidden = collapsed;
    parent.appendChild(children);
    if (!collapsed) renderTreeLevel(child, full, children);
  }
  node.notes
    .sort((a, b) => a.title.localeCompare(b.title, "es"))
    .forEach((note) => {
      const row = document.createElement("button");
      row.className = "tree-row note";
      if (state.current?.note.path === note.path) row.classList.add("active");
      row.dataset.path = note.path;
      row.title = note.path;
      row.innerHTML = `<span class="star small" aria-hidden="true"></span><span class="tree-label"></span>`;
      row.style.setProperty("--hue", hueFor(prefix));
      row.querySelector(".tree-label").textContent = note.title;
      parent.appendChild(row);
    });
}

function markActiveNote() {
  const onNote = location.hash.startsWith("#/note/");
  $$("[data-nav]").forEach((button) => {
    const nav = button.dataset.nav;
    const active = location.hash === `#/${nav}` || (nav === "tags" && location.hash.startsWith("#/tag/"));
    button.classList.toggle("active", active);
  });
  $$(".tree-row.note", el.tree).forEach((row) => {
    row.classList.toggle("active", onNote && row.dataset.path === state.current?.note.path);
  });
}

/* ------------------------------------------------------------------ */
/* Note loading and editing                                             */
/* ------------------------------------------------------------------ */
async function openNote(path, options = {}) {
  try {
    const data = await api(`/api/notes/${encodePath(path)}`);
    state.current = data;
    state.mode = "note";
    state.dirty = false;
    state.savedAt = Number(data.note.mtime) || 0;
    state.lastNote = data.note.path;
    localStorage.setItem(lastKey(), data.note.path);
    destroyGraph();
    el.custom.classList.add("hidden");
    el.custom.replaceChildren();
    el.editorWrap.classList.remove("hidden");
    const draft = unsaved.get(data.note.path);
    el.editor.value = draft ?? data.note.content;
    el.editor.scrollTop = 0;
    el.preview.innerHTML = data.html;
    el.preview.scrollTop = 0;
    el.actions.classList.add("can-edit");
    updateCrumbs(data.note.path);
    updateInspector(data);
    if (draft !== undefined) setDirty();
    updateStatus();
    markActiveNote();
    if (window.innerWidth <= 900) state.inspectorOpen = false;
    applyLayout();
    setViewMode(state.viewMode, { silent: true });
    document.title = `${data.note.title} · SerLink`;
    if (options.focus) el.editor.focus();
    hideSuggest();
    closeSidebar();
    if (state.viewMode !== "edit") scheduleRender(0);
  } catch (error) {
    if (error.status === 404) {
      toast("Esa nota ya no existe", "error");
      go("/recent");
    } else if (error.status !== 401) {
      toast(error.message, "error");
    }
  }
}

// Breadcrumbs: the logo, then one link per step ({ label, hash }).
function renderCrumbs(items) {
  const mark = document.createElement("a");
  mark.className = "root-mark";
  mark.href = "#/home";
  mark.title = "Inicio";
  mark.setAttribute("aria-label", "Inicio");
  mark.innerHTML = `<svg><use href="#i-logo"></use></svg>`;
  const nodes = [mark];
  items.forEach((item, index) => {
    const sep = document.createElement("span");
    sep.className = "sep";
    sep.textContent = "›";
    sep.setAttribute("aria-hidden", "true");
    const crumb = document.createElement("a");
    const current = index === items.length - 1;
    crumb.className = `crumb${current ? " current" : ""}`;
    if (current) crumb.setAttribute("aria-current", "page");
    crumb.href = `#${item.hash}`;
    crumb.textContent = item.label;
    crumb.title = item.label;
    nodes.push(sep, crumb);
  });
  el.crumbs.replaceChildren(...nodes);
}

function updateCrumbs(path) {
  const slash = path.lastIndexOf("/");
  const folders = slash < 0 ? [] : folderCrumbs(path.slice(0, slash));
  renderCrumbs([...folders, { label: path.slice(slash + 1).replace(/\.md$/i, ""), hash: `/note/${encodePath(path)}` }]);
}

// The note's own little star chart: the note is the gold star in the middle,
// its links sit around it in their constellation's colour. Click a star to go.
function renderNoteChart(note, backlinks, links) {
  const box = $("#note-chart");
  if (!box) return;
  const seen = new Map();
  for (const link of backlinks) seen.set(link.path, { path: link.path, title: link.title, dir: "in" });
  for (const link of links) {
    if (!link.path) continue;
    const prev = seen.get(link.path);
    seen.set(link.path, { path: link.path, title: link.label || link.target, dir: prev ? "both" : "out" });
  }
  const others = [...seen.values()].filter((item) => item.path !== note.path).slice(0, 14);
  const W = 268;
  const H = 168;
  const cx = W / 2;
  const cy = H / 2;
  const ns = "http://www.w3.org/2000/svg";
  const svg = document.createElementNS(ns, "svg");
  svg.setAttribute("viewBox", `0 0 ${W} ${H}`);
  svg.setAttribute("role", "img");
  svg.setAttribute("aria-label", `Mapa de enlaces de ${note.title}: ${others.length} notas conectadas`);
  const add = (tag, attrs, parent = svg) => {
    const node = document.createElementNS(ns, tag);
    for (const [key, value] of Object.entries(attrs)) node.setAttribute(key, value);
    parent.appendChild(node);
    return node;
  };
  for (const r of [36, 66]) add("circle", { cx, cy, r, class: "chart-ring" });
  add("line", { x1: 0, y1: cy, x2: W, y2: cy, class: "chart-axis" });
  add("line", { x1: cx, y1: 0, x2: cx, y2: H, class: "chart-axis" });
  const placed = others.map((item, index) => {
    const angle = -Math.PI / 2 + (index / Math.max(1, others.length)) * Math.PI * 2;
    const radius = index % 2 ? 58 : 70;
    return { ...item, x: cx + Math.cos(angle) * radius * 1.45, y: cy + Math.sin(angle) * radius * 0.92 };
  });
  for (const item of placed) {
    add("line", { x1: cx, y1: cy, x2: item.x, y2: item.y, class: `chart-link ${item.dir}`, style: `--hue:${hueFor(item.path.includes("/") ? item.path : "")}` });
  }
  for (const item of placed) {
    const g = add("g", { class: "chart-star", "data-path": item.path, tabindex: "0", role: "link", style: `--hue:${hueFor(item.path.includes("/") ? item.path : "")}` });
    add("title", {}, g).textContent = item.title;
    add("circle", { cx: item.x, cy: item.y, r: 9, class: "chart-hit" }, g);
    add("circle", { cx: item.x, cy: item.y, r: 3, class: "chart-dot" }, g);
  }
  add("circle", { cx, cy, r: 9, class: "chart-halo" });
  add("circle", { cx, cy, r: 4.5, class: "chart-self" });
  box.replaceChildren(svg);
  if (!others.length) {
    const empty = document.createElement("p");
    empty.className = "chart-empty";
    empty.textContent = "Esta estrella aún no tiene constelación. Enlaza con [[otra nota]].";
    box.appendChild(empty);
  }
}

function updateInspector(data) {
  if (!data) {
    $("#note-chart")?.replaceChildren();
    el.backlinks.replaceChildren();
    el.outlinks.replaceChildren();
    el.noteTags.replaceChildren();
    el.noteMeta.replaceChildren();
    el.backlinksCount.textContent = "";
    el.outlinksCount.textContent = "";
    renderBridges(null);
    return;
  }
  renderBridges(data.note.path);
  const note = data.note;
  const backlinks = data.backlinks || [];
  const links = data.links || [];

  el.backlinksCount.textContent = backlinks.length;
  el.outlinksCount.textContent = links.length;
  renderNoteChart(note, backlinks, links);

  const backFrag = document.createDocumentFragment();
  for (const link of backlinks) {
    const button = document.createElement("button");
    button.className = "link-item";
    button.dataset.path = link.path;
    button.title = link.path;
    button.innerHTML = `<svg><use href="#i-backlinks"></use></svg><span class="link-title"></span>`;
    button.querySelector(".link-title").textContent = link.title;
    backFrag.appendChild(button);
  }
  el.backlinks.replaceChildren(backFrag);

  const outFrag = document.createDocumentFragment();
  for (const link of links) {
    const button = document.createElement("button");
    button.className = `link-item${link.path ? "" : " missing"}`;
    if (link.path) {
      button.dataset.path = link.path;
      button.title = link.path;
    } else {
      button.dataset.missing = link.target;
      button.title = "Crear esta nota";
    }
    button.innerHTML = `<svg><use href="#i-wiki"></use></svg><span class="link-title"></span>`;
    button.querySelector(".link-title").textContent = link.label || link.target;
    outFrag.appendChild(button);
  }
  el.outlinks.replaceChildren(outFrag);

  const tagFrag = document.createDocumentFragment();
  for (const tag of note.tags || []) {
    const button = document.createElement("button");
    button.className = "tag";
    button.dataset.tag = tag;
    button.textContent = `#${tag}`;
    tagFrag.appendChild(button);
  }
  el.noteTags.replaceChildren(tagFrag);

  const rows = [
    ["Ruta", note.path],
    ["Título", note.title],
    ["Modificada", relativeTime(note.mtime)],
    ["Palabras", countWords(note.content).toLocaleString("es")],
    ["Caracteres", note.content.length.toLocaleString("es")],
    ["Tamaño", formatSize(note.size || 0)],
    ["Enlaces", String(links.length)],
    ["Backlinks", String(backlinks.length)],
  ];
  const frag = document.createDocumentFragment();
  for (const [key, value] of rows) {
    const dt = document.createElement("dt");
    dt.textContent = key;
    const dd = document.createElement("dd");
    dd.textContent = value;
    dd.title = value;
    frag.append(dt, dd);
  }
  el.noteMeta.replaceChildren(frag);
}

function updateStatus() {
  if (state.mode === "note" && state.current) {
    const content = el.editor.value;
    el.statusPath.textContent = state.current.note.path;
    el.statusInfo.textContent = `${countWords(content).toLocaleString("es")} palabras · ${content.length.toLocaleString("es")} car.`;
  }
  if (state.saving) {
    el.statusSave.textContent = "guardando…";
    el.statusSave.className = "status-save saving";
  } else if (state.dirty) {
    el.statusSave.textContent = state.full ? "sin espacio" : "sin guardar";
    el.statusSave.className = "status-save dirty";
  } else if (state.savedAt) {
    el.statusSave.textContent = "guardado";
    el.statusSave.className = "status-save saved";
  } else {
    el.statusSave.textContent = "";
    el.statusSave.className = "status-save";
  }
}

function setDirty() {
  state.dirty = true;
  updateStatus();
  clearTimeout(saveTimer);
  saveTimer = setTimeout(() => saveNow(), 1000);
  scheduleRender();
  updateSuggest();
}

// Text that did not fit in the account, by note path, so changing note keeps it.
const unsaved = new Map();

async function saveNow() {
  if (!state.current || !state.dirty || state.saving) return false;
  clearTimeout(saveTimer);
  const path = state.current.note.path;
  const content = el.editor.value;
  state.saving = true;
  updateStatus();
  try {
    const base = state.current.note.hash;
    const data = await api(`/api/notes/${encodePath(path)}`, {
      method: "PUT",
      body: state.forceSave ? { content } : { content, base },
    });
    state.forceSave = false;
    state.full = false;
    unsaved.delete(path);
    if (state.stats) {
      const previous = state.notes.find((note) => note.path === data.note.path);
      state.stats.used_bytes += data.note.size - (previous?.size || 0);
      if (previous) previous.size = data.note.size;
      renderStorage();
    }
    if (state.current?.note.path === path) {
      const previousTitle = state.current.note.title;
      const previousTags = (state.current.note.tags || []).join(",");
      state.current = data;
      if (el.editor.value === content) state.dirty = false;
      state.savedAt = Date.now() / 1000;
      updateCrumbs(data.note.path);
      updateInspector(data);
      document.title = `${data.note.title} · SerLink`;
      if (el.editor.value === content) el.preview.innerHTML = data.html;
      if (previousTitle !== data.note.title || previousTags !== (data.note.tags || []).join(",")) {
        refreshSidebar();
      }
      markActiveNote();
    }
  } catch (error) {
    if (error.status === 409) {
      // Someone (a person in a shared note, or an AI) saved it meanwhile.
      unsaved.set(path, content);
      state.full = true;
      resolveConflict(path, content);
    } else if (error.status === 413) {
      // Retrying is pointless until there is room: keep the text and say so once.
      unsaved.set(path, content);
      if (!state.full) toast(`No se pudo guardar: ${error.message}`, "error", 8000);
      state.full = true;
    } else if (error.status !== 401) {
      toast(`No se pudo guardar: ${error.message}`, "error");
    }
  } finally {
    state.saving = false;
    updateStatus();
    if (state.dirty && !state.full) {
      clearTimeout(saveTimer);
      saveTimer = setTimeout(() => saveNow(), 1200);
    }
  }
  return !state.dirty;
}

async function resolveConflict(path, content) {
  const mine = await confirmModal({
    title: "Esta nota ha cambiado",
    hint: "Alguien (otra persona o tu IA) la guardó mientras la editabas. Puedes quedarte con tu versión o cargar la suya; si cargas la suya, la tuya se copia al portapapeles.",
    confirm: "Guardar la mía",
  });
  state.full = false;
  if (mine) {
    state.forceSave = true;
    state.dirty = true;
    saveNow();
    return;
  }
  try {
    await navigator.clipboard.writeText(content);
    toast("Tu versión está en el portapapeles", "info", 6000);
  } catch {
    /* nothing to do */
  }
  unsaved.delete(path);
  state.dirty = false;
  await openNote(path);
}

async function flushSave() {
  if (savePromise) await savePromise;
  while (state.saving) {
    await new Promise((resolve) => setTimeout(resolve, 60));
  }
  if (state.dirty) {
    savePromise = saveNow();
    await savePromise;
    savePromise = null;
  }
}

function scheduleRender(delay = 340) {
  if (state.mode !== "note" || state.viewMode === "edit") return;
  clearTimeout(renderTimer);
  renderTimer = setTimeout(renderPreview, delay);
}

async function renderPreview() {
  // Read-only: the server already sent the rendered note.
  if (state.readonly) return;
  if (!state.current || state.mode !== "note" || state.viewMode === "edit") return;
  const path = state.current.note.path;
  const content = el.editor.value;
  try {
    const data = await api("/api/render", {
      method: "POST",
      body: { path, content },
    });
    if (state.current?.note.path === path && el.editor.value === content) {
      el.preview.innerHTML = data.html;
    }
  } catch {
    /* preview is best-effort */
  }
}

function setViewMode(mode, options = {}) {
  if (!["edit", "split", "preview"].includes(mode)) mode = "split";
  state.viewMode = mode;
  localStorage.setItem("serlink:view", mode);
  // Phones have no room for two columns: the split preference reads the note.
  const shown = effectiveViewMode();
  el.editorSplit.classList.remove("view-edit", "view-split", "view-preview");
  el.editorSplit.classList.add(`view-${shown}`);
  $$(".view-switch button").forEach((button) => {
    button.classList.toggle("active", button.dataset.view === mode);
  });
  if (shown !== "edit" && !options.silent) scheduleRender(0);
}

const narrowQuery = window.matchMedia("(max-width: 900px)");

// Brightness popover in the graph corner: a sun button that opens a slider.
function setupBrightness(initial) {
  const button = $("#graph-brightness-btn");
  const pop = $("#graph-brightness");
  const range = $("#graph-brightness-range");
  const out = $("#graph-brightness-value");
  if (!button || !pop || !range) return;
  const show = (value) => { out.textContent = `${Math.round(value * 100)}%`; };
  range.value = String(initial);
  show(initial);
  const setOpen = (open) => {
    pop.hidden = !open;
    button.setAttribute("aria-expanded", String(open));
    button.classList.toggle("active", open);
    if (open) range.focus();
  };
  button.addEventListener("click", (event) => {
    event.stopPropagation();
    setOpen(pop.hidden);
  });
  range.addEventListener("input", () => {
    const value = Number(range.value);
    graphView?.setBrightness(value);
    localStorage.setItem("serlink:graph-brightness", String(value));
    show(value);
  });
  range.addEventListener("dblclick", () => {
    range.value = "1";
    range.dispatchEvent(new Event("input"));
  });
  pop.addEventListener("click", (event) => event.stopPropagation());
  pop.addEventListener("keydown", (event) => {
    if (event.key === "Escape") { setOpen(false); button.focus(); }
  });
  const onDocClick = () => {
    if (!pop.isConnected) return document.removeEventListener("click", onDocClick);
    if (!pop.hidden) setOpen(false);
  };
  document.addEventListener("click", onDocClick);
}

function effectiveViewMode() {
  if (state.readonly) return "preview";
  return state.viewMode === "split" && narrowQuery.matches ? "preview" : state.viewMode;
}

narrowQuery.addEventListener("change", () => setViewMode(state.viewMode, { silent: true }));

function toggleView() {
  setViewMode(effectiveViewMode() === "preview" ? "edit" : "preview");
}

/* ------------------------------------------------------------------ */
/* Formatting toolbar                                                   */
/* ------------------------------------------------------------------ */
function focusEditorAt(position) {
  el.editor.focus();
  el.editor.setSelectionRange(position, position);
}

function wrapSelection(before, after, placeholder = "") {
  const start = el.editor.selectionStart;
  const end = el.editor.selectionEnd;
  const selected = el.editor.value.slice(start, end) || placeholder;
  el.editor.setRangeText(before + selected + after, start, end, "end");
  if (!el.editor.value.slice(start, end)) {
    focusEditorAt(start + before.length);
    el.editor.setSelectionRange(start + before.length, start + before.length + selected.length);
  }
  el.editor.dispatchEvent(new Event("input", { bubbles: true }));
}

function prefixLine(prefix) {
  const start = el.editor.selectionStart;
  const value = el.editor.value;
  const lineStart = value.lastIndexOf("\n", start - 1) + 1;
  el.editor.setRangeText(prefix, lineStart, lineStart, "end");
  el.editor.dispatchEvent(new Event("input", { bubbles: true }));
}

function applyMarkdown(action) {
  el.editor.focus();
  switch (action) {
    case "heading":
      prefixLine("## ");
      break;
    case "bold":
      wrapSelection("**", "**", "texto");
      break;
    case "italic":
      wrapSelection("*", "*", "texto");
      break;
    case "code":
      wrapSelection("`", "`", "código");
      break;
    case "link":
      wrapSelection("[", "](https://)", "texto");
      break;
    case "wiki": {
      const start = el.editor.selectionStart;
      const end = el.editor.selectionEnd;
      const selected = el.editor.value.slice(start, end);
      el.editor.setRangeText(`[[${selected}]]`, start, end, "end");
      focusEditorAt(start + 2 + selected.length);
      el.editor.dispatchEvent(new Event("input", { bubbles: true }));
      break;
    }
    case "list":
      prefixLine("- ");
      break;
    case "task":
      prefixLine("- [ ] ");
      break;
    case "quote":
      prefixLine("> ");
      break;
    default:
      break;
  }
}

/* ------------------------------------------------------------------ */
/* Wikilink autocomplete                                                */
/* ------------------------------------------------------------------ */
function caretCoordinates(textarea, position) {
  const style = getComputedStyle(textarea);
  const mirror = document.createElement("div");
  const props = [
    "fontFamily",
    "fontSize",
    "fontWeight",
    "fontStyle",
    "letterSpacing",
    "lineHeight",
    "paddingTop",
    "paddingRight",
    "paddingBottom",
    "paddingLeft",
    "borderTopWidth",
    "borderRightWidth",
    "borderBottomWidth",
    "borderLeftWidth",
    "boxSizing",
    "whiteSpace",
    "wordWrap",
    "overflowWrap",
    "tabSize",
    "textIndent",
  ];
  for (const prop of props) mirror.style[prop] = style[prop];
  mirror.style.position = "fixed";
  mirror.style.top = "0";
  mirror.style.left = "-10000px";
  mirror.style.width = `${textarea.clientWidth}px`;
  mirror.style.height = "auto";
  mirror.style.visibility = "hidden";
  mirror.style.whiteSpace = "pre-wrap";
  mirror.style.overflowWrap = "break-word";
  mirror.textContent = textarea.value.slice(0, position);
  const marker = document.createElement("span");
  marker.textContent = "\u200b";
  mirror.appendChild(marker);
  document.body.appendChild(mirror);
  const rect = textarea.getBoundingClientRect();
  const lineHeight = parseFloat(style.lineHeight) || 20;
  const coords = {
    x: rect.left + marker.offsetLeft - textarea.scrollLeft,
    y: rect.top + marker.offsetTop - textarea.scrollTop + lineHeight,
  };
  mirror.remove();
  return coords;
}

function updateSuggest() {
  if (state.mode !== "note" || document.activeElement !== el.editor) {
    hideSuggest();
    return;
  }
  const before = el.editor.value.slice(0, el.editor.selectionStart);
  const match = /\[\[([^\[\]\n]*)$/.exec(before);
  if (!match) {
    hideSuggest();
    return;
  }
  const query = match[1];
  if (query.includes("|")) {
    hideSuggest();
    return;
  }
  const q = query.trim().toLowerCase();
  const scored = state.notes
    .map((note) => {
      const haystack = `${note.title} ${note.path}`.toLowerCase();
      let score = -1;
      if (!q) score = 1;
      else if (note.title.toLowerCase().startsWith(q)) score = 100;
      else if (note.title.toLowerCase().includes(q)) score = 60;
      else if (haystack.includes(q)) score = 30;
      return { note, score };
    })
    .filter((item) => item.score >= 0)
    .sort((a, b) => b.score - a.score || a.note.title.localeCompare(b.note.title, "es"))
    .slice(0, 8)
    .map((item) => item.note);

  const items = scored.map((note) => ({ kind: "note", note }));
  if (q && !state.notes.some((note) => note.title.toLowerCase() === q)) {
    items.push({ kind: "create", title: query.trim() });
  }
  if (!items.length) {
    hideSuggest();
    return;
  }
  suggestState.items = items;
  suggestState.index = 0;
  suggestState.start = el.editor.selectionStart - query.length - 2;

  const frag = document.createDocumentFragment();
  items.forEach((item, index) => {
    const button = document.createElement("button");
    button.type = "button";
    button.className = `suggest-item${index === 0 ? " active" : ""}`;
    button.dataset.index = index;
    if (item.kind === "note") {
      button.innerHTML = `<svg><use href="#i-file"></use></svg><span class="si-title"></span><span class="si-path"></span>`;
      button.querySelector(".si-title").textContent = item.note.title;
      button.querySelector(".si-path").textContent = item.note.path;
    } else {
      button.innerHTML = `<svg><use href="#i-plus"></use></svg><span class="si-title"></span><span class="si-path">crear</span>`;
      button.querySelector(".si-title").textContent = `Crear «${item.title}»`;
    }
    frag.appendChild(button);
  });
  el.suggest.replaceChildren(frag);

  const coords = caretCoordinates(el.editor, el.editor.selectionStart);
  const width = 300;
  const left = Math.max(10, Math.min(coords.x, window.innerWidth - width - 10));
  let top = coords.y + 6;
  const height = Math.min(280, items.length * 36 + 10);
  if (top + height > window.innerHeight - 10) top = Math.max(10, coords.y - height - 24);
  el.suggest.style.left = `${left}px`;
  el.suggest.style.top = `${top}px`;
  el.suggest.classList.remove("hidden");
}

function hideSuggest() {
  el.suggest.classList.add("hidden");
}

function chooseSuggest(index) {
  const item = suggestState.items[index];
  if (!item) return;
  const value = item.kind === "note" ? item.note.title : item.title;
  const start = suggestState.start;
  const end = el.editor.selectionEnd;
  const after = el.editor.value.slice(end);
  const replaceEnd = after.startsWith("]]") ? end + 2 : end;
  el.editor.setRangeText(`[[${value}]]`, start, replaceEnd, "end");
  focusEditorAt(start + value.length + 4);
  el.editor.dispatchEvent(new Event("input", { bubbles: true }));
  hideSuggest();
}

function moveSuggest(delta) {
  if (el.suggest.classList.contains("hidden")) return false;
  const count = suggestState.items.length;
  suggestState.index = (suggestState.index + delta + count) % count;
  $$(".suggest-item", el.suggest).forEach((node, index) => {
    node.classList.toggle("active", index === suggestState.index);
    if (index === suggestState.index) node.scrollIntoView({ block: "nearest" });
  });
  return true;
}

/* ------------------------------------------------------------------ */
/* Search                                                               */
/* ------------------------------------------------------------------ */
function scheduleSearch() {
  const query = el.search.value.trim();
  clearTimeout(searchTimer);
  if (query.length < 2) {
    hideSearch();
    return;
  }
  const seq = ++searchSeq;
  searchTimer = setTimeout(async () => {
    try {
      const data = await api(`/api/search?q=${encodeURIComponent(query)}&limit=12`);
      if (seq !== searchSeq) return;
      searchState.items = data.results || [];
      searchState.index = 0;
      renderSearch(query);
    } catch (error) {
      if (error.status !== 401) hideSearch();
    }
  }, 180);
}

function renderSearch(query) {
  const results = searchState.items;
  if (!results.length) {
    el.searchResults.innerHTML = `<div class="search-empty">Sin resultados para «${escapeHtml(query)}»</div>`;
  } else {
    el.searchResults.innerHTML =
      results
        .map(
          (result, index) => `
        <button class="search-result${index === 0 ? " active" : ""}" data-path="${escapeHtml(result.path)}" data-index="${index}">
          <div class="sr-title">${highlight(result.title, query)}</div>
          <div class="sr-path">${escapeHtml(result.path)}</div>
          ${result.snippet ? `<div class="sr-snippet">${highlight(result.snippet, query)}</div>` : ""}
        </button>`
        )
        .join("") +
      `<div class="search-more">${results.length} resultado${results.length === 1 ? "" : "s"} · Ctrl+K para buscar en todas</div>`;
  }
  const rect = el.search.getBoundingClientRect();
  el.searchResults.style.left = `${Math.max(10, rect.left)}px`;
  el.searchResults.style.top = `${rect.bottom + 6}px`;
  el.searchResults.style.width = `${Math.max(rect.width, 360)}px`;
  el.searchResults.classList.remove("hidden");
}

function hideSearch() {
  el.searchResults.classList.add("hidden");
  searchState.items = [];
  searchState.index = 0;
}

function moveSearch(delta) {
  if (el.searchResults.classList.contains("hidden") || !searchState.items.length) return false;
  searchState.index = (searchState.index + delta + searchState.items.length) % searchState.items.length;
  $$(".search-result", el.searchResults).forEach((node, index) => {
    node.classList.toggle("active", index === searchState.index);
    if (index === searchState.index) node.scrollIntoView({ block: "nearest" });
  });
  return true;
}

/* ------------------------------------------------------------------ */
/* Views: recent, tags, graph                                           */
/* ------------------------------------------------------------------ */
function enterListView(kicker, title, subtitle, crumbs) {
  destroyGraph();
  state.mode = "list";
  applyLayout();
  el.editorWrap.classList.add("hidden");
  el.custom.classList.remove("hidden");
  el.actions.classList.remove("can-edit");
  renderCrumbs(crumbs || [{ label: title, hash: location.hash.slice(1) }]);
  el.statusPath.textContent = kicker.toLowerCase();
  el.statusInfo.textContent = subtitle || "";
  el.statusSave.textContent = "";
  clearInspector();
  el.custom.scrollTop = 0;
  document.title = `${title} · SerLink`;
  return `
    <div class="custom-inner">
      <h1 class="view-title">${escapeHtml(title)}</h1>
      <p class="view-sub">${escapeHtml(subtitle || "")}</p>
      <div id="card-list" class="card-list"></div>
    </div>`;
}

function renderCards(notes, query = "") {
  const list = $("#card-list", el.custom);
  if (!list) return;
  if (!notes.length) {
    list.innerHTML = query
      ? `<div class="empty-state">Sin resultados.</div>`
      : `<div class="empty-state">Todavía no hay notas.<br><button class="btn primary empty-cta" data-new-note>Crear la primera</button></div>`;
    return;
  }
  list.innerHTML = notes
    .map(
      (note) => `
      <button class="note-card" data-path="${escapeHtml(note.path)}">
        <div class="card-title" style="--hue:${hueFor(note.path.includes("/") ? note.path : "")}"><span class="star small" aria-hidden="true"></span><span>${highlight(note.title, query)}</span></div>
        <div class="card-path">${escapeHtml(note.path)} · ${relativeTime(note.mtime)}</div>
        ${note.snippet ? `<div class="card-snippet">${highlight(note.snippet, query)}</div>` : ""}
        ${
          (note.tags || []).length
            ? `<div class="card-tags">${note.tags
                .slice(0, 6)
                .map((tag) => `<span class="tag">#${escapeHtml(tag)}</span>`)
                .join("")}</div>`
            : ""
        }
      </button>`
    )
    .join("");
}

async function showRecent() {
  state.mode = "list";
  el.custom.innerHTML = enterListView("Recientes", "Lo último que tocaste", "Notas ordenadas por fecha de modificación.");
  el.editorWrap.classList.add("hidden");
  el.custom.classList.remove("hidden");
  el.actions.classList.remove("can-edit");
  el.custom.scrollTop = 0;
  try {
    const data = await api("/api/recent?limit=80");
    renderCards(data.notes || []);
  } catch (error) {
    if (error.status !== 401) toast(error.message, "error");
  }
  closeSidebar();
}

async function showTag(tag) {
  state.mode = "list";
  el.custom.innerHTML = enterListView("Etiqueta", `#${tag}`, "Notas que llevan esta etiqueta.", [
    { label: "Etiquetas", hash: "/tags" },
    { label: `#${tag}`, hash: `/tag/${encodePath(tag)}` },
  ]);
  el.editorWrap.classList.add("hidden");
  el.custom.classList.remove("hidden");
  el.actions.classList.remove("can-edit");
  el.custom.scrollTop = 0;
  try {
    const data = await api(`/api/tag?q=${encodeURIComponent(tag)}`);
    renderCards(data.notes || []);
    el.statusInfo.textContent = `${(data.notes || []).length} notas`;
  } catch (error) {
    if (error.status !== 401) toast(error.message, "error");
  }
  closeSidebar();
}

function showTags() {
  const tags = [...state.tags].sort((a, b) => b.count - a.count || a.tag.localeCompare(b.tag, "es"));
  const total = `${tags.length} ${tags.length === 1 ? "etiqueta" : "etiquetas"}`;
  el.custom.innerHTML = enterListView("Etiquetas", "Etiquetas", "Elige una para ver sus notas.");
  el.statusInfo.textContent = total;
  const list = $("#card-list", el.custom);
  if (!tags.length) {
    list.innerHTML = `<div class="empty-state">Todavía no hay etiquetas. Escribe #algo en una nota.</div>`;
  } else {
    list.className = "tag-cloud large";
    list.innerHTML = tags
      .map((item) => `<button class="tag" data-tag="${escapeHtml(item.tag)}"><span>#${escapeHtml(item.tag)}</span><span class="tag-n">${item.count}</span></button>`)
      .join("");
  }
  closeSidebar();
}

function folderCrumbs(folder) {
  const parts = folder.split("/");
  return parts.map((label, index) => ({ label, hash: `/folder/${encodePath(parts.slice(0, index + 1).join("/"))}` }));
}

function showFolder(folder) {
  const notes = state.notes
    .filter((note) => note.path.startsWith(`${folder}/`))
    .sort((a, b) => b.mtime - a.mtime);
  const count = `${notes.length} ${notes.length === 1 ? "nota" : "notas"}`;
  el.custom.innerHTML = enterListView(folder, folder.split("/").pop(), `${count} en esta carpeta.`, folderCrumbs(folder));
  el.statusPath.textContent = folder;
  el.statusInfo.textContent = count;
  if (notes.length) renderCards(notes);
  else $("#card-list", el.custom).innerHTML = `<div class="empty-state">Esta carpeta no tiene notas.</div>`;
  closeSidebar();
}

async function showGraph() {
  destroyGraph();
  state.mode = "graph";
  applyLayout();
  el.editorWrap.classList.add("hidden");
  el.custom.classList.remove("hidden");
  el.actions.classList.remove("can-edit");
  renderCrumbs([{ label: "Grafo", hash: "/graph" }]);
  el.statusPath.textContent = "";
  el.statusInfo.textContent = "";
  el.statusSave.textContent = "";
  clearInspector();
  document.title = "Grafo · SerLink";
  el.custom.scrollTop = 0;
  el.custom.innerHTML = `<div class="graph-view">
    <div class="graph-bar">
      <div class="graph-controls">
        <button data-zoom="in" title="Acercar" aria-label="Acercar"><svg><use href="#i-plus"></use></svg></button>
        <button data-zoom="out" title="Alejar" aria-label="Alejar"><svg><use href="#i-minus"></use></svg></button>
        <button data-zoom="fit" title="Encajar" aria-label="Encajar"><svg><use href="#i-graph"></use></svg></button>
        <button id="graph-brightness-btn" title="Brillo de las estrellas" aria-label="Brillo de las estrellas" aria-expanded="false" aria-controls="graph-brightness"><svg><use href="#i-sun"></use></svg></button>
        <div id="graph-brightness" class="brightness-pop" hidden>
          <label for="graph-brightness-range">Brillo</label>
          <input id="graph-brightness-range" type="range" min="0.3" max="2" step="0.05">
          <output id="graph-brightness-value"></output>
        </div>
      </div>
    </div>
    <canvas></canvas>
    <div class="graph-tooltip"></div>
    <div class="graph-legend"><ul id="graph-constellations" class="constellations" aria-label="Constelaciones por carpeta"></ul><p>arrastra · rueda para zoom · clic para abrir</p></div>
  </div>`;
  try {
    const data = await api("/api/graph");
    if (state.mode !== "graph") return;
    const canvas = $("canvas", el.custom);
    const tooltip = $(".graph-tooltip", el.custom);
    const brightness = Number(localStorage.getItem("serlink:graph-brightness")) || 1;
    graphView = new GraphView(canvas, tooltip, data, {
      // Stars from a joined brain are "ref|path": open them in their own brain.
      onOpen: (id) => {
        const cut = id.indexOf("|");
        if (cut > 0 && /^(main|[bs][0-9a-f]{16})$/.test(id.slice(0, cut))) location.href = brainUrl(id.slice(0, cut), id.slice(cut + 1));
        else go(`/note/${encodePath(id)}`);
      },
      brightness,
    });
    setupBrightness(brightness);
    const nodes = data.nodes.length;
    const links = data.links.length;
    const legend = $("#graph-constellations");
    legend.replaceChildren(
      ...graphView.constellations.map((item) => {
        const li = document.createElement("li");
        li.style.setProperty("--hue", item.hue);
        li.innerHTML = `<span class="star small" aria-hidden="true"></span><span class="c-name"></span><span class="c-n"></span>`;
        li.querySelector(".c-name").textContent = item.name;
        li.querySelector(".c-n").textContent = item.count;
        return li;
      })
    );
    const shown = graphView.dropped ? ` · mostrando 900` : "";
    el.statusInfo.textContent = `${nodes} notas · ${links} enlaces${shown}`;
    $$("[data-zoom]", el.custom).forEach((button) => {
      button.addEventListener("click", () => {
        if (!graphView) return;
        if (button.dataset.zoom === "in") graphView.zoomBy(1.25);
        else if (button.dataset.zoom === "out") graphView.zoomBy(0.8);
        else graphView.fit();
      });
    });
  } catch (error) {
    if (error.status !== 401) toast(`No se pudo cargar el grafo: ${error.message}`, "error");
  }
  closeSidebar();
}

function destroyGraph() {
  if (graphView) {
    graphView.destroy();
    graphView = null;
  }
}

function clearInspector() {
  updateInspector(null);
}

/* ------------------------------------------------------------------ */
/* Routing                                                              */
/* ------------------------------------------------------------------ */
async function route() {
  const token = ++routeToken;
  hideSearch();
  const raw = location.hash.replace(/^#/, "") || "/";
  markActiveNote();
  try {
    if (raw === "/graph") {
      await flushSave();
      if (token !== routeToken) return;
      await showGraph();
      return;
    }
    if (raw === "/recent") {
      await flushSave();
      if (token !== routeToken) return;
      await showRecent();
      return;
    }
    if (raw === "/tags") {
      await flushSave();
      if (token !== routeToken) return;
      showTags();
      return;
    }
    if (raw.startsWith("/folder/")) {
      await flushSave();
      if (token !== routeToken) return;
      showFolder(decodePath(raw.slice(8)));
      return;
    }
    if (raw === "/home") {
      // The logo: the "Inicio" note when there is one, the latest notes otherwise.
      const home = state.notes.some((note) => note.path === "Inicio.md") ? "/note/Inicio.md" : "/recent";
      history.replaceState(null, "", `#${home}`);
      await route();
      return;
    }
    if (raw.startsWith("/tag/")) {
      await flushSave();
      if (token !== routeToken) return;
      await showTag(decodePath(raw.slice(5)));
      return;
    }
    if (raw.startsWith("/new/")) {
      await flushSave();
      if (token !== routeToken) return;
      await createLinkedNote(decodePath(raw.slice(5)));
      return;
    }
    if (raw.startsWith("/note/")) {
      await flushSave();
      if (token !== routeToken) return;
      await openNote(decodePath(raw.slice(6)));
      return;
    }
    await flushSave();
    if (token !== routeToken) return;
    const fallback =
      (state.lastNote && state.notes.some((note) => note.path === state.lastNote) && state.lastNote) ||
      state.notes.find((note) => note.path === "Inicio.md")?.path ||
      state.notes[0]?.path;
    if (fallback) {
      history.replaceState(null, "", `#/note/${encodePath(fallback)}`);
      await openNote(fallback);
    } else {
      await showRecent();
    }
  } catch (error) {
    if (error.status !== 401) toast(error.message, "error");
  }
}

function go(hash) {
  if (location.hash === `#${hash}`) route();
  else location.hash = hash;
}

async function createLinkedNote(raw) {
  if (blockedWrite()) return;
  const clean = raw.split("#")[0].trim();
  if (!clean) {
    await newNote();
    return;
  }
  const existing =
    state.notes.find((note) => note.title.toLowerCase() === clean.toLowerCase()) ||
    state.notes.find(
      (note) => note.path.replace(/\.md$/i, "").toLowerCase() === clean.toLowerCase()
    );
  if (existing) {
    go(`/note/${encodePath(existing.path)}`);
    return;
  }
  try {
    const data = await api("/api/create", {
      method: "POST",
      body: { path: clean, content: `# ${titleFromPath(clean)}\n\n` },
    });
    await refreshSidebar();
    go(`/note/${encodePath(data.note.path)}`);
    toast(`Nota «${data.note.title}» creada`, "ok");
  } catch (error) {
    if (error.status === 409) {
      await refreshSidebar();
      const target =
        state.notes.find(
          (note) => note.path.replace(/\.md$/i, "").toLowerCase() === clean.toLowerCase()
        ) || state.notes.find((note) => note.path.toLowerCase() === `${clean.toLowerCase()}.md`);
      if (target) go(`/note/${encodePath(target.path)}`);
      else toast("Esa nota ya existe", "error");
    } else if (error.status !== 401) {
      toast(error.message, "error");
    }
  }
}

/* ------------------------------------------------------------------ */
/* Modals                                                               */
/* ------------------------------------------------------------------ */
function closeModal(result = null) {
  el.modalRoot.replaceChildren();
  const resolver = modalClose;
  modalClose = null;
  if (resolver) resolver(result);
}

function promptModal(options) {
  const { title, hint = "", value = "", confirm = "Guardar", placeholder = "" } = options;
  return new Promise((resolve) => {
    modalClose = resolve;
    el.modalRoot.innerHTML = `
      <div class="modal-backdrop">
        <form class="modal">
          <h2>${escapeHtml(title)}</h2>
          ${hint ? `<p class="modal-hint">${escapeHtml(hint)}</p>` : ""}
          <label class="field">
            <input type="text" id="modal-input" value="${escapeHtml(value)}" placeholder="${escapeHtml(placeholder)}" autocomplete="off" spellcheck="false">
          </label>
          <div class="modal-actions">
            <button type="button" class="btn ghost" data-cancel>Cancelar</button>
            <button type="submit" class="btn primary">${escapeHtml(confirm)}</button>
          </div>
        </form>
      </div>`;
    const backdrop = $(".modal-backdrop", el.modalRoot);
    const form = $("form", el.modalRoot);
    const input = $("#modal-input", el.modalRoot);
    input.focus();
    input.select();
    form.addEventListener("submit", (event) => {
      event.preventDefault();
      const result = input.value.trim();
      if (result) closeModal(result);
    });
    $("[data-cancel]", el.modalRoot).addEventListener("click", () => closeModal(null));
    backdrop.addEventListener("click", (event) => {
      if (event.target === backdrop) closeModal(null);
    });
  });
}

function confirmModal(options) {
  const { title, hint = "", confirm = "Confirmar", danger = false } = options;
  return new Promise((resolve) => {
    modalClose = resolve;
    el.modalRoot.innerHTML = `
      <div class="modal-backdrop">
        <div class="modal">
          <h2>${escapeHtml(title)}</h2>
          ${hint ? `<p class="modal-hint">${escapeHtml(hint)}</p>` : ""}
          <div class="modal-actions">
            <button type="button" class="btn ghost" data-cancel>Cancelar</button>
            <button type="button" class="btn ${danger ? "danger" : "primary"}" data-confirm>${escapeHtml(confirm)}</button>
          </div>
        </div>
      </div>`;
    const backdrop = $(".modal-backdrop", el.modalRoot);
    $("[data-cancel]", el.modalRoot).addEventListener("click", () => closeModal(false));
    $("[data-confirm]", el.modalRoot).addEventListener("click", () => closeModal(true));
    backdrop.addEventListener("click", (event) => {
      if (event.target === backdrop) closeModal(false);
    });
  });
}

async function newNote(prefill = "") {
  if (blockedWrite()) return;
  const value = await promptModal({
    title: "Nueva nota",
    hint: "Puedes crear carpetas escribiendo una ruta: Proyectos/Mi proyecto",
    value: prefill,
    placeholder: "Título de la nota",
    confirm: "Crear",
  });
  if (!value) return;
  try {
    const data = await api("/api/create", { method: "POST", body: { path: value } });
    await refreshSidebar();
    go(`/note/${encodePath(data.note.path)}`);
    toast(`Nota «${data.note.title}» creada`, "ok");
  } catch (error) {
    if (error.status === 409) {
      await refreshSidebar();
      const target = state.notes.find(
        (note) => note.path.toLowerCase() === `${value.toLowerCase().replace(/\.md$/, "")}.md`
      );
      if (target) go(`/note/${encodePath(target.path)}`);
      else toast("Esa nota ya existe", "error");
    } else if (error.status !== 401) {
      toast(error.message, "error");
    }
  }
}

async function renameCurrent() {
  if (!state.current) return;
  const current = state.current.note.path;
  const value = await promptModal({
    title: "Renombrar nota",
    hint: "Se moverá el archivo. Los enlaces que apuntan a ella pueden necesitar ajuste.",
    value: current.replace(/\.md$/i, ""),
    confirm: "Renombrar",
  });
  if (!value) return;
  try {
    const data = await api("/api/rename", {
      method: "POST",
      body: { from: current, to: value },
    });
    await refreshSidebar();
    go(`/note/${encodePath(data.to)}`);
    toast("Nota renombrada", "ok");
  } catch (error) {
    if (error.status !== 401) toast(error.message, "error");
  }
}

async function deleteCurrent() {
  if (!state.current) return;
  const note = state.current.note;
  const confirmed = await confirmModal({
    title: "Borrar nota",
    hint: `Se eliminará «${note.title}» del disco. Los enlaces que apunten a ella quedarán como pendientes.`,
    confirm: "Borrar",
    danger: true,
  });
  if (!confirmed) return;
  try {
    await api(`/api/notes/${encodePath(note.path)}`, { method: "DELETE" });
    unsaved.delete(note.path);
    state.dirty = false;
    state.current = null;
    await refreshSidebar();
    go("/recent");
    toast("Nota borrada", "ok");
  } catch (error) {
    if (error.status !== 401) toast(error.message, "error");
  }
}

async function openDaily() {
  if (blockedWrite() || document.body.classList.contains("in-share")) return;
  try {
    await flushSave();
    const data = await api("/api/daily", { method: "POST", body: {} });
    await refreshSidebar();
    go(`/note/${encodePath(data.note.path)}`);
  } catch (error) {
    if (error.status !== 401) toast(error.message, "error");
  }
}

/* ------------------------------------------------------------------ */
/* Command palette                                                      */
/* ------------------------------------------------------------------ */
function fuzzyScore(text, query) {
  const target = text.toLowerCase();
  const q = query.toLowerCase();
  if (!q) return 1;
  let index = 0;
  let score = 0;
  let streak = 0;
  for (const char of q) {
    const found = target.indexOf(char, index);
    if (found === -1) return -1;
    score += found === index ? 3 : 1;
    streak = found === index ? streak + 1 : 0;
    score += streak;
    index = found + 1;
  }
  if (target.startsWith(q)) score += 12;
  if (target.includes(q)) score += 4;
  return score;
}

function paletteCommands() {
  const commands = [
    { title: "Nueva nota", subtitle: "Crear una nota nueva", icon: "i-plus", key: "Alt N", run: () => newNote() },
    { title: "Nota diaria de hoy", subtitle: "Abrir el diario de hoy", icon: "i-calendar", run: () => openDaily() },
    { title: "Abrir grafo", subtitle: "Visualizar conexiones", icon: "i-graph", run: () => go("/graph") },
    { title: "Recientes", subtitle: "Últimas notas modificadas", icon: "i-clock", run: () => go("/recent") },
  ];
  if (state.mode === "note" && state.current) {
    commands.push(
      { title: "Renombrar nota actual", subtitle: state.current.note.title, icon: "i-edit", run: () => renameCurrent() },
      { title: "Borrar nota actual", subtitle: state.current.note.title, icon: "i-trash", run: () => deleteCurrent() }
    );
  }
  commands.push({ title: "Cerrar sesión", subtitle: "", icon: "i-logout", run: () => logout() });
  return commands;
}

function renderPalette() {
  const query = el.paletteInput.value.trim();
  const commands = paletteCommands()
    .map((command) => ({ ...command, score: Math.max(fuzzyScore(command.title, query), query ? -1 : 10) }))
    .filter((command) => command.score >= 0);
  const notes = query
    ? state.notes
        .map((note) => ({ note, score: Math.max(fuzzyScore(note.title, query), fuzzyScore(note.path, query)) }))
        .filter((item) => item.score >= 0)
        .sort((a, b) => b.score - a.score)
        .slice(0, 14)
        .map((item) => item.note)
    : [...state.notes].sort((a, b) => b.mtime - a.mtime).slice(0, 8);

  paletteState.items = [
    ...commands.map((command) => ({ type: "command", command })),
    ...notes.map((note) => ({ type: "note", note })),
  ];
  paletteState.index = 0;

  let html = "";
  if (commands.length) {
    html += `<div class="palette-group">COMANDOS</div>`;
    html += commands
      .map((command, index) => {
        const globalIndex = index;
        return paletteItemHtml({
          index: globalIndex,
          icon: command.icon,
          title: command.title,
          subtitle: command.subtitle,
          key: command.key || "",
          active: globalIndex === 0,
        });
      })
      .join("");
  }
  if (notes.length) {
    const offset = commands.length;
    html += `<div class="palette-group">NOTAS</div>`;
    html += notes
      .map((note, index) =>
        paletteItemHtml({
          index: offset + index,
          icon: "i-file",
          title: note.title,
          subtitle: note.path,
          key: relativeTime(note.mtime),
          active: offset + index === 0 && !commands.length,
        })
      )
      .join("");
  }
  if (!html) html = `<div class="palette-empty">Sin resultados.</div>`;
  el.paletteList.innerHTML = html;
  updatePaletteActive();
}

function paletteItemHtml({ index, icon, title, subtitle, key, active }) {
  return `<button class="palette-item${active ? " active" : ""}" data-index="${index}">
    <svg><use href="#${icon}"></use></svg>
    <span class="pi-main"><span class="pi-title">${escapeHtml(title)}</span>${
      subtitle ? `<span class="pi-sub">${escapeHtml(subtitle)}</span>` : ""
    }</span>
    ${key ? `<span class="pi-key">${escapeHtml(key)}</span>` : ""}
  </button>`;
}

function updatePaletteActive() {
  $$(".palette-item", el.paletteList).forEach((node) => {
    const index = Number(node.dataset.index);
    node.classList.toggle("active", index === paletteState.index);
    if (index === paletteState.index) node.scrollIntoView({ block: "nearest" });
  });
}

function openPalette(prefill = "") {
  el.palette.classList.remove("hidden");
  el.paletteInput.value = prefill;
  renderPalette();
  el.paletteInput.focus();
  el.paletteInput.select();
}

function closePalette() {
  el.palette.classList.add("hidden");
}

async function runPaletteItem(item) {
  if (!item) return;
  closePalette();
  if (item.type === "command") await item.command.run();
  else go(`/note/${encodePath(item.note.path)}`);
}

async function logout() {
  let target = `${location.origin}/`;
  try {
    const data = await api("/api/logout", { method: "POST", body: {} });
    if (data?.logout_url) target = `${data.logout_url}?redirect=${encodeURIComponent(target)}`;
  } catch {
    /* even if it fails, drop the local view */
  }
  location.href = target;
}

/* ------------------------------------------------------------------ */
/* API tokens                                                           */
/* ------------------------------------------------------------------ */
async function openTokens() {
  el.tokenReveal.classList.add("hidden");
  el.tokenValue.textContent = "";
  el.tokenName.value = "";
  el.tokensModal.classList.remove("hidden");
  await loadTokens();
}

function closeTokens() {
  el.tokensModal.classList.add("hidden");
  el.tokenReveal.classList.add("hidden");
}

async function loadTokens() {
  try {
    const data = await api("/api/tokens");
    const tokens = data.tokens || [];
    const full = tokens.length >= data.limit;
    el.tokenForm.classList.toggle("hidden", full);
    $("#token-note", el.tokensModal).classList.toggle("hidden", !full);
    if (!tokens.length) {
      el.tokenList.innerHTML = `<p class="token-empty">Todavía no hay tokens. Pídele a tu IA que se conecte o genera uno.</p>`;
      return;
    }
    el.tokenList.innerHTML = tokens
      .map(
        (token) => `
        <div class="token-row" data-token="${escapeHtml(token.id)}">
          <div class="token-info">
            <strong>${escapeHtml(token.name)}</strong>
            <span><code>${escapeHtml(token.prefix)}…</code> · creado ${formatDate(token.created_at)} · usado ${token.last_used ? formatDate(token.last_used) : "nunca"}</span>
          </div>
          ${token.id === data.current ? `<span class="token-current">en uso</span>` : ""}
          <button class="btn danger tiny" data-token-delete="${escapeHtml(token.id)}">Borrar</button>
        </div>`,
      )
      .join("");
    el.tokenList.querySelectorAll("[data-token-delete]").forEach((button) => {
      button.addEventListener("click", () => deleteToken(button.dataset.tokenDelete));
    });
  } catch (error) {
    if (error.status !== 401) toast(error.message, "error");
  }
}

async function createToken(event) {
  event.preventDefault();
  const button = $("button[type=submit]", el.tokenForm);
  button.disabled = true;
  try {
    const data = await api("/api/tokens", {
      method: "POST",
      body: { name: el.tokenName.value.trim() || undefined },
    });
    el.tokenValue.textContent = data.token;
    el.tokenReveal.classList.remove("hidden");
    el.tokenName.value = "";
    await loadTokens();
  } catch (error) {
    if (error.status !== 401) toast(error.message, "error");
  } finally {
    button.disabled = false;
  }
}

async function deleteToken(id) {
  const confirmed = await confirmModal({
    title: "Borrar token",
    hint: "La IA o el script que lo use dejará de tener acceso inmediatamente.",
    confirm: "Borrar token",
    danger: true,
  });
  if (!confirmed) return;
  try {
    await api(`/api/tokens/${encodeURIComponent(id)}`, { method: "DELETE" });
    el.tokenReveal.classList.add("hidden");
    toast("Token borrado", "ok");
    await loadTokens();
  } catch (error) {
    if (error.status !== 401) toast(error.message, "error");
  }
}

/* ------------------------------------------------------------------ */
/* Sidebar / mobile                                                     */
/* ------------------------------------------------------------------ */
function applyLayout() {
  const want = state.inspectorOpen && state.mode === "note";
  el.shell.classList.toggle("inspector-closed", !want);
  el.inspectorScrim.classList.toggle("hidden", !(want && window.innerWidth <= 900));
}

function openSidebar() {
  if (window.innerWidth <= 1180) el.shell.classList.add("inspector-closed");
  el.sidebar.classList.add("open");
  el.sidebarScrim.classList.remove("hidden");
}

function closeSidebar() {
  el.sidebar.classList.remove("open");
  el.sidebarScrim.classList.add("hidden");
}

/* ------------------------------------------------------------------ */
/* Events                                                               */
/* ------------------------------------------------------------------ */
function bindEvents() {
  $("#btn-logout").addEventListener("click", logout);
  $("#btn-tokens").addEventListener("click", openTokens);
  setupStorage();
  setupPlan();
  setupSpaces({ $, api, toast, escapeHtml, promptModal, confirmModal, closeModal, openPlan, state, el });
  el.userAvatar.addEventListener("error", () => {
    el.userAvatar.hidden = true;
  });
  $("#btn-tokens-close").addEventListener("click", closeTokens);
  el.tokensModal.addEventListener("click", (event) => {
    if (event.target === el.tokensModal) closeTokens();
  });
  el.tokenForm.addEventListener("submit", createToken);
  $("#token-copy").addEventListener("click", async () => {
    try {
      await navigator.clipboard.writeText(el.tokenValue.textContent);
      toast("Token copiado", "ok");
    } catch {
      toast("No se pudo copiar; selecciónalo a mano", "error");
    }
  });
  $("#btn-new").addEventListener("click", () => newNote());
  el.dailyBtn.addEventListener("click", openDaily);
  $$("[data-nav]").forEach((button) => {
    button.addEventListener("click", () => {
      go(`/${button.dataset.nav}`);
      closeSidebar();
    });
  });

  $("#btn-menu").addEventListener("click", openSidebar);
  el.sidebarScrim.addEventListener("click", closeSidebar);
  el.inspectorScrim.addEventListener("click", () => {
    state.inspectorOpen = false;
    applyLayout();
  });

  el.tree.addEventListener("click", (event) => {
    const noteRow = event.target.closest(".tree-row.note");
    if (noteRow) {
      go(`/note/${encodePath(noteRow.dataset.path)}`);
      closeSidebar();
      return;
    }
    const folderRow = event.target.closest(".tree-row.folder");
    if (folderRow) {
      const folder = folderRow.dataset.folder;
      const children = folderRow.nextElementSibling;
      if (state.collapsed.has(folder)) state.collapsed.delete(folder);
      else state.collapsed.add(folder);
      localStorage.setItem("serlink:collapsed", JSON.stringify([...state.collapsed]));
      folderRow.classList.toggle("collapsed");
      if (children) children.hidden = !children.hidden;
    }
  });

  el.search.addEventListener("input", scheduleSearch);
  el.search.addEventListener("keydown", (event) => {
    if (event.key === "ArrowDown") {
      if (moveSearch(1)) event.preventDefault();
    } else if (event.key === "ArrowUp") {
      if (moveSearch(-1)) event.preventDefault();
    } else if (event.key === "Enter") {
      const item = searchState.items[searchState.index];
      if (item) {
        event.preventDefault();
        go(`/note/${encodePath(item.path)}`);
        el.search.value = "";
        hideSearch();
      }
    } else if (event.key === "Escape") {
      el.search.value = "";
      hideSearch();
      el.search.blur();
    }
  });
  el.searchResults.addEventListener("click", (event) => {
    const result = event.target.closest("[data-path]");
    if (!result) return;
    go(`/note/${encodePath(result.dataset.path)}`);
    el.search.value = "";
    hideSearch();
  });

  document.addEventListener("click", (event) => {
    if (
      !el.searchResults.classList.contains("hidden") &&
      !el.searchResults.contains(event.target) &&
      !event.target.closest(".search-box")
    ) {
      hideSearch();
    }
  });

  el.editor.addEventListener("input", () => {
    setDirty();
    updateStatus();
  });
  el.editor.addEventListener("click", () => updateSuggest());
  el.editor.addEventListener("keyup", (event) => {
    if (["ArrowLeft", "ArrowRight", "Home", "End"].includes(event.key)) updateSuggest();
  });
  el.editor.addEventListener("blur", () => setTimeout(hideSuggest, 120));
  el.editor.addEventListener("keydown", (event) => {
    if (!el.suggest.classList.contains("hidden")) {
      if (event.key === "ArrowDown") {
        event.preventDefault();
        moveSuggest(1);
        return;
      }
      if (event.key === "ArrowUp") {
        event.preventDefault();
        moveSuggest(-1);
        return;
      }
      if (event.key === "Enter" || event.key === "Tab") {
        event.preventDefault();
        chooseSuggest(suggestState.index);
        return;
      }
      if (event.key === "Escape") {
        event.preventDefault();
        hideSuggest();
        return;
      }
    }
    if (event.key === "Tab") {
      event.preventDefault();
      const start = el.editor.selectionStart;
      const end = el.editor.selectionEnd;
      el.editor.setRangeText("  ", start, end, "end");
      el.editor.dispatchEvent(new Event("input", { bubbles: true }));
    }
  });

  el.suggest.addEventListener("mousedown", (event) => event.preventDefault());
  el.suggest.addEventListener("click", (event) => {
    const item = event.target.closest("[data-index]");
    if (item) chooseSuggest(Number(item.dataset.index));
  });

  $$("[data-md]").forEach((button) => {
    button.addEventListener("click", () => applyMarkdown(button.dataset.md));
  });
  $$(".view-switch button").forEach((button) => {
    button.addEventListener("click", () => setViewMode(button.dataset.view));
  });

  $("#btn-preview").addEventListener("click", () => {
    if (state.mode !== "note") return;
    toggleView();
  });
  $("#btn-links").addEventListener("click", () => {
    state.inspectorOpen = !state.inspectorOpen;
    if (window.innerWidth <= 900) closeSidebar();
    applyLayout();
    localStorage.setItem("serlink:inspector", state.inspectorOpen ? "1" : "0");
  });
  $("#btn-inspector-close").addEventListener("click", () => {
    state.inspectorOpen = false;
    applyLayout();
    localStorage.setItem("serlink:inspector", "0");
  });
  $("#btn-rename").addEventListener("click", renameCurrent);
  $("#btn-delete").addEventListener("click", deleteCurrent);

  el.inspector.addEventListener("click", (event) => {
    const path = event.target.closest("[data-path]");
    if (path) {
      go(`/note/${encodePath(path.dataset.path)}`);
      return;
    }
    const missing = event.target.closest("[data-missing]");
    if (missing) {
      go(`/new/${encodePath(missing.dataset.missing)}`);
      return;
    }
    const tag = event.target.closest("[data-tag]");
    if (tag) {
      go(`/tag/${encodePath(tag.dataset.tag)}`);
    }
  });
  el.inspector.addEventListener("keydown", (event) => {
    if (event.key !== "Enter" && event.key !== " ") return;
    const star = event.target.closest(".chart-star[data-path]");
    if (!star) return;
    event.preventDefault();
    go(`/note/${encodePath(star.dataset.path)}`);
  });

  el.custom.addEventListener("click", (event) => {
    if (event.target.closest("[data-new-note]")) {
      newNote();
      return;
    }
    const card = event.target.closest("[data-path]");
    if (card) go(`/note/${encodePath(card.dataset.path)}`);
    const tag = event.target.closest("[data-tag]");
    if (tag) go(`/tag/${encodePath(tag.dataset.tag)}`);
  });

  document.addEventListener("click", (event) => {
    const external = event.target.closest('#preview a[href^="http"]');
    if (external) {
      event.preventDefault();
      window.open(external.href, "_blank", "noopener,noreferrer");
    }
  });

  el.paletteInput.addEventListener("input", renderPalette);
  el.paletteInput.addEventListener("keydown", (event) => {
    if (event.key === "ArrowDown") {
      event.preventDefault();
      if (paletteState.items.length) {
        paletteState.index = (paletteState.index + 1) % paletteState.items.length;
        updatePaletteActive();
      }
    } else if (event.key === "ArrowUp") {
      event.preventDefault();
      if (paletteState.items.length) {
        paletteState.index =
          (paletteState.index - 1 + paletteState.items.length) % paletteState.items.length;
        updatePaletteActive();
      }
    } else if (event.key === "Enter") {
      event.preventDefault();
      runPaletteItem(paletteState.items[paletteState.index]);
    } else if (event.key === "Escape") {
      closePalette();
    }
  });
  el.paletteList.addEventListener("click", (event) => {
    const item = event.target.closest("[data-index]");
    if (item) runPaletteItem(paletteState.items[Number(item.dataset.index)]);
  });
  el.palette.addEventListener("click", (event) => {
    if (event.target === el.palette) closePalette();
  });

  document.addEventListener("keydown", (event) => {
    const mod = event.metaKey || event.ctrlKey;
    const key = event.key.toLowerCase();
    if (mod && key === "k") {
      event.preventDefault();
      if (el.palette.classList.contains("hidden")) openPalette();
      else closePalette();
      return;
    }
    if (mod && (key === "p" || key === "o")) {
      event.preventDefault();
      openPalette();
      return;
    }
    if (mod && key === "s") {
      if (state.mode === "note" && state.current) {
        event.preventDefault();
        saveNow();
      }
      return;
    }
    if (mod && key === "e") {
      if (state.mode === "note" && state.current) {
        event.preventDefault();
        toggleView();
      }
      return;
    }
    if (event.altKey && key === "n") {
      event.preventDefault();
      newNote();
      return;
    }
    if (event.key === "Escape") {
      if (!el.palette.classList.contains("hidden")) {
        closePalette();
      } else if (modalClose) {
        closeModal(null);
      } else if (!el.tokensModal.classList.contains("hidden")) {
        closeTokens();
      } else if (!el.planModal.classList.contains("hidden")) {
        closePlan();
      } else if (!el.storagePop.hidden) {
        toggleStorage(false);
      } else if (!el.suggest.classList.contains("hidden")) {
        hideSuggest();
      } else if (!el.searchResults.classList.contains("hidden")) {
        hideSearch();
      } else {
        closeSidebar();
      }
    }
  });

  window.addEventListener("hashchange", route);
  window.addEventListener("resize", () => {
    hideSearch();
    hideSuggest();
    if (window.innerWidth <= 1180 && state.inspectorOpen) state.inspectorOpen = false;
    applyLayout();
    if (window.innerWidth > 900) closeSidebar();
  });
  window.addEventListener("focus", async () => {
    if (!state.me) return;
    refreshSidebar();
    if (
      state.mode === "note" &&
      state.current &&
      !state.dirty &&
      !state.saving &&
      document.activeElement !== el.editor
    ) {
      try {
        const data = await api(`/api/notes/${encodePath(state.current.note.path)}`);
        if (state.current && data.note.mtime > state.current.note.mtime && !state.dirty) {
          state.current = data;
          state.savedAt = Number(data.note.mtime) || 0;
          el.editor.value = data.note.content;
          el.preview.innerHTML = data.html;
          updateCrumbs(data.note.path);
          updateInspector(data);
          updateStatus();
        }
      } catch {
        /* ignore */
      }
    }
  });
  window.addEventListener("beforeunload", (event) => {
    if (state.dirty || unsaved.size) {
      event.preventDefault();
      event.returnValue = "";
    }
  });
  document.addEventListener("visibilitychange", () => {
    if (document.visibilityState === "hidden" && state.dirty) saveNow();
  });
}

init();
