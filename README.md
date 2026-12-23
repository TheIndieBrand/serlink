# SerLink

Tu segundo cerebro en Markdown, autohospedado. Cada cuenta de **The Indie Brand** tiene su propio cerebro: notas `.md` normales en disco, una interfaz web, una API HTTP y un servidor MCP para agentes de IA.

Sin base de datos de notas, sin formato propietario y sin depender de servicios de terceros para guardar el contenido. Si algún día quieres irte, tus notas ya están ahí.

```
data/
├── serlink.db            # cuentas y tokens (SQLite)
└── users/
    └── 123456789012345678/
        └── vault/        # las notas de esa cuenta
            ├── Inicio.md
            ├── Diario/
            └── Proyectos/
```

## Qué incluye

- **Multiusuario real**: cada cuenta ve solo su cerebro, con permisos completos dentro de él.
- **Login con Discord** a través de `login.theindiebrand.es` (cookie compartida en `.theindiebrand.es`).
- **Tokens de API** por cuenta, creados desde la web, mostrados una sola vez y guardados hasheados.
- **Editor Markdown** con vista dividida, previsualización en vivo y autoguardado.
- **Wikilinks** `[[Nota]]` con autocompletado, backlinks y enlaces pendientes.
- **Etiquetas** `#etiqueta` y frontmatter (`tags`, `aliases`, `title`).
- **Notas diarias** a partir de una plantilla, con enlaces al día anterior y siguiente.
- **Grafo** interactivo de conexiones (zoom, arrastre, filtro y clic para abrir).
- **Búsqueda** en títulos y contenido, paleta de comandos y vista de recientes.
- **Árbol de carpetas** real: lo que ves es lo que hay en el disco.
- **API HTTP** y **servidor MCP** para que una IA lea y escriba en el cerebro de su dueño.
- **Watcher** del sistema de archivos: si editas una nota por fuera, el índice se actualiza.
- Un solo binario: el frontend va embebido, no hay build de JavaScript.

## Inicio rápido

Requisitos: [Rust](https://rustup.rs) 1.85 o superior (edition 2024), o Docker.

```bash
git clone <tu-repo> serlink
cd serlink
cargo build --release
SERLINK_LOGIN_URL=https://login.theindiebrand.es \
  ./target/release/serlink serve --data-dir ./data --bind 127.0.0.1:8787
```

Abre <http://127.0.0.1:8787> y entra con Discord. La primera vez cada cuenta arranca con un cerebro vacío; crea su primera nota desde la web o con la API.

También puedes instalarlo en el sistema:

```bash
cargo install --path .
serlink serve --data-dir ~/serlink-data
```

Subcomandos útiles:

```bash
serlink serve                    # servidor web + API + /mcp
serlink mcp --user <id>          # MCP por stdio para el cerebro de una cuenta
serlink init                     # crea la base de datos y el directorio de datos
serlink info                     # muestra configuración, cuentas y tokens
```

### Desarrollo sin el login real

El servidor necesita validar la cookie `session` contra un servidor de login. Para probar en local puedes apuntar a un mock:

```bash
SERLINK_LOGIN_URL=http://127.0.0.1:9797 \
  ./target/debug/serlink serve --data-dir ./data
```

El mock solo tiene que responder `GET /me` con `{ "id": "...", "name": "...", "avatar_url": "..." }` cuando recibe `Cookie: session=...`, y `401` cuando no. También puedes copiar una cookie `session` real de `login.theindiebrand.es` a `localhost` desde las herramientas del navegador.

## Cerebros y cuentas

- El `id` de la cuenta lo devuelve el servidor de login y se usa como nombre de carpeta (`data/users/{id}/vault`).
- No se migran datos de versiones anteriores de un solo usuario: cada cuenta empieza vacía.
- La base de datos SQLite solo guarda cuentas, metadatos mínimos y tokens; las notas siguen siendo archivos.
- Los índices de los cerebros se mantienen en memoria con límite (`SERLINK_MAX_BRAINS`) y caducidad por inactividad (`SERLINK_BRAIN_TTL`).

### Varios cerebros y compartir (Plus)

- Cada cuenta tiene su cerebro principal y, con Plus, hasta 20 más (`data/users/{id}/brains/{b…}/vault`). El espacio se cuenta por cuenta, sumando todos.
- Se puede compartir un cerebro entero, una carpeta o una sola nota: en público (cualquiera con el enlace `/?brain=s…` lo lee sin cuenta), por invitación (enlace de un solo uso que caduca en 7 días, para leer o editar) o las dos cosas.
- Quien abre una parte compartida solo ve esa parte: los enlaces a notas de fuera se muestran como texto y los adjuntos de fuera no se sirven.
- Una nota puede unir su cerebro con otro: en el grafo aparecen los dos.
- Una IA (token o MCP) no escribe en algo público salvo que quien lo publicó lo permita. Publicar, invitar y unir solo se hace desde la web.
- Si Plus caduca no se borra nada: lo compartido se pausa y los cerebros extra quedan en solo lectura hasta renovar.
- `/{nombre}` o `/{id}` enseña la constelación de la cuenta (una imagen sin texto de las notas, `/c/{id}.png`) a quien pegue el enlace en Discord o en un chat, y redirige a la portada o al cerebro público. Se puede apagar.

## El vault

Todo es Markdown. Puedes abrir la carpeta con Obsidian, Vim, VS Code o `git`, y SerLink lo respetará.

### Frontmatter

```markdown
---
title: Mi nota
tags:
  - proyecto
  - ideas
aliases:
  - otro nombre
date: 2026-12-11
---

# Mi nota

Contenido con [[Otra nota]] y #etiqueta.
```

- `title` es opcional: si falta, se usa el nombre del archivo (sin `.md`).
- `tags` acepta lista o cadena separada por comas.
- `aliases` permite que los wikilinks resuelvan por nombre alternativo.

### Enlaces

- `[[Nota]]`, `[[Carpeta/Nota]]` y `[[Nota|texto visible]]`.
- Si la nota no existe, el enlace se marca como pendiente y se puede crear con un clic.
- Los enlaces Markdown normales a otras notas también se resuelven.
- Al renombrar una nota **no** se reescriben los enlaces existentes (igual que en Obsidian por defecto). Hazlo desde la interfaz o revisa los backlinks antes.

### Notas diarias

Las notas diarias viven en `Diario/YYYY-MM-DD.md` (configurable con `SERLINK_DAILY_DIR`). Si existe `Plantillas/Diario.md`, se usa como plantilla con estos marcadores:

- `{{date}}` → fecha en formato `YYYY-MM-DD`
- `{{prev_link}}` → enlace a la nota del día anterior
- `{{next_link}}` → enlace a la nota del día siguiente

## Interfaz

| Acción | Atajo |
| --- | --- |
| Paleta de comandos / buscar notas | `Ctrl K` (o `Ctrl P`) |
| Guardar ahora | `Ctrl S` |
| Alternar edición / vista previa | `Ctrl E` |
| Nueva nota | `Alt N` |
| Autocompletar wikilink | escribe `[[` |
| Cerrar paleta, modal o sugerencias | `Esc` |
| Indentar en el editor | `Tab` |

La barra lateral izquierda tiene búsqueda, recientes, grafo, nota diaria, árbol y etiquetas. Abajo están tu cuenta y el gestor de **Tokens**. El panel derecho muestra backlinks, enlaces salientes, etiquetas y metadatos de la nota abierta.

En móvil la barra lateral y el panel derecho se abren como capas; el botón de menú está arriba a la izquierda.

## IA: MCP y API

Hay dos formas de conectar un agente:

1. **MCP por stdio** (recomendado para Claude Desktop, OpenCode, Codex, etc.). El agente arranca `serlink mcp` y habla directamente con el cerebro, sin red.
2. **HTTP JSON-RPC** en `POST /mcp`, autenticado con un token de la cuenta. Útil para agentes remotos o integraciones propias.

### Configurar MCP por stdio

Necesitas el `id` de la cuenta (lo muestra `serlink info`) y acceso de lectura/escritura a `data/`. El proceso se ejecuta en la misma máquina que el servidor.

Con OpenCode (`opencode.jsonc`):

```jsonc
{
  "$schema": "https://opencode.ai/config.json",
  "mcp": {
    "servers": {
      "serlink": {
        "type": "local",
        "command": [
          "serlink", "mcp",
          "--user", "123456789012345678",
          "--data-dir", "/var/lib/serlink/data"
        ],
        "protocol": "legacy"
      }
    }
  }
}
```

Con Claude Desktop (`claude_desktop_config.json`):

```json
{
  "mcpServers": {
    "serlink": {
      "command": "/usr/local/bin/serlink",
      "args": [
        "mcp",
        "--user", "123456789012345678",
        "--data-dir", "/var/lib/serlink/data"
      ]
    }
  }
}
```

Si solo hay una cuenta en la base de datos, `--user` es opcional. Si hay varias, el comando te lista las disponibles.

### Herramientas MCP

| Herramienta | Para qué sirve |
| --- | --- |
| `list_notes` | Listar notas, opcionalmente por carpeta |
| `search_notes` | Buscar por texto en títulos y contenido |
| `read_note` | Leer una nota completa |
| `write_note` | Crear o reemplazar una nota entera |
| `append_note` | Añadir al final (crea la nota si no existe) |
| `create_note` | Crear una nota nueva; falla si ya existe |
| `delete_note` | Borrar; exige `confirm: true` |
| `move_note` | Mover o renombrar (no reescribe enlaces) |
| `get_backlinks` | Notas que enlazan a una nota |
| `daily_note` | Abrir o crear la nota diaria |
| `list_tags` | Etiquetas con su número de notas |
| `recent_notes` | Notas modificadas recientemente |
| `graph` | Nodos y enlaces del grafo |
| `vault_stats` | Resumen del cerebro y notas huérfanas |

### Tokens de API

Los tokens se crean desde la web, en **Tokens** (abajo a la izquierda). Puede haber hasta 20 por cuenta, uno por cada IA o aplicación, y se borran por separado. Cada uno se muestra una sola vez y el servidor guarda solo su hash. Una IA también puede pedir el suyo: llama a `POST /api/connect`, la persona abre el enlace y pulsa «Permitir», y la IA lo recoge en `POST /api/connect/token`. Si el navegador y la IA están en redes distintas hace falta además un código de 6 cifras, para que nadie consiga acceso mandando un enlace; eso necesita que el proxy envíe `X-Real-IP`. Cada token pertenece a la cuenta que lo creó y solo da acceso a su cerebro.

En la API y en MCP por HTTP se envían así:

```bash
Authorization: Bearer slk_...
# o
X-API-Key: slk_...
```

### Guía para agentes

`GET /agent.txt` (alias `/llms.txt`) devuelve una guía en texto plano, pública y sin secretos, pensada para dársela a un agente: URL base, autenticación, ejemplos de MCP por HTTP y stdio, lista actualizada de herramientas, API REST, formato de las notas, errores y límites.

```bash
curl -s https://serlink.theindiebrand.es/agent.txt
```

El agente puede leerla antes de tener token; luego solo necesita que le pases uno.

### MCP por HTTP

```bash
curl -s https://serlink.theindiebrand.es/mcp \
  -H "Authorization: Bearer $TOKEN" \
  -H "Content-Type: application/json" \
  -d '{"jsonrpc":"2.0","id":1,"method":"tools/list"}'
```

Llamar una herramienta:

```bash
curl -s https://serlink.theindiebrand.es/mcp \
  -H "Authorization: Bearer $TOKEN" \
  -H "Content-Type: application/json" \
  -d '{
    "jsonrpc": "2.0",
    "id": 2,
    "method": "tools/call",
    "params": {
      "name": "search_notes",
      "arguments": { "query": "proyecto" }
    }
  }'
```

### API HTTP

La misma API que usa la interfaz, útil para scripts:

| Método | Ruta | Descripción |
| --- | --- | --- |
| `GET` | `/api/me` | Cuenta autenticada, URLs de login/logout y método de acceso |
| `GET` | `/agent.txt` | Guía pública en texto plano para agentes (alias `/llms.txt`) |
| `GET` | `/api/tokens` | Tokens de la cuenta (sin el secreto) |
| `POST` | `/api/tokens` | Crear token `{ "name": "..." }`; devuelve el secreto una vez |
| `DELETE` | `/api/tokens/{id}` | Revocar un token de la cuenta (solo sesión web) |
| `DELETE` | `/api/tokens/current` | Revocar el propio token con el que se llama |
| `POST` | `/api/connect` | Una IA o aplicación pide acceso (sin token) |
| `GET`/`POST` | `/api/connect/{código}` | Ver la petición y permitirla o no (solo sesión web) |
| `POST` | `/api/connect/token` | Recoger el token cuando se ha permitido |
| `POST` | `/api/logout` | Devuelve la URL para cerrar sesión en el login |
| `GET` | `/api/list` | Lista de notas |
| `GET` | `/api/notes/{ruta}` | Nota + HTML + backlinks + enlaces |
| `PUT` | `/api/notes/{ruta}` | Guardar contenido `{ "content": "..." }` |
| `DELETE` | `/api/notes/{ruta}` | Borrar nota |
| `POST` | `/api/create` | Crear `{ "path": "Carpeta/Nota", "content": "..." }` |
| `POST` | `/api/rename` | Renombrar `{ "from": "...", "to": "..." }` |
| `POST` | `/api/render` | Renderizar Markdown sin guardar |
| `GET` | `/api/search?q=` | Buscar con fragmentos |
| `GET` | `/api/tag?q=` | Notas de una etiqueta |
| `GET` | `/api/recent` | Notas recientes |
| `POST` | `/api/daily` | Nota diaria (`{ "date": "2026-12-11" }` opcional) |
| `GET` | `/api/graph` | Grafo de nodos y enlaces |
| `GET` | `/api/tags` | Etiquetas |
| `GET` | `/api/stats` | Estadísticas |
| `GET` | `/api/files/{ruta}` | Imágenes y adjuntos referenciados |

Las rutas con carpetas se codifican por segmento: `Carpeta/Mi nota.md` → `Carpeta/Mi%20nota.md`.

## Configuración

Todas las variables se pueden pasar por entorno o como flags (`--data-dir`, `--bind`, `--daily-dir`).

| Variable | Por defecto | Descripción |
| --- | --- | --- |
| `SERLINK_DATA_DIR` | `./data` | Base de datos + un cerebro por cuenta |
| `SERLINK_BIND` | `127.0.0.1:8787` | Dirección de escucha |
| `SERLINK_LOGIN_URL` | `https://login.theindiebrand.es` | Servidor que valida la cookie `session` |
| `SERLINK_PUBLIC_URL` | — | URL pública fija para `/agent.txt`; si falta se deduce de la petición |
| `SERLINK_DAILY_DIR` | `Diario` | Carpeta de notas diarias dentro de cada cerebro |
| `SERLINK_NAME` | `SerLink` | Nombre visible de la instancia |
| `SERLINK_MAX_BRAINS` | `32` | Índices de cerebros en memoria a la vez |
| `SERLINK_BRAIN_TTL` | `3600` | Segundos de inactividad antes de descargar un índice |
| `SERLINK_FREE_MB` | `50` | Espacio por cuenta gratuita en MB; `0` lo deja sin límite |
| `SERLINK_PLUS_MB` | `1024` | Espacio por cuenta Plus en MB |
| `SERLINK_TBC_KEY` | — | Clave `tibk_…` de la [API de TBC](https://theindiebrand.es/docs/), para saber quién tiene Plus. Sin ella todas las cuentas son gratuitas |
| `SERLINK_PLUS_PLAN` | — | Id del plan; con él, la barra de espacio enlaza a la página de suscripción |
| `SERLINK_TBC_URL` | `https://theindiebrand.es/api/tbc` | Dirección de la API de TBC |
| `RUST_LOG` | `info` | Nivel de logs (`info,tower_http=warn`) |

La validación de sesión se cachea en memoria 60 segundos (y los rechazos 15 segundos). Si el servidor de login no responde, SerLink **falla cerrado**: devuelve `503` en vez de dejar pasar la petición.

## Despliegue

### Docker Compose

```bash
cp .env.example .env
mkdir -p data
docker compose up -d --build
```

El `docker-compose.yml` publica el puerto solo en `127.0.0.1:8787`; pon delante Nginx o Caddy para HTTPS. El contenedor corre con el UID/GID de tu usuario para poder escribir en `./data` (ajusta `SERLINK_UID`/`SERLINK_GID` si hace falta).

### systemd + Nginx

```bash
cargo build --release
sudo install -m 0755 target/release/serlink /usr/local/bin/serlink
sudo useradd --system --home /var/lib/serlink --shell /usr/sbin/nologin serlink
sudo mkdir -p /var/lib/serlink
sudo chown -R serlink:serlink /var/lib/serlink

sudo install -m 0644 deploy/serlink.service /etc/systemd/system/serlink.service
sudo systemctl daemon-reload
sudo systemctl enable --now serlink
sudo systemctl status serlink
```

El unit usa `--data-dir /var/lib/serlink/data` y lee variables opcionales de `/etc/serlink.env`. No hace falta configurar contraseñas ni tokens globales.

Nginx (`/etc/nginx/sites-available/serlink`):

```nginx
server {
    listen 80;
    server_name serlink.tudominio.com;
    return 301 https://$host$request_uri;
}

server {
    listen 443 ssl http2;
    server_name serlink.tudominio.com;

    ssl_certificate     /etc/letsencrypt/live/serlink.tudominio.com/fullchain.pem;
    ssl_certificate_key /etc/letsencrypt/live/serlink.tudominio.com/privkey.pem;

    client_max_body_size 64m;

    location / {
        proxy_pass http://127.0.0.1:8787;
        proxy_http_version 1.1;
        proxy_set_header Host $host;
        proxy_set_header X-Real-IP $remote_addr;
        proxy_set_header X-Forwarded-For $proxy_add_x_forwarded_for;
        proxy_set_header X-Forwarded-Proto $scheme;
    }
}
```

Hay una copia en `deploy/nginx.conf`. El certificado se puede emitir con `sudo certbot --nginx -d serlink.tudominio.com`.

### Copias de seguridad

Haz copia de todo `data/` (base de datos y cerebros), no solo de un vault:

```bash
sudo tar -czf "serlink-$(date +%F).tar.gz" -C /var/lib/serlink data
```

Para una copia incremental, restic o un repositorio git privado por cerebro funcionan bien. Evita editar la misma nota desde dos dispositivos a la vez sin sincronización.

## Seguridad

- Cada petición se resuelve contra la cuenta de la cookie `session` o del token; la ruta del vault se deriva de ese `id`, nunca de la URL.
- Los tokens se guardan hasheados (SHA-256) y se muestran una sola vez. Borrar el token corta el acceso de inmediato, y un token robado no puede crear otro.
- Si el servidor de login no responde, las peticiones autenticadas por cookie fallan con `503`; los tokens siguen funcionando.
- Las rutas se validan para impedir `..`, archivos ocultos y enlaces simbólicos fuera del cerebro.
- Las escrituras son atómicas (archivo temporal + rename).
- **Fase 1 sin cifrado**: las notas están en claro en el disco. Protege el servidor, limita el acceso SSH y haz copias de seguridad cifradas si hacen falta.
- Lo compartido se resuelve en el servidor en cada petición (nada se cachea en el cliente): un permiso retirado deja de valer al instante.
- El Markdown se sanea con `ammonia` y `/api/files` se sirve con `Content-Security-Policy: sandbox` y sin tipos ejecutables, porque ahora otras personas pueden leer tus notas.

### Privacidad y términos

`/privacidad` y `/terminos` (`web/privacidad.html` y `web/terminos.html`) describen la instancia de serlink.theindiebrand.es: responsable, proveedores, plazos y plan Plus. Si alojas la tuya para otras personas, sustitúyelas por las tuyas. Si cambia lo que se guarda o con quién se comparte, hay que actualizarlas con su fecha.

## Desarrollo

```bash
cargo test          # tests unitarios del índice, markdown, vault y base de datos
cargo build         # debug
cargo build --release
cargo clippy
cargo fmt
```

El frontend está en `web/` y se embebe en el binario con `include_dir` **en tiempo de compilación**. Si cambias `web/`, reconstruye antes de probar:

```bash
cargo build && ./target/debug/serlink serve --data-dir ./data
```

Para pruebas de integración locales, un mock de `/me` es suficiente (ver «Desarrollo sin el login real»).

## Límites conocidos

- Sin cifrado de contenido todavía (fase 2 pendiente).
- Renombrar o mover una nota no actualiza los enlaces que apuntan a ella.
- Sin edición colaborativa en tiempo real ni historial de versiones propio (usa git).
- El índice y la búsqueda viven en memoria: sobrado para decenas de miles de notas por cuenta, no para millones.
- El espacio por cuenta se limita con `SERLINK_FREE_MB` y `SERLINK_PLUS_MB`; aun así, conviene vigilar el disco del servidor.
- No hay aplicación móvil nativa; la web es responsive y se puede añadir a la pantalla de inicio desde el navegador.
- El protocolo MCP HTTP es JSON-RPC sin streaming (no SSE).

## Licencia

MIT.
