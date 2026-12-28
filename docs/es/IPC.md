# Protocolo IPC (v1)

> [English](../IPC.md) · [Português (Brasil)](../pt-BR/IPC.md) · **Español**

Archivos JSON UTF-8 intercambiados entre `addon/main.lua` y `MatchRecorderCore.dll` en
`UNI2-IM/Addons/MatchRecorder/ipc/`. `host.json` se escribe atómicamente (temporal + rename);
`state.json` lo escribe Lua vía `uni2.fs.write` y la DLL ignora lecturas parciales (solo guarda el
stamp del archivo tras parsear JSON válido, reintentando cada 50 ms).

- `state.json` — escrito por **Lua** (eventos y comandos al instante; heartbeat de estado cada ~1 s).
- `host.json` — escrito por la **DLL** (cada ~1 s en reposo, o inmediatamente cuando algo cambia; las
  publicaciones periódicas están separadas por al menos 1 s; los cambios de estado/evento/comando
  marcan dirty).

Lua considera al host vivo solo si `updated_epoch` de la DLL tiene menos de **4 s**
(`host_is_fresh()`). La DLL considera viva la sesión Lua si `state.json` se renovó dentro de
**20 s** (durante la captura) y emite `ack_event` para confirmar eventos procesados.

Para reducir I/O y uso de CPU, Lua solo relee `host.json` cada ~500 ms (e inmediatamente después de
enviar un evento/comando), y la DLL solo relee `state.json` cuando cambian el tamaño o el mtime del
archivo (`GetFileAttributesExW`).

---

## `state.json` (Lua → DLL)

| Campo | Tipo | Descripción |
|---|---|---|
| `proto` | int | `1` |
| `session` | string | `<epoch>-<aleatorio>` generado al cargar el complemento |
| `seq` | int | Se incrementa en cada escritura de estado |
| `rev` | int | Se incrementa cuando cambian ajustes/eventos/comandos |
| `time_ms` | int | Tiempo de Lua en ms |
| `clock` | number | Reloj del juego (`uni2.clock()`) en segundos |
| `epoch` | int | Unix time (s) de la última escritura |
| `scene` | int | Escena actual del juego (`GameOffsets`) |
| `scene_frames` | int | Fotogramas en la escena actual |
| `in_match` | bool | En partida |
| `online` | bool | En contexto en línea |
| `spectating` | bool | Espectador (no se graba) |
| `training` | bool | Entrenamiento (no se graba) |
| `phase` | string | Fase local de Lua (`idle`, `armed`, `recording`, `ending`) |
| `job` | string | Job/sesión activo (id `YYYYMMDD-HHMMSS`) o vacío |
| `active` | object | `{job, phase, offline, match_index, match_active, started_clock, ended_clock, rep_name}` |
| `events` | object | Mapa `id -> evento` aún no confirmado (ver abajo) |
| `cmd` | object | Comando pendiente `{seq, name, arg}` o vacío `{}` |
| `settings` | object | `{enabled, format, encode, crf, tail_sec, output_dir, hud, quality, fps, language}` |

### Eventos (`events`)

Cada evento tiene `id` (int creciente), `type`, `job`, `clock`, `time` (Unix s) y `payload`. Lua
elimina los eventos con `id <= host.ack_event` cuando `host.lua_session == state.session`.

| `type` | `payload` | Acción de la DLL |
|---|---|---|
| `prepare` | `{offline, local_side}` | Inicia la captura de una **serie** (`kind=match`). Si ya hay captura activa de otro job, finaliza la anterior antes ("nueva serie iniciada"). Si el mismo job ya está activo, solo actualiza `offline` si hace falta. |
| `started` | `{offline, match_index, start_clock, fallback}` | Marca el inicio de una partida/rematch más dentro de la misma captura (`matchesStarted`, `match_index`); no reinicia el vídeo. |
| `ended` | `{job, offline, match_index, ending, winner, local_side, chara, chara_name, steam_id, rep_name, rep_bytes, save_error, no_capture}` | Fin de una partida de la serie: adjunta el `.rep` (si lo hay) a la lista de la captura y actualiza `matchesEnded`. **No termina la captura.** Si el job no está activo, cae en el flujo `replay_only`. |
| `finish` | `{reason, match_index}` | Termina la serie: detiene la captura activa y finaliza el vídeo + todos los `.rep` adjuntos. |
| `abort` | `{reason}` | Cancela una preparación que nunca llegó a ser partida (descarta la captura, sin job final). |
| `shutdown` | `{}` | Apagado del complemento/juego (finaliza la captura activa). |

Notas:

- Los eventos de más de `8 s` (`time` respecto al reloj local) se tratan como *stale* y se ignoran
  (excepto `ended`, que aún intenta copiar el `.rep`).
- `no_capture=true` en `ended` (p. ej. complemento cargado a mitad de partida, sin `prepare`) copia
  el `.rep` como `replay_only` en la carpeta propia del replay.
- `offline=true` + `rep_name` vacío en `ended`: solo cuenta la partida (sin `.rep`); en
  `replay_only`, un `ended` fuera de línea sin `.rep` se ignora.
- Un `save_error` no vacío se registra en el job; el `.rep` solo se copia si existe y tiene tamaño
  > 0.
- En el flujo en línea, Lua guarda el replay con
  `uni2.replay.save_record(record, "MR-"..job_id, "", "")`; todos los `.rep` de la misma serie usan
  la misma etiqueta `MR-<job>` (el juego genera nombres distintos por partida con timestamp + número
  de partida).

### Comandos (`cmd`)

| `name` | `arg` | Efecto | Respuesta (`cmd_result`, inglés por defecto) |
|---|---|---|---|
| `test` | `""` | Captura de prueba de 5 s (job `test-YYYYMMDD-HHMMSS`, archivo `capture_test_*` en la raíz de la carpeta de salida) | `ok=true`, `Capture test started (5 s)` |
| `open_folder` | `""` | Abre la carpeta de salida en el gestor | `ok=true`, `Folder opened: <ruta>` |
| otro | — | — | `ok=false`, `Unknown command: <nombre>` |

Las respuestas las localiza la DLL según `settings.language` (`en`, `pt-BR` o `es`); en español, por
ejemplo: `Prueba de captura iniciada (5 s)`, `Carpeta abierta: <ruta>`, `Comando desconocido:
<nombre>`. Lua envía un `seq` creciente y empareja `cmd_result` por `seq`.

---

## `host.json` (DLL → Lua)

| Campo | Tipo | Descripción |
|---|---|---|
| `proto` | int | `1` |
| `host_pid` | int | PID del proceso (juego) |
| `host_version` | string | Versión nativa (`1.3.0`) |
| `updated_epoch` | number | Unix time de la última actualización (freshness ≤ 4 s) |
| `updated_mono` | number | Tiempo monotónico interno |
| `lua_session` | string | `session` del `state.json` más reciente leído por la DLL |
| `ack_event` | int | Mayor `id` de evento procesado |
| `cmd_seq` | int | `seq` del último comando procesado |
| `cmd_result` | object/null | `{seq, ok, message, at}` del último comando |
| `state` | string | `idle`, `capturing`, `encoding` o `test` |
| `status_text` | string | Texto corto para la UI (`Waiting for match`, `Recording online series`, `Recording offline match`, ...; traducido según el idioma) |
| `detail` | string | Detalle (p. ej. `Match 2 - 1 replay(s)` o `Job <id>`) |
| `active_job` | string/null | Job en captura/finalización |
| `capture_elapsed` | number | Segundos desde el inicio de la captura activa |
| `active_matches` | int | Partidas iniciadas en la captura activa |
| `active_reps` | int | Replays adjuntos a la captura activa |
| `active_offline` | bool | La captura activa es fuera de línea |
| `output_dir` | string | Carpeta de salida efectiva (ruta mostrable) |
| `jobs` | array | Hasta 12 jobs recientes (en curso, pruebas y terminados) |
| `last_error` | string | Último error relevante (vacío si no hay) |
| `host_config` | object | `{geometry, offset, audio, audio_only_game, audio_fallback, encoder}` |

`status_text`, `detail`, `cmd_result.message`, `last_error`, `title`/`error`/`note` de los jobs y
los valores de `host_config` se emiten en el idioma seleccionado en `state.json.settings.language`
(inglés por defecto; `pt-BR` y `es` soportados).

### Job en `jobs[]`

Campos: `job`, `kind` (`match`/`test`), `status` (`recording`, `ending`, `ok`, `partial`, `failed`,
`replay_only`), `title`, `video`, `rep`, `folder`, `duration`, `size`, `format`, `encode`, `crf`,
`created_epoch`, `finished_epoch`, `ending`, `winner`, `chara_name`, `error`, `note`, `rep_name`,
`rep_bytes`, `offline`, `matches`, `rep_count`, `reps[]` (`{name, path, rep_name, match_index,
ending, winner, chara_name, rep_bytes, offline}`), `profile`, `out_width`, `out_height`.

- `ok`: vídeo final y todos los `.rep` esperados copiados (en línea), o vídeo final generado (fuera
  de línea).
- `partial`: vídeo final generado, pero algún `.rep` esperado no se encontró/copió.
- `failed`: ni vídeo ni `.rep`.
- `replay_only`: solo `.rep` recuperado (sin vídeo).
- `folder`: carpeta de la serie (o del replay, en `replay_only`); para `kind=test`, la propia
  carpeta de salida.
- `note`: avisos localizados (p. ej. `audio from default device (not isolated per process)` /
  `audio del dispositivo predeterminado (no aislado por proceso)`, `recovered after controller
  restart` / `recuperado tras reiniciar el controlador`, `no audio track` / `sin pista de audio`).

### `host_config`

| Campo | Ejemplo (inglés) | Descripción |
|---|---|---|
| `geometry` | `backbuffer` | Origen del vídeo (backbuffer D3D9) |
| `offset` | `0,0` | Offset (sin uso en el backbuffer) |
| `audio` | `hook mmdevapi (game only)` o `WASAPI process loopback (game only)` | Modo de audio activo en el SO (localizado) |
| `audio_only_game` | `true` | Si la captura de audio está aislada al proceso del juego |
| `audio_fallback` | `default device loopback` | Fallback de Windows si el process loopback falla (localizado) |
| `encoder` | `internal libx264` | Encoder embebido (localizado) |

---

## Ajustes (`state.json.settings` ↔ `[MatchRecorder]` en el mod)

| Campo JSON | Clave INI | Predeterminado | Valores |
|---|---|---|---|
| `enabled` | `Enabled` | `true` | bool |
| `format` | `Format` | `mp4` | `mp4` / `mkv` |
| `encode` | `Encode` | `copy` | `copy` (copia rápida) / `encode` (recodificar) |
| `crf` | `Crf` | `20` | 14–32 (solo se usa con `Encode=encode` en la exportación) |
| `tail_sec` | `TailSec` | `0` | Siempre `0` en el protocolo actual (la serie solo termina con `finish`) |
| `output_dir` | `OutputDir` | `""` | Vacío = predeterminado del SO; acepta `~`, ruta relativa/absoluta |
| `hud` | `Hud` | `true` | Mostrar el icono REC en el HUD (fijo, centrado sobre el GRD) |
| `quality` | `Quality` | `leve` | `leve` (720p, superfast, CRF 20) / `equilibrado` (720p, veryfast, CRF 19) / `alto` (nativa, veryfast, CRF 18) |
| `fps` | `Fps` | `60` | `30` o `60` |
| `language` | `Language` | `en` | `en` / `pt-BR` / `es` — idioma de la UI y de los mensajes nativos |

La carpeta de salida predeterminada es `~/Videos/UNI2-Recordings` en Wine
(`Z:\home\<USER>\Videos\UNI2-Recordings`) y `%USERPROFILE%\Videos\UNI2-Recordings` (vía
`CSIDL_MYVIDEO`) en Windows.
