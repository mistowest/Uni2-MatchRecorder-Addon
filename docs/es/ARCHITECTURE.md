# Arquitectura

> [English](../ARCHITECTURE.md) · [Português (Brasil)](../pt-BR/ARCHITECTURE.md) · **Español**

Match Recorder tiene dos partes que se ejecutan dentro del proceso del juego (`uni2.exe`), cargadas
por UNI2 Improvement Mod:

1. **`addon/main.lua`** — complemento Lua: UI en F1, HUD, detección de partidas en línea y fuera de
   línea, sesión continua entre rematches, eventos/comandos y `uni2.replay.save_record`.
2. **`MatchRecorderCore.dll`** — DLL nativa de 32 bits (Win32 x86) registrada como `Native` en
   `addon.ini`. Es el controlador, la captura de vídeo/audio y el encoder (FFmpeg/libx264
   estáticos).

Se comunican mediante dos archivos JSON en `UNI2-IM/Addons/MatchRecorder/ipc/` (`state.json` y
`host.json`). El protocolo se describe en [IPC.md](IPC.md).

```
┌────────────────────────────── uni2.exe (UNI2-IM) ──────────────────────────────┐
│                                                                                 │
│  addon/main.lua (UI, HUD, escenas, sesión, i18n)                                │
│    │  escribe ipc/state.json (eventos al instante + heartbeat ~1 s)             │
│    │  lee ipc/host.json (~500 ms, ack_event, cmd_result, jobs)                  │
│    │  guarda .rep mediante uni2.replay.save_record(record, "MR-"..job, "", "")  │
│    ▼                                                                             │
│  MatchRecorderCore.dll (MatchRecorderCore v1.3.0, API v7)                       │
│    Controller (hilo)                                                            │
│      ├─ lee state.json solo si cambian tamaño/mtime → ack_event                 │
│      ├─ aplica ajustes (incluido idioma) y ejecuta comandos: test, open_folder  │
│      ├─ timers: stop_at (prueba), stale (heartbeat), max capture                │
│      ├─ publica host.json (~1 s / inmediato si dirty), historial, last_error   │
│      │  (localizados mediante el catálogo i18n nativo: en / pt-BR / es)         │
│      └─ worker de finalización (hilo separado)                                  │
│    Recorder (captura)                                                           │
│      ├─ hook D3D9 Present (vtable[17], encadenado al Present del mod)           │
│      ├─ backbuffer → pool de staging → hilo de encode (LockRect + sws_scale)    │
│      ├─ reducción en GPU (StretchRect 720p) cuando el perfil lo pide            │
│      ├─ audio: Wine mmdevapi hook | Windows WASAPI process loopback             │
│      └─ libx264 (1 hilo) + AAC → work/<job>_<seq>_raw.mkv                       │
│    AudioCapture                                                                 │
│      ├─ Wine: vtable de IAudioRenderClient (mmdevapi.dll)                       │
│      └─ Windows: process loopback (target = PID actual) → fallback dispositivo  │
│                                                                                 │
└─────────────────────────────────────────────────────────────────────────────────┘
        │ finalización (worker)
        ▼
  ~/Videos/UNI2-Recordings/<serie>/<serie>.mp4|mkv  +  <replay de la partida>.rep ...   [o carpeta configurada]
```

---

## 1. Complemento Lua (`addon/main.lua`)

- **Fases locales**: `idle` → `armed` (sesión preparada) → `recording` (captura en curso; puede
  estar entre partidas esperando un rematch) → `ending` (serie terminada, esperando que la DLL
  finalice).
- **Sesión continua**: una sesión = un `job.id` (`YYYYMMDD-HHMMSS`) y una única captura. Cada partida
  de la sesión (incluidos los rematches) emite `started` con un `match_index` creciente. El final de
  cada partida emite `ended` (con el `.rep`, si lo hay) y **no** termina la captura. La sesión solo
  termina con `finish`.

### Localización (Lua)

- Todas las cadenas visibles están en la tabla `I18N` con tres bloques: `en` (predeterminado),
  `["pt-BR"]` y `es`. `normalize_language()` asigna `pt`, `pt_br`, `pt-br`, `es`, `es-es` a los
  códigos canónicos y cae en `en` para cualquier otro valor.
- `cfg.language` se lee de `[MatchRecorder] Language` (predeterminado `"en"`), se persiste con
  `update_setting("language", ...)` y se envía en `state.settings.language` para que el controlador
  nativo traduzca sus propios mensajes en el mismo idioma.
- `L(key, ...)` formatea la cadena traducida (fallback a `en`, luego a la clave). Los argumentos de
  formato ausentes se manejan con `pcall(string.format, ...)`.
- El selector de idioma está en F1 → Ajustes (English / Português (Brasil) / Español); cambiarlo
  actualiza la UI de inmediato y extiende la sección de configuración.

### En línea

- Eventos del host del mod (vía `uni2.on`):
  - `game_started` → si no hay sesión, crea una (`start_session` + `begin_match`); si hay una sesión
    en `recording` entre partidas, inicia la siguiente partida en la misma captura
    (`match_index+1`); si está en `ending`, solo crea una nueva sesión 0,3 s después de `finish`
    (evita duplicados).
  - `game_ended(report)` → guarda el replay con
    `uni2.replay.save_record(record, "MR-"..job_id, "", "")` (todos los replays de la serie usan la
    misma etiqueta; el juego genera nombres distintos por partida), emite `ended` con `match_index`,
    `ending`, `winner`, `chara`, `steam_id`, `rep_name`, etc., y mantiene la fase `recording` (la
    captura continúa).
  - Si `game_ended` llega sin una sesión activa (complemento cargado a mitad de partida), guarda el
    replay con `no_capture=true` (la DLL lo copia como `replay_only`) y vuelve a `idle` tras la
    finalización.
- **Fallback por polling** (eventos perdidos): la escena 15 (`ROOM_BATTLE_START`, en línea, sin
  entrenamiento/espectador) prepara una nueva sesión cuando está ocioso; la escena 1 en una partida
  en línea inicia/continúa la partida en la sesión activa.
- **Fin de la serie** (`finish`):
  - vuelta al lobby/menú/red/replay/boot (`escenas 49, 5, 3, 46, 2, 11`) durante ≥ 0,3 s;
  - `WinDemo` (escena 12) persistente durante ≥ 25 s (la pantalla de victoria en línea normalmente
    sale al lobby antes de eso; si el juego se queda atascado allí, cierra la serie);
  - salir de la partida antes del combate (`armed`) emite `abort` (descarta la captura);
  - desactivar la grabación en los ajustes, `shutdown` o el límite de tiempo de la DLL.

### Fuera de línea (VS Player / VS CPU)

- El host del mod solo dispara `game_started`/`game_ended` para partidas en línea; lo fuera de
  línea se detecta por polling en `frame`:
  `scene == 1 && in_match && !is_online() && !is_spectating() && !is_training() && battle_mode != 1`.
  `battle_mode` se lee con `uni2.mem.read_rva_i32(0x5a5948)`: modo 1 = replay (ignorado);
  entrenamiento (3/4/5 o modo 0 excepto 1) ya está cubierto por `is_training()`.
- 8 fotogramas consecutivos en batalla fuera de línea:
  - sin sesión / ocioso / `ending` → inicia una sesión fuera de línea (`prepare {offline:true}`) +
    partida 1;
  - sesión fuera de línea en `recording` sin partida activa → rematch: inicia la siguiente partida
    (`match_index+1`, misma captura);
  - sesión en línea en `recording` → finaliza la serie en línea e inicia la fuera de línea en el
    siguiente fotograma.
- Fin de una partida fuera de línea: salir del estado de batalla durante 12 fotogramas con una
  partida activa emite un `ended` sintético (`offline:true`, `rep_name` vacío, `ending:"offline"`) y
  mantiene la sesión esperando un rematch.
- Un rematch fuera de línea pasa por la escena 15 (transición) y vuelve a la escena 1; la sesión
  continúa.
- Sin rematch durante 30 s (`kOfflineRematchGrace`) o vuelta al lobby/menú → `finish`
  (`fin de la serie fuera de línea` / `volvió al lobby/menú`). Lo fuera de línea normalmente no
  genera `.rep`; si el juego guardó alguno, la DLL adjunta lo que exista. El resultado fuera de
  línea es un vídeo único de la serie en la carpeta.

### HUD, UI y ajustes

- **HUD REC**: insignia `REC MM:SS` (164×28 px lógicos en 1280×720) fija en `x=558, y=606` —
  centrada sobre el GRD (base en y=634). Solo se muestra con `Enabled` + `Hud` activados, en
  `recording`, con partida activa (`match_active`) e `in_match()`. El tiempo mostrado es desde el
  inicio de la sesión (`start_clock`).
- **UI**: ventana `match_recorder` (F1) con pestañas Grabación, Ajustes e Historial. Ajustes incluye:
  - grabar automáticamente (en línea y fuera de línea);
  - mostrar icono REC en el HUD (alternar);
  - calidad: **Ligero** (predeterminado), **Equilibrado**, **Alto**; FPS 30/60;
  - formato MP4/MKV, Copia rápida/Recodificar + CRF;
  - carpeta de salida;
  - idioma: English / Português (Brasil) / Español.
- **Ajustes**: `uni2.config` en la sección `[MatchRecorder]` (`Enabled`, `Hud`, `Quality`, `Fps`,
  `Format`, `Encode`, `Crf`, `OutputDir`, `Language`). `HudPos`/`TailSec` se eliminaron (el HUD es
  fijo; una serie solo termina con `finish`).
- **Comandos** (vía `cmd{seq,name,arg}`): `test` (5 s) y `open_folder`.
- **IPC optimizado**: `state.json` se reescribe en eventos/comandos y aproximadamente cada 1 s
  (heartbeat); Lua lee `host.json` cada ~500 ms e inmediatamente después de enviar un
  comando/evento.

## 2. DLL nativa (`native/`)

### Ciclo de vida

- Exporta `UNI2_AddonInit(const Uni2AddonHost* host, const char* addonDir)` y
  `UNI2_AddonShutdown()` (`extern "C"`, `__stdcall`; exportados sin decoración vía `-Wl,--kill-at`).
- `UNI2_AddonInit`: valida la API (`UNI2_ADDON_API_VERSION == 7`), llama a `UtilInit`, registra
  callbacks de frame, render y device lost/reset, crea e inicia el `Controller` (que abre `ipc/` y
  `work/`, carga el historial, ejecuta recovery e inicia el worker de finalización).
- `UNI2_AddonShutdown`: desactiva el hook de Present vía `setHookEnabled(target, false)`, llama a
  `Controller::Shutdown()` (finaliza la captura activa, espera al worker hasta ~5 s, cancela el
  resto) y `AudioCapture::Shutdown()` (restaura la vtable del hook de audio de Wine).
- El mod llama a `UNI2_AddonShutdown` en `DllMain(DLL_PROCESS_DETACH)` antes de `FreeLibrary`.

### Localización (nativa)

- `native/src/i18n.h` / `native/src/i18n.cpp` implementan un catálogo de mensajes con claves
  mapeadas a cadenas `en` (predeterminado), `pt-BR` y `es`:
  - `SetLanguage(code)` / `NormalizeLanguage(code)` seleccionan el idioma activo (índice atómico);
  - `Tr(key)` devuelve la cadena traducida (las claves ausentes caen en inglés o en la propia clave);
  - `Trf(key, ...)` formatea la cadena traducida con argumentos estilo printf.
- El idioma activo viene de `state.json` → `settings.language`; `Controller::ApplySettings()` llama
  a `SetLanguage()` cuando el ajuste cambia y al iniciar (`en` por defecto).
- Todas las cadenas visibles producidas por el controlador, el recorder y la captura de audio
  (texto de estado, detalles, respuestas de comandos, notas, errores, `last_error`, historial,
  `host_config`) pasan por `Tr`/`Trf`, de modo que `host.json` queda en el mismo idioma que la UI de
  Lua.
- Los logs (`work/native.log` y el log del mod) están siempre en inglés (prefijos `INFO`, `WARN`,
  `ERROR`) y no se localizan.

### Hook de vídeo (D3D9)

- La DLL intenta instalar el hook desde el callback de frame y desde el callback de render
  (`host->createHook(vtable[17], MatchRecorderPresent, &original, "MatchRecorderPresent")`,
  reintentando cada 2 s).
- El `Present` del juego (objetivo) tiene el gate del mod; `createHook` encadena nuestro hook encima
  del `Present` del mod. `original` apunta al gate/trampolín anterior.
- `MatchRecorderPresent` llama a `Recorder::PresentCapture(device)` **antes** de `original`, para
  capturar el backbuffer del juego sin los overlays del mod, y luego reenvía la llamada a
  `original`.
- Fallback: si el hook no está instalado, el callback de render (`registerRenderCallback`) llama a
  `Recorder::RenderCallback`.
- `DeviceLost`/`DeviceReset` liberan/recrean los recursos de captura (pool, RTs y flag de fallback).

### Captura y encode (`recorder.cpp`)

- **Perfiles** (`QualityProfile`):

  | Perfil | Captura | Encode | swscale | x264 |
  |---|---|---|---|---|
  | `leve` (predeterminado) | 720p (reducción GPU) | 720p | `fast_bilinear` | `superfast`, CRF 20, 1 hilo |
  | `equilibrado` | 720p (reducción GPU) | 720p | `bilinear` | `veryfast`, CRF 19, 1 hilo |
  | `alto` | nativa (hasta 1080p) | nativa | `bilinear` | `veryfast`, CRF 18, 1 hilo |

  Todos usan `tune=zerolatency`, GOP = `fps * 2`, sin B-frames; FPS configurable (30/60).
- **Hilo de render** (`CaptureFrame`, llamada en `Present`):
  1. limita la tasa (`nextCaptureQpc_`) y obtiene el backbuffer (`GetBackBuffer`);
  2. si el perfil pide 720p y el backbuffer es mayor, reduce en la GPU con
     `StretchRect(backbuffer → RT 720p, LINEAR/NONE)` y hace `GetRenderTargetData` a una superficie
     `SYSTEMMEM` del pool (3,7 MB en vez de 8,3 MB); si falla, cae automáticamente a lectura directa
     nativa (`scalePathFailed_`, lo registra una vez) y recrea el pool en el tamaño nativo;
  3. si la lectura directa del backbuffer falla, intenta un RT intermedio (`StretchRect` + lectura);
  4. encola un `QueuedFrame` con un `shared_ptr<StagingEntry>` (pool de 4 superficies) — sin
     `LockRect`, `memcpy` ni encode en el hilo de render.
- **Hilo de encode** (`THREAD_PRIORITY_BELOW_NORMAL`, 1 hilo):
  - `LockRect` + `sws_scale` (BGRA → YUV420P) + `UnlockRect`, devuelve la superficie al pool
    (`ReleaseStaging` → graveyard drenado en el siguiente fotograma, descartando generaciones
    antiguas del pool);
  - `libx264` (`preset`/`crf`/`tune`/`thread_count=1`) y `AAC` 192 kbps 48 kHz estéreo;
  - audio: buffers reciclados (`audioFree_`) en `OnAudioData`; el hilo de encode procesa lotes de
    hasta 8 chunks por iteración; `swr_convert` a float planar estéreo 48 kHz, silencio en huecos
    por QPC;
  - pool agotado (encoder atrasado) → fotograma descartado (`framesDropped_`), sin bloquear el
    render.
- **Bruto** (`work/<job>_<seq>_raw.mkv`): Matroska con vídeo H.264 y audio AAC; metadatos en
  `..._raw.mkv.json` para recovery.
- **Finalización** (`RemuxMedia`, en el worker): crea `.part.<pid>.<tid>.<fmt>` en la carpeta de la
  serie y renombra atómicamente al final:
  - `encode=copy` (**Copia rápida**): copia el stream H.264 (`-c:v copy`) y el AAC; en MP4 aplica
    `movflags=+faststart`. Rápido, tamaño del bruto.
  - `encode=encode` (**Recodificar**): decodifica el H.264 bruto y recodifica con libx264
    `preset=fast`, `crf` (14–32), GOP ≈ 2 s; copia/remuxea el AAC. Genera un archivo más pequeño.
  - La finalización es cancelable (`cancelRequested_`) para no bloquear el apagado.
- **Validación**: `ProbeMedia` comprueba que el bruto/final tenga vídeo y duración mínima (bruto ≥
  0,4 s, final ≥ 0,3 s); si no, el job queda `failed`/`partial` con un `error` descriptivo. Si el
  final no tiene audio, añade la nota `sin pista de audio` (localizada vía `note.no_audio_track`).

### Audio (`audio_capture.cpp`)

- Detección de Wine: `GetProcAddress(GetModuleHandleA("ntdll.dll"), "wine_get_version")`.
- **Wine/Proton** (`StartWine`):
  - crea un cliente WASAPI auxiliar (`IMMDeviceEnumerator` → `IAudioClient::Initialize` shared →
    `GetService(IAudioRenderClient)`) y lee la vtable de `IAudioRenderClient`;
  - aplica `VirtualProtect(PAGE_EXECUTE_READWRITE)` a la página de la vtable e intercambia las
    entradas `3` (`GetBuffer`) y `4` (`ReleaseBuffer`) por hooks. El hook de `ReleaseBuffer` copia
    el buffer de mezcla (float32 estéreo 48 kHz en Wine; otros formatos se convierten vía
    libswresample) a un sink interno;
  - la mezcla del `dsound`/`mmdevapi` del juego contiene solo el audio del proceso del juego. El
    descriptor del host queda `game audio (Wine DirectSound)` / `audio del juego (Wine DirectSound)`,
    `audio_only_game=true` (localizado);
  - al apagar, `RestoreWineHook()` restaura las entradas originales de la vtable.
- **Windows real** (`StartWindows`):
  1. **Process loopback** (`StartProcessLoopback`): `ActivateAudioInterfaceAsync` con
     `AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK`,
     `VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK`, `TargetProcessId = GetCurrentProcessId()`,
     `ProcessLoopbackMode = INCLUDE_TARGET_PROCESS_TREE`,
     `AUDCLNT_STREAMFLAGS_LOOPBACK | EVENTCALLBACK | AUTOCONVERTPCM | SRC_DEFAULT_QUALITY`.
     Captura solo el proceso del juego (`game audio (process loopback)`, `audio_only_game=true`).
  2. **Fallback** (`StartDeviceLoopback`): loopback del endpoint predeterminado
     (`AUDCLNT_STREAMFLAGS_LOOPBACK | EVENTCALLBACK`) si el process loopback falla (p. ej. Windows
     sin soporte). `audio_only_game=false`; el controlador registra la nota
     `audio from default device (not isolated per process)` / `audio del dispositivo predeterminado
     (no aislado por proceso)` en el historial del job (localizada).
  3. Si ambos fallan, la captura continúa sin audio y la nota es `sin audio: <error>` (localizada).
- El descriptor de audio y `audio_only_game` se publican en `host_config` (`ipc/host.json`).

### Controlador (`controller.cpp`)

- **Bucle principal** (`kLoopSleepMs = 50 ms`): solo lee/parsea `state.json` cuando cambian tamaño o
  mtime (`GetFileAttributesExW`); el stamp solo se guarda tras leer un JSON `proto=1` válido (si el
  complemento está a mitad de escritura, reintenta en el siguiente tick). Aplica ajustes (incluido
  idioma), procesa eventos y comandos, ejecuta timers y publica `host.json` (~1 s en reposo,
  inmediato si `dirty_`).
- **Eventos**: aceptados por `id` creciente; la DLL responde con `ack_event`.
  - `prepare`: inicia la captura de la serie (`kind=match`); si ya existe otra, finaliza la anterior
    ("nueva serie iniciada").
  - `started`: registra una partida más en la misma captura (`matchesStarted`, `match_index`).
  - `ended`: adjunta el `.rep`/informe a la captura (`cap->replays`, `matchesEnded`, meta) sin
    detener la captura; un `.rep` ausente queda pendiente (`pending_replays_`) para consolidarse en
    la finalización. Si el job no es el activo, cae en `HandleReplayOnly` (copia el replay a su
    propia carpeta; fuera de línea sin `.rep` se ignora).
  - `finish`: detiene la captura activa y encola la finalización ("serie terminada"/motivo).
  - `abort`: cancela una captura (preparación que nunca llegó a ser partida); `shutdown`: finaliza
    la captura activa.
- **Timers y límites**:
  - `stale`: sin `state.json` renovado durante `kStaleTimeoutSeconds = 20 s` con captura activa, la
    captura se detiene y finaliza (protege contra cerrar el juego/congelarse).
  - `kMaxCaptureSeconds = 1800 s` (30 min) por captura.
  - `kEventMaxAgeSeconds = 8 s`: los eventos más antiguos se marcan como *stale*.
  - `kTestSeconds = 5 s`: duración del comando `test`.
  - `kShutdownGraceSeconds = 5 s` para el worker de finalización antes de cancelar.
- **Comandos**:
  - `test`: inicia una captura `kind=test` con `stop_at = now + 5 s`; nombre final
    `capture_test_YYYYMMDD-HHMMSS` en la raíz de la carpeta de salida. Respuesta:
    `Capture test started (5 s)` (localizada).
  - `open_folder`: abre la carpeta de salida efectiva en el gestor de archivos (`ShellExecuteW`).
    Respuesta: `Folder opened: <ruta>` (localizada).
  - Desconocidos: `cmd_result.ok=false` con `Unknown command: <nombre>` (localizada).
- **Nombres y carpetas de salida**:
  - Prueba: `capture_test_<hora local de la captura>.<fmt>` (raíz de la carpeta de salida).
  - Serie (`kind=match`): carpeta propia `UniqueDirPath(baseOutDir, <stem del 1.er .rep de la serie o
    UNI2_<job>>)` (sufijo `_2`, `_3`, ... en colisión), que contiene:
    - vídeo `<stem del 1.er .rep>.<fmt>` (o `UNI2_<job>.<fmt>` sin replay), vía `UniqueOutputBase`;
    - cada `.rep` de la serie copiado con su **nombre original** (sufijo en colisión) vía
      `CopyFileAtomic` (temporal + rename). Los originales en `UNI2-IM/Replays` nunca se mueven ni
      se borran.
  - `replay_only`: carpeta propia nombrada por el stem del replay (o `UNI2_<job>`), con el `.rep`
    copiado.
  - `folder`, `reps[]`, `matches`, `rep_count`, `profile`, `out_width/out_height` se publican en el
    job.
- **Historial** (`work/history.json`):
  - Guarda hasta `kMaxHistoryEntries = 40` entradas terminadas (`ok`, `partial`, `failed`,
    `replay_only`), ordenadas por creación descendente; los jobs `kind=test` no entran.
  - `host.json.jobs` publica como máximo 12 jobs recientes (incluye pruebas y en curso) para la UI.
- **Recovery** (al iniciar el controlador y durante `Finished`):
  - `work/*_raw.mkv` de más de 20 KB se convierten en jobs recuperados: usa el `.json` de metadatos
    (`offline`, `matches_started`, `matches_ended`, `replays[]`, `folder`, `profile`, ...) o
    reconstruye a partir del nombre; encola la finalización con la nota
    `recovered after controller restart` (localizada).
  - Brutos < 20 KB y `.json` huérfanos se borran.
  - Los `.part.*` antiguos se eliminan al iniciar (raíz y subcarpetas de 1 nivel).
  - `ScanUnpairedReplays`: recorre `UNI2-IM/Replays/*_MR-*.rep`; para cada uno sin job/copia
    conocida, lo copia a su propia carpeta como `replay_only` (nota
    `replay recovered (controller was not active at match end)`, localizada), manteniendo el nombre
    original del archivo.
- **Carpeta de salida**:
  - Vacío = predeterminado: Wine → `Z:\home\<USER>\Videos\UNI2-Recordings` (mostrado como
    `/home/<USER>/Videos/UNI2-Recordings` en el JSON/UI); Windows → `CSIDL_MYVIDEO\UNI2-Recordings`
    (normalmente `%USERPROFILE%\Videos\UNI2-Recordings`).
  - Las rutas relativas se resuelven contra el home (`Z:\home\<USER>` en Wine, `%USERPROFILE%` en
    Windows); se aceptan `~/...` y rutas Unix absolutas en Wine (`/...` → `Z:\...`).
  - La carpeta se crea si no existe (`EnsureDir`).
- **Logs**: `work/native.log` (timestamp local, prefijos `WARN`/`ERROR` en inglés) y un espejo en el
  log del mod vía `host->log` (prefijo `[MatchRecorder]`).

## 3. Formatos de archivos de runtime

- `ipc/state.json` (Lua) e `ipc/host.json` (DLL; temporal + `MoveFileExW(REPLACE_EXISTING|WRITE_THROUGH)`).
- `work/<job>_<seq>_raw.mkv`: Matroska bruto; `work/<job>_<seq>_raw.mkv.json`: metadatos para
  recovery (`job`, `kind`, `uid`, `raw`, `offline`, `matches_started`, `matches_ended`, `replays[]`,
  `settings`, `started_epoch`, `ended_epoch`, `rep_name`, `report`, `note`, `reason`, `stop_epoch`,
  `audio_note`).
- Salida final: `<carpeta-de-serie>/<stem>.mp4|mkv` + `<carpeta-de-serie>/<replay>.rep` (uno por
  partida); los temporales `.part` se borran al final.
- Fallo de finalización con bruto preservado: el bruto se renombra a `work/<...>_failed_raw.mkv`
  (con `.json`) para evitar un bucle de recovery.

## 4. Seguridad y límites

- El complemento **nunca** mueve, borra ni altera los replays del juego (`UNI2-IM/Replays`) ni
  `REP-DATA`; solo lee el `.rep` guardado por el propio juego con la etiqueta `MR-` y lo copia.
- El hook de Present está encadenado al hook del mod y se desactiva antes de `FreeLibrary`; el hook
  de audio de Wine restaura las entradas originales de la vtable al apagar.
- El worker de finalización usa `cancelRequested_` para cancelar el remux/recodificación y conservar
  el bruto para recovery cuando el juego se cierra durante la exportación.

## Limitaciones y notas

- **Validación sin el juego** (Wine/GE-Proton 11-17): `tests/dll_harness.cpp` cubre el ciclo de
  eventos, la sesión continua con rematch, la sesión fuera de línea con 2 partidas y la carpeta por
  sesión (además de la localización nativa vía `MR_HARNESS_LANG`); `tests/capture_harness.cpp` usa
  un dispositivo D3D9 falso de 1920×1080 + DirectSound y validó `leve` 60 fps (360/360 cuadros,
  0 drops, 720p + AAC, `status=ok`), `equilibrado` 30 fps MKV, `leve` con Recodificar, `alto` 1080p
  y los fallbacks de `StretchRect`/`GetRenderTargetData`.
- **Validación en el juego real**: la prueba real del 28/12/2026 (v1.1.0) mostró drops/hitches con
  captura 1080p + `veryfast`; por eso la v1.2.0 pasó a usar por defecto el perfil `leve` (720p
  `superfast`, 1 hilo, reducción en GPU, sin `LockRect`/`memcpy` en el hilo de render). El flujo
  completo en partidas reales (detección fuera de línea, escenas de rematch, HUD sobre el GRD,
  rendimiento, idioma en la UI real) aún debe validarse en el juego.
- **Fuera de línea**: la detección depende de las escenas/`in_match`/battle mode observados en los
  logs del mod (escena 1 = batalla; escena 15 = transición de rematch; 3/5/11 = menús; modo 1 =
  replay). Si el juego permanece en la escena 1 con `in_match=true` en la pantalla de resultado
  fuera de línea, el fin de la partida solo se detecta al salir de ella (el rematch continúa en la
  misma sesión).
- **Windows**: la ruta de process loopback, el fallback de dispositivo, `SHGetFolderPathW` y
  `ShellExecuteW` compilan para Win32, pero no se ejecutaron en un Windows real en este entorno. El
  process loopback requiere Windows con soporte de `AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK`
  (Windows 10 build 20348+/Windows 11); en versiones sin soporte se usa el fallback de dispositivo y
  se registra en `note`.
- **Legado**: el host externo Python + ffmpeg + PipeWire/PulseAudio de versiones anteriores fue
  sustituido por la DLL nativa en la v1.1.0.
