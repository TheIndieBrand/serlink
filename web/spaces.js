// Brains, shared parts, invitations, bridges and the public constellation.
// app.js owns notes and layout; this file owns everything about "where".

const params = new URLSearchParams(location.search);
export const BRAIN = /^(main|[bs][0-9a-f]{16})$/.test(params.get("brain") || "") ? params.get("brain") : "main";
export const INVITE = /^[0-9a-f]{48}$/.test(params.get("invite") || "") ? params.get("invite") : "";

const SCOPED = /^\/api\/(list|notes\/|create|rename|render|search|tags|tag|graph|stats|recent|daily|files\/|space|sync)/;

/** Add `brain=` to the calls that read or write notes. */
export function scoped(path) {
  if (BRAIN === "main" || !SCOPED.test(path)) return path;
  return `${path}${path.includes("?") ? "&" : "?"}brain=${BRAIN}`;
}

/** URL of the app opened on a brain or share, optionally on a note. */
export function brainUrl(ref, note = "") {
  const query = ref && ref !== "main" ? `/?brain=${ref}` : "/";
  return note ? `${query}#/note/${note.split("/").map(encodeURIComponent).join("/")}` : query;
}

let ctx = null;
let spaces = null;

export function setupSpaces(context) {
  ctx = context;
  const { $ } = ctx;
  $("#brain-btn").addEventListener("click", (event) => {
    event.stopPropagation();
    toggleBrainMenu();
  });
  document.addEventListener("pointerdown", (event) => {
    const pop = $("#brain-pop");
    if (!pop.hidden && !pop.contains(event.target) && !$("#brain-btn").contains(event.target)) toggleBrainMenu(false);
  });
  document.addEventListener("keydown", (event) => {
    if (event.key === "Escape" && !$("#brain-pop").hidden) {
      toggleBrainMenu(false);
      $("#brain-btn").focus();
    }
  });
  $("#btn-share").addEventListener("click", () => openShare());
}

export async function loadSpaces() {
  if (ctx.state.guest) {
    renderBrainButton();
    return null;
  }
  try {
    spaces = await ctx.api("/api/spaces");
  } catch {
    spaces = null;
  }
  renderBrainButton();
  return spaces;
}

export function isPlus() {
  return Boolean(spaces?.plus);
}

function space() {
  return ctx.state.space || {};
}

/** The whole of one of the user's own brains is open (not a share). */
export function ownBrain() {
  const current = space();
  return current.role === "owner" && current.kind === "brain" && Boolean(current.brain);
}

function renderBrainButton() {
  const { $ } = ctx;
  const current = space();
  const name = current.name || "Principal";
  $("#brain-name").textContent = name;
  const detail =
    current.role === "owner"
      ? current.kind === "brain"
        ? ""
        : "tuyo · compartido"
      : `de ${current.owner || "alguien"} · ${current.writable ? "edición" : "lectura"}`;
  $("#brain-detail").textContent = detail;
  $("#brain-detail").hidden = !detail;
  $("#brain-btn").setAttribute("aria-label", `Cerebro: ${name}${detail ? `, ${detail}` : ""}. Cambiar de cerebro`);
}

function toggleBrainMenu(open) {
  const { $ } = ctx;
  const pop = $("#brain-pop");
  const show = open ?? pop.hidden;
  if (show) renderBrainMenu();
  pop.hidden = !show;
  $("#brain-btn").setAttribute("aria-expanded", String(show));
  if (show) pop.querySelector("a, button")?.focus();
}

function renderBrainMenu() {
  const { $, escapeHtml } = ctx;
  const pop = $("#brain-pop");
  const current = BRAIN;
  const item = (ref, name, meta = "") => `
    <a class="brain-item${ref === current ? " current" : ""}" href="${brainUrl(ref)}"${ref === current ? ' aria-current="true"' : ""}>
      <span class="brain-dot" aria-hidden="true"></span>
      <span class="brain-item-name">${escapeHtml(name)}</span>
      ${meta ? `<span class="brain-item-meta">${escapeHtml(meta)}</span>` : ""}
    </a>`;
  const own = [item("main", "Principal"), ...(spaces?.brains || []).map((b) => item(b.ref, b.name, spaces.plus ? "" : "solo lectura"))];
  const joined = (spaces?.joined || []).map((s) =>
    item(s.ref, s.name, `${s.owner} · ${s.role === "edit" ? "edición" : "lectura"}`)
  );
  const mine = spaces?.shares || [];
  const actions = [];
  if (spaces?.plus) actions.push(`<button type="button" data-act="new"><svg><use href="#i-plus"></use></svg>Nuevo cerebro</button>`);
  else actions.push(`<button type="button" data-act="plus"><svg><use href="#i-spark"></use></svg>Más cerebros con Plus</button>`);
  if (space().role === "owner" && space().kind === "brain" && current !== "main") {
    actions.push(`<button type="button" data-act="rename"><svg><use href="#i-edit"></use></svg>Renombrar este cerebro</button>`);
    actions.push(`<button type="button" data-act="delete" class="danger"><svg><use href="#i-trash"></use></svg>Borrar este cerebro</button>`);
  }
  actions.push(`<button type="button" data-act="constellation"><svg><use href="#i-graph"></use></svg>Tu constelación pública</button>`);
  if (space().role && space().role !== "owner") {
    actions.push(`<button type="button" data-act="leave" class="danger"><svg><use href="#i-logout"></use></svg>Salir de «${escapeHtml(space().name)}»</button>`);
  }
  pop.innerHTML = `
    <p class="brain-group">Tus cerebros</p>
    ${own.join("")}
    ${joined.length ? `<p class="brain-group">Compartido contigo</p>${joined.join("")}` : ""}
    ${mine.length ? `<p class="brain-group">Lo que compartes</p>${mine
      .map((s) => item(s.id, s.name, `${s.brain_name}${s.public ? " · público" : ""}`))
      .join("")}` : ""}
    <div class="brain-actions">${actions.join("")}</div>`;
  pop.querySelectorAll("[data-act]").forEach((button) => {
    button.addEventListener("click", () => {
      toggleBrainMenu(false);
      brainAction(button.dataset.act);
    });
  });
}

async function brainAction(action) {
  const { api, toast, promptModal, confirmModal } = ctx;
  try {
    if (action === "plus") return ctx.openPlan();
    if (action === "constellation") return openConstellation();
    if (action === "new") {
      const name = await promptModal({
        title: "Nuevo cerebro",
        hint: "Un espacio aparte, con sus notas y su grafo. Puedes unirlo con los demás desde una nota.",
        placeholder: "Trabajo, Rol, Universidad…",
        confirm: "Crear",
      });
      if (!name) return;
      const brain = await api("/api/brains", { method: "POST", body: { name } });
      location.href = brainUrl(brain.ref);
      return;
    }
    if (action === "rename") {
      const name = await promptModal({ title: "Renombrar cerebro", value: space().name, confirm: "Guardar" });
      if (!name) return;
      await api(`/api/brains/${BRAIN}`, { method: "PATCH", body: { name } });
      ctx.state.space.name = name;
      await loadSpaces();
      toast("Cerebro renombrado", "ok");
      return;
    }
    if (action === "delete") {
      const typed = await promptModal({
        title: "Borrar este cerebro",
        hint: `Se borran todas sus notas y archivos, y lo que compartías desde él. No se puede deshacer. Escribe «${space().name}» para confirmarlo.`,
        placeholder: space().name,
        confirm: "Borrar para siempre",
      });
      if (!typed) return;
      await api(`/api/brains/${BRAIN}`, { method: "DELETE", body: { confirm: typed } });
      location.href = "/";
      return;
    }
    if (action === "leave") {
      const ok = await confirmModal({
        title: `Salir de «${space().name}»`,
        hint: "Dejarás de verlo. Para volver necesitarás otra invitación.",
        confirm: "Salir",
        danger: true,
      });
      if (!ok) return;
      await api(`/api/shares/${BRAIN}/members/${ctx.state.me.user.id}`, { method: "DELETE" });
      location.href = "/";
    }
  } catch (error) {
    toast(error.message, "error");
  }
}

/* ------------------------------------------------------------------ */
/* Share dialog                                                         */
/* ------------------------------------------------------------------ */

function shareTargets() {
  const note = ctx.state.mode === "note" ? ctx.state.current?.note?.path : "";
  const targets = [];
  if (note) targets.push({ path: note, label: "Esta nota", hint: "Solo esta nota. Sus enlaces a otras notas no se abren." });
  const folder = note?.includes("/") ? note.slice(0, note.lastIndexOf("/")) : "";
  if (folder) targets.push({ path: folder, label: `Carpeta ${folder.split("/").pop()}`, hint: "La carpeta entera, con sus subcarpetas." });
  targets.push({ path: "", label: "Todo el cerebro", hint: `Todo «${space().name || "Principal"}».` });
  return targets;
}

function existingShare(path) {
  const brain = BRAIN === "main" ? "main" : BRAIN;
  return (spaces?.shares || []).find((s) => s.brain === brain && s.path === path) || null;
}

let shareState = { path: null };

async function openShare() {
  const { el } = ctx;
  if (!ownBrain()) return;
  await loadSpaces();
  const targets = shareTargets();
  if (shareState.path === null || !targets.some((t) => t.path === shareState.path)) {
    shareState.path = targets.find((t) => existingShare(t.path))?.path ?? targets[0].path;
  }
  el.modalRoot.innerHTML = `
    <div class="modal-backdrop">
      <div class="modal share-modal" role="dialog" aria-modal="true" aria-labelledby="share-title">
        <header class="share-head">
          <h2 id="share-title">Compartir</h2>
          <button class="icon" type="button" data-close aria-label="Cerrar"><svg><use href="#i-x"></use></svg></button>
        </header>
        <div class="share-scope" role="radiogroup" aria-label="Qué compartir"></div>
        <p class="share-scope-hint"></p>
        <div class="share-body"></div>
      </div>
    </div>`;
  const backdrop = el.modalRoot.querySelector(".modal-backdrop");
  backdrop.addEventListener("click", (event) => {
    if (event.target === backdrop) ctx.closeModal();
  });
  backdrop.querySelector("[data-close]").addEventListener("click", () => ctx.closeModal());
  backdrop.addEventListener("keydown", (event) => {
    if (event.key === "Escape") ctx.closeModal();
  });
  renderShareScope(targets);
  await renderShareBody();
  backdrop.querySelector(".share-scope [aria-checked='true']")?.focus();
}

function renderShareScope(targets) {
  const { el, escapeHtml } = ctx;
  const scope = el.modalRoot.querySelector(".share-scope");
  scope.innerHTML = targets
    .map((t) => {
      const on = t.path === shareState.path;
      const shared = existingShare(t.path);
      return `<button type="button" role="radio" aria-checked="${on}" data-path="${escapeHtml(t.path)}">
        ${escapeHtml(t.label)}${shared ? `<span class="share-on">${shared.public ? "público" : "compartido"}</span>` : ""}
      </button>`;
    })
    .join("");
  el.modalRoot.querySelector(".share-scope-hint").textContent = targets.find((t) => t.path === shareState.path)?.hint || "";
  scope.querySelectorAll("button").forEach((button) => {
    button.addEventListener("click", async () => {
      shareState.path = button.dataset.path;
      renderShareScope(targets);
      await renderShareBody();
    });
  });
}

async function renderShareBody() {
  const { el, api, toast, escapeHtml } = ctx;
  const body = el.modalRoot.querySelector(".share-body");
  if (!body) return;
  if (!spaces?.plus) {
    body.innerHTML = `
      <div class="share-plus">
        <p>Publicar notas y cerebros, invitar a gente a leerlos o editarlos y unir cerebros es parte de <strong>SerLink Plus</strong>.</p>
        <button type="button" class="btn primary" data-plus><svg><use href="#i-spark"></use></svg>Ver Plus</button>
      </div>`;
    body.querySelector("[data-plus]").addEventListener("click", () => {
      ctx.closeModal();
      ctx.openPlan();
    });
    return;
  }
  const share = existingShare(shareState.path);
  if (!share) {
    body.innerHTML = `
      <p class="share-empty">Ahora solo lo ves tú.</p>
      <div class="share-start">
        <button type="button" class="btn" data-start="private">Invitar a gente</button>
        <button type="button" class="btn primary" data-start="public">Publicar con enlace</button>
      </div>`;
    body.querySelectorAll("[data-start]").forEach((button) => {
      button.addEventListener("click", async () => {
        try {
          await api("/api/shares", {
            method: "POST",
            body: { brain: BRAIN, path: shareState.path, public: button.dataset.start === "public" },
          });
          await loadSpaces();
          renderShareScope(shareTargets());
          await renderShareBody();
        } catch (error) {
          toast(error.message, "error");
        }
      });
    });
    return;
  }
  let people = { members: [], invites: [] };
  try {
    people = await api(`/api/shares/${share.id}`);
  } catch (error) {
    toast(error.message, "error");
  }
  const link = `${location.origin}${brainUrl(share.id)}`;
  const roleName = (role) => (role === "edit" ? "puede editar" : "puede leer");
  body.innerHTML = `
    <label class="switch-row">
      <input type="checkbox" data-toggle="public" ${share.public ? "checked" : ""}>
      <span><strong>Público</strong><small>Cualquiera con el enlace puede leerlo, sin cuenta.</small></span>
    </label>
    ${share.public ? `
      <div class="token-box share-link"><code>${escapeHtml(link)}</code><button type="button" class="btn" data-copy="${escapeHtml(link)}">Copiar</button></div>
      <label class="switch-row">
        <input type="checkbox" data-toggle="ai_write" ${share.ai_write ? "checked" : ""}>
        <span><strong>Las IA pueden escribir aquí</strong><small>Si está apagado, tus agentes solo pueden leer lo que es público, para que no publiquen nada por error.</small></span>
      </label>` : ""}
    <h3 class="share-h">Personas</h3>
    <ul class="people">
      <li class="person owner"><span>${escapeHtml(ctx.state.me?.user?.name || "Tú")}</span><small>propietario</small></li>
      ${people.members
        .map(
          (m) => `<li class="person"><span>${escapeHtml(m.name)}</span><small>${roleName(m.role)}</small>
            <button class="icon tiny" type="button" data-remove="${escapeHtml(m.user_id)}" aria-label="Quitar a ${escapeHtml(m.name)}"><svg><use href="#i-x"></use></svg></button></li>`
        )
        .join("")}
      ${people.invites
        .map(
          (i) => `<li class="person pending"><span>Invitación pendiente</span><small>${roleName(i.role)} · caduca ${new Date(i.expires_at * 1000).toLocaleDateString("es-ES", { day: "numeric", month: "short" })}</small>
            <button class="icon tiny" type="button" data-revoke="${escapeHtml(i.id)}" aria-label="Anular invitación"><svg><use href="#i-x"></use></svg></button></li>`
        )
        .join("")}
    </ul>
    <div class="invite-row">
      <span>Crear enlace de invitación</span>
      <button type="button" class="btn" data-invite="read">Para leer</button>
      <button type="button" class="btn" data-invite="edit">Para editar</button>
    </div>
    <div class="invite-out" hidden></div>
    <div class="share-foot"><button type="button" class="btn ghost danger-text" data-stop>Dejar de compartir</button></div>`;

  body.querySelectorAll("[data-copy]").forEach((button) => button.addEventListener("click", () => copy(button.dataset.copy, button)));
  body.querySelectorAll("[data-toggle]").forEach((input) => {
    input.addEventListener("change", async () => {
      try {
        await api(`/api/shares/${share.id}`, { method: "PATCH", body: { [input.dataset.toggle]: input.checked } });
        await loadSpaces();
        renderShareScope(shareTargets());
        await renderShareBody();
      } catch (error) {
        input.checked = !input.checked;
        toast(error.message, "error");
      }
    });
  });
  body.querySelectorAll("[data-invite]").forEach((button) => {
    button.addEventListener("click", async () => {
      try {
        const invite = await api(`/api/shares/${share.id}/invites`, { method: "POST", body: { role: button.dataset.invite } });
        const url = `${location.origin}/?invite=${invite.code}`;
        const out = body.querySelector(".invite-out");
        out.hidden = false;
        out.innerHTML = `<p>Mándaselo a una persona. Sirve una vez y caduca en 7 días.</p>
          <div class="token-box"><code>${escapeHtml(url)}</code><button type="button" class="btn primary" data-copy-invite>Copiar</button></div>`;
        out.querySelector("[data-copy-invite]").addEventListener("click", (event) => copy(url, event.currentTarget));
        const list = body.querySelector(".people");
        const li = document.createElement("li");
        li.className = "person pending";
        li.innerHTML = `<span>Invitación pendiente</span><small>${roleName(invite.role)} · nueva</small>`;
        list.appendChild(li);
      } catch (error) {
        toast(error.message, "error");
      }
    });
  });
  body.querySelectorAll("[data-remove]").forEach((button) => {
    button.addEventListener("click", async () => {
      try {
        await api(`/api/shares/${share.id}/members/${button.dataset.remove}`, { method: "DELETE" });
        await renderShareBody();
      } catch (error) {
        toast(error.message, "error");
      }
    });
  });
  body.querySelectorAll("[data-revoke]").forEach((button) => {
    button.addEventListener("click", async () => {
      try {
        await api(`/api/shares/${share.id}/invites/${button.dataset.revoke}`, { method: "DELETE" });
        await renderShareBody();
      } catch (error) {
        toast(error.message, "error");
      }
    });
  });
  body.querySelector("[data-stop]").addEventListener("click", async (event) => {
    const button = event.currentTarget;
    if (button.dataset.armed !== "1") {
      button.dataset.armed = "1";
      button.textContent = "Pulsa otra vez: nadie más podrá verlo";
      return;
    }
    try {
      await api(`/api/shares/${share.id}`, { method: "DELETE" });
      await loadSpaces();
      renderShareScope(shareTargets());
      await renderShareBody();
      toast("Ya no se comparte", "ok");
    } catch (error) {
      toast(error.message, "error");
    }
  });
}

async function copy(text, button) {
  try {
    await navigator.clipboard.writeText(text);
    const before = button.textContent;
    button.textContent = "Copiado";
    setTimeout(() => (button.textContent = before), 1400);
  } catch {
    ctx.toast("No se pudo copiar; selecciónalo a mano", "error");
  }
}

/* ------------------------------------------------------------------ */
/* Bridges: in the inspector, for the open note                         */
/* ------------------------------------------------------------------ */

export function renderBridges(path) {
  const { $, escapeHtml, api, toast } = ctx;
  const section = $("#bridges-section");
  if (!section) return;
  if (!ownBrain() || !path) {
    section.hidden = true;
    return;
  }
  section.hidden = false;
  const box = $("#bridges");
  if (!spaces?.plus) {
    box.innerHTML = `<p class="insp-note">Con Plus, una nota puede unir este cerebro con otro: en el grafo verás los dos juntos.</p>`;
    return;
  }
  const brain = BRAIN;
  const mine = (spaces.bridges || []).filter((b) => b.brain === brain && b.path === path);
  const used = new Set(mine.map((b) => b.target));
  const options = [
    ...(brain !== "main" ? [{ ref: "main", name: "Principal" }] : []),
    ...(spaces.brains || []).filter((b) => b.ref !== brain),
    ...(spaces.joined || []).map((s) => ({ ref: s.ref, name: `${s.name} (de ${s.owner})` })),
  ].filter((o) => !used.has(o.ref));
  box.innerHTML = `
    ${mine.length ? `<ul class="bridge-list">${mine
      .map(
        (b) => `<li><a href="${brainUrl(b.target)}">${escapeHtml(b.target_name)}</a>
          <button class="icon tiny" type="button" data-unbridge="${escapeHtml(b.id)}" aria-label="Deshacer unión con ${escapeHtml(b.target_name)}"><svg><use href="#i-x"></use></svg></button></li>`
      )
      .join("")}</ul>` : `<p class="insp-note">Esta nota no une con ningún otro cerebro.</p>`}
    ${options.length ? `<form class="bridge-form">
      <label class="sr-only" for="bridge-target">Cerebro</label>
      <select id="bridge-target">${options.map((o) => `<option value="${escapeHtml(o.ref)}">${escapeHtml(o.name)}</option>`).join("")}</select>
      <button class="btn" type="submit">Unir</button>
    </form>` : ""}`;
  box.querySelector(".bridge-form")?.addEventListener("submit", async (event) => {
    event.preventDefault();
    try {
      await api("/api/bridges", { method: "POST", body: { brain, path, target: $("#bridge-target").value } });
      await loadSpaces();
      renderBridges(path);
      toast("Unidos: lo verás en el grafo", "ok");
    } catch (error) {
      toast(error.message, "error");
    }
  });
  box.querySelectorAll("[data-unbridge]").forEach((button) => {
    button.addEventListener("click", async () => {
      try {
        await api(`/api/bridges/${button.dataset.unbridge}`, { method: "DELETE" });
        await loadSpaces();
        renderBridges(path);
      } catch (error) {
        toast(error.message, "error");
      }
    });
  });
}

/* ------------------------------------------------------------------ */
/* Constellation                                                        */
/* ------------------------------------------------------------------ */

async function openConstellation() {
  const { el, api, toast, escapeHtml } = ctx;
  await loadSpaces();
  const user = ctx.state.me?.user;
  if (!user || !spaces) return;
  const render = () => {
    const handle = spaces.handle || user.id;
    const url = `${location.origin}/${handle}`;
    const hidden = spaces.hide_constellation;
    el.modalRoot.innerHTML = `
      <div class="modal-backdrop">
        <div class="modal constellation-modal" role="dialog" aria-modal="true" aria-labelledby="const-title">
          <header class="share-head">
            <h2 id="const-title">Tu constelación</h2>
            <button class="icon" type="button" data-close aria-label="Cerrar"><svg><use href="#i-x"></use></svg></button>
          </header>
          <p class="modal-hint">Tu cerebro dibujado como una galaxia. Sale al pegar tu enlace en Discord o en cualquier chat. No muestra títulos ni texto de tus notas.</p>
          ${hidden ? `<div class="const-off">Está oculta: tu enlace lleva a la portada de SerLink.</div>` : `<img class="const-img" src="/c/${escapeHtml(user.id)}.png?t=${Date.now()}" alt="Tu cerebro como una galaxia de estrellas de colores" width="1200" height="630">`}
          <div class="token-box"><code>${escapeHtml(url)}</code><button type="button" class="btn" data-copy>Copiar</button></div>
          <form class="handle-form">
            <label for="handle-input">Tu nombre en el enlace</label>
            <div class="handle-row"><span>${escapeHtml(location.host)}/</span><input id="handle-input" type="text" value="${escapeHtml(spaces.handle || "")}" maxlength="32" autocomplete="off" spellcheck="false"><button class="btn" type="submit">Guardar</button></div>
          </form>
          <label class="switch-row">
            <input type="checkbox" data-hide ${hidden ? "" : "checked"}>
            <span><strong>Mostrar mi constelación</strong><small>Si la apagas, el enlace solo lleva a la portada.</small></span>
          </label>
        </div>
      </div>`;
    const backdrop = el.modalRoot.querySelector(".modal-backdrop");
    backdrop.addEventListener("click", (event) => {
      if (event.target === backdrop) ctx.closeModal();
    });
    backdrop.addEventListener("keydown", (event) => {
      if (event.key === "Escape") ctx.closeModal();
    });
    backdrop.querySelector("[data-close]").addEventListener("click", () => ctx.closeModal());
    backdrop.querySelector("[data-copy]").addEventListener("click", (event) => copy(url, event.currentTarget));
    backdrop.querySelector(".handle-form").addEventListener("submit", async (event) => {
      event.preventDefault();
      try {
        const result = await api("/api/profile", { method: "PUT", body: { handle: $input().value } });
        spaces.handle = result.handle;
        render();
        toast("Enlace actualizado", "ok");
      } catch (error) {
        toast(error.message, "error");
      }
    });
    backdrop.querySelector("[data-hide]").addEventListener("change", async (event) => {
      try {
        const result = await api("/api/profile", { method: "PUT", body: { hide_constellation: !event.target.checked } });
        spaces.hide_constellation = result.hide_constellation;
        render();
      } catch (error) {
        toast(error.message, "error");
      }
    });
    backdrop.querySelector("[data-close]").focus();
  };
  const $input = () => el.modalRoot.querySelector("#handle-input");
  render();
}

/* ------------------------------------------------------------------ */
/* Invitations                                                          */
/* ------------------------------------------------------------------ */

export async function handleInvite() {
  if (!INVITE) return false;
  const { el, api, escapeHtml, toast } = ctx;
  const clean = () => history.replaceState(null, "", location.pathname + location.hash);
  let invite;
  try {
    invite = await api(`/api/invites/${INVITE}`);
  } catch (error) {
    clean();
    toast(error.message, "error", 6000);
    return false;
  }
  if (invite.own) {
    clean();
    toast("Esta invitación es tuya: mándasela a otra persona", "info", 6000);
    return false;
  }
  const kind = { note: "la nota", folder: "la carpeta", brain: "el cerebro" }[invite.kind] || "";
  el.modalRoot.innerHTML = `
    <div class="modal-backdrop">
      <div class="modal" role="dialog" aria-modal="true" aria-labelledby="inv-title">
        <h2 id="inv-title">Te han invitado</h2>
        <p class="modal-hint">${escapeHtml(invite.owner)} te invita a ${invite.role === "edit" ? "leer y editar" : "leer"} ${kind} «${escapeHtml(invite.name)}». Aparecerá en tu selector de cerebros.</p>
        <div class="modal-actions">
          <button type="button" class="btn ghost" data-cancel>Ahora no</button>
          <button type="button" class="btn primary" data-accept>Aceptar</button>
        </div>
      </div>
    </div>`;
  el.modalRoot.querySelector("[data-cancel]").addEventListener("click", () => {
    clean();
    ctx.closeModal();
  });
  el.modalRoot.querySelector("[data-accept]").addEventListener("click", async () => {
    try {
      const result = await api(`/api/invites/${INVITE}`, { method: "POST" });
      location.href = brainUrl(result.ref);
    } catch (error) {
      clean();
      ctx.closeModal();
      toast(error.message, "error", 6000);
    }
  });
  el.modalRoot.querySelector("[data-accept]").focus();
  return true;
}
