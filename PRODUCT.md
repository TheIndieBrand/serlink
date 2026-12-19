# Product

<!-- impeccable:product-schema 1 -->

## Platform

web

## Users

- El autor de SerLink, que lo usa como su segundo cerebro personal.
- Sus agentes de IA (Claude y otros), que leen y escriben notas por MCP y por la API.
- La comunidad de IA de The Indie Brand y sus amigos, cada uno con su propio cerebro separado.

Lo usan en PC durante ratos largos (escribir, repasar, conectar notas) y en el móvil para consultas y apuntes rápidos.

## Product Purpose

Un segundo cerebro en Markdown, autohospedado. Cada cuenta tiene su cerebro: notas `.md` normales en disco, una interfaz web, una API HTTP y un servidor MCP para agentes. Éxito: que la persona y sus agentes compartan la misma memoria, que sea agradable volver a ella cada día y que las notas sigan siendo suyas.

## Positioning

Un cerebro que comparten una persona y sus agentes de IA, con el mismo acceso a las mismas notas, sin formato propietario y sin servicios de terceros para guardar el contenido. Si alguien se quiere ir, sus notas ya están ahí.

## Operating Context

- Editor Markdown con vista dividida, vista previa en vivo y autoguardado.
- Wikilinks `[[Nota]]` con autocompletado, enlaces entrantes y enlaces pendientes.
- Etiquetas, búsqueda, paleta de comandos (Ctrl+K), notas diarias y vista de recientes.
- Grafo de notas y enlaces.
- Tokens de API por cuenta y una guía para agentes en `/agent.txt`.
- Las notas del sistema (`Sistema/Protocolo IA`, `Sistema/Convenciones`) marcan cómo escriben los agentes.

## Capabilities and Constraints

- Servidor Rust (Axum) que incrusta `web/` en el binario: cualquier cambio en la web requiere recompilar.
- Front-end en HTML, CSS y JS sin framework ni bundler (`web/index.html`, `web/app.css`, `web/app.js`, `web/graph.js`).
- Login con Discord a través de `login.theindiebrand.es`.
- Interfaz en español.
- Privado y autohospedado: no se cargan fuentes ni scripts de terceros.

## Brand Commitments

- Nombre: SerLink, siempre con S y L mayúsculas.
- Pertenece al ecosistema The Indie Brand.
- Compromiso visual del usuario: el grafo debe sentirse como una galaxia.

## Evidence on Hand

- Notas de ejemplo en `vault/` (Inicio, Sistema, Plantillas).
- Logo actual en el sprite SVG de `web/index.html` e `web/icon.svg`.
- No hay capturas, testimonios ni cifras de uso; no inventarlas.

## Product Principles

1. Las notas son del usuario: texto plano, portables, sin encierro.
2. Persona y agentes son ciudadanos iguales del cerebro.
3. Un sitio al que apetece volver cada día, también en sesiones largas.
4. Rápido y ligero: sin dependencias externas en el navegador.
