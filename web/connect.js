// "Permitir": an app or an AI asked for its own token with /?connect=CODE.

const raw = new URLSearchParams(location.search).get("connect") || "";
export const CONNECT = /^[A-Za-z]{4}-?[A-Za-z]{4}$/.test(raw) ? raw.toUpperCase() : "";

export async function handleConnect({ api, el, escapeHtml, closeModal, toast }) {
  if (!CONNECT) return false;
  const clean = () => history.replaceState(null, "", location.pathname + location.hash);
  let request;
  try {
    request = await api(`/api/connect/${CONNECT}`);
  } catch (error) {
    clean();
    toast(error.message, "error", 7000);
    return false;
  }
  clean();
  const name = escapeHtml(request.name);
  const show = (html) => {
    el.modalRoot.innerHTML = `<div class="modal-backdrop"><div class="modal" role="dialog" aria-modal="true" aria-labelledby="connect-title">${html}</div></div>`;
    return el.modalRoot.querySelector(".modal");
  };
  const modal = show(`
    <h2 id="connect-title">¿Dar acceso a «${name}»?</h2>
    <p class="modal-hint">Podrá leer, escribir y borrar en tus cerebros y en lo que te hayan compartido. Le quitas el acceso cuando quieras en Tokens.</p>
    <p class="connect-code"><span>Código de la petición</span><strong>${escapeHtml(request.user_code)}</strong></p>
    <p class="connect-note${request.same_network ? "" : " warn"}">${
      request.same_network
        ? "Permítelo solo si lo has pedido tú y el código es el mismo que te enseña."
        : "Lo piden desde otra conexión a internet. Es normal con una IA en la nube, pero si te han mandado este enlace, no lo permitas."
    }</p>
    <div class="modal-actions">
      <button type="button" class="btn ghost" data-answer="no">No permitir</button>
      <button type="button" class="btn primary" data-answer="yes">Permitir</button>
    </div>`);
  modal.querySelectorAll("[data-answer]").forEach((button) => {
    button.addEventListener("click", async () => {
      modal.querySelectorAll("button").forEach((b) => (b.disabled = true));
      try {
        const result = await api(`/api/connect/${CONNECT}`, {
          method: "POST",
          body: { allow: button.dataset.answer === "yes" },
        });
        if (!result.allowed) {
          closeModal();
          toast("No se ha dado acceso", "info");
          return;
        }
        const done = show(
          result.confirm_code
            ? `<h2 id="connect-title">Falta un paso</h2>
               <p class="modal-hint">Dale este código a «${name}» para terminar. No se lo des a nadie más.</p>
               <p class="connect-code"><span>Código de confirmación</span><strong>${escapeHtml(result.confirm_code)}</strong></p>
               <div class="modal-actions"><button type="button" class="btn primary" data-done>Hecho</button></div>`
            : `<h2 id="connect-title">Acceso concedido</h2>
               <p class="modal-hint">Ya puedes volver a «${name}»: se conecta solo en unos segundos.</p>
               <div class="modal-actions"><button type="button" class="btn primary" data-done>Entendido</button></div>`
        );
        done.querySelector("[data-done]").addEventListener("click", () => closeModal());
        done.querySelector("[data-done]").focus();
      } catch (error) {
        closeModal();
        toast(error.message, "error", 7000);
      }
    });
  });
  // Focus the safe answer: Enter by reflex must not grant access.
  modal.querySelector('[data-answer="no"]').focus();
  return true;
}
