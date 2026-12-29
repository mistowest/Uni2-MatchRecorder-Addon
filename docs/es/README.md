# Match Recorder

> Documentación en **Español**. Idioma predeterminado del proyecto: **inglés** · [English](../../README.md) · [Português (Brasil)](../pt-BR/README.md)

Complemento para **UNI2 Improvement Mod** (UNDER NIGHT IN-BIRTH II Sys:Celes) que graba
automáticamente partidas **en línea y fuera de línea** (VS Player / VS CPU) y exporta el vídeo (MP4
o MKV) **emparejado con los replays `.rep`** en una carpeta por serie, capturando el audio del juego
con un fallback documentado al loopback del dispositivo en Windows.

Todo se ejecuta dentro del mod: una DLL nativa de 32 bits (Win32 x86) compilada en Rust con
FFmpeg/libx264 estáticos se encarga de la captura, el audio y la codificación, y un complemento Lua
aporta la UI, el HUD y los eventos de las partidas. Funciona en Linux mediante Proton/Wine y en
Windows.

> Versión actual: **1.3.0** · Licencia: **GPL-3.0** · Consulta el [CHANGELOG](../../CHANGELOG.md).

---

## Funciones

- Grabación automática de partidas **en línea y fuera de línea** (VS Player / VS CPU); el
  entrenamiento, los replays y el modo espectador se ignoran.
- **Serie continua**: una grabación por serie — los rematches siguen en el mismo vídeo; la grabación
  solo termina al volver al lobby/menú, cuando la serie acaba o al cerrar el juego. Cada partida de
  la serie tiene su propio `.rep` guardado y adjuntado a la misma carpeta.
- **Carpetas separadas**: cada serie (o replay huérfano) tiene su propia subcarpeta dentro de
  `~/Videos/UNI2-Recordings/` con el vídeo y los `.rep` de la serie.
- Perfiles de rendimiento **Ligero** (`leve`, predeterminado: 720p, `superfast`, 1 hilo),
  **Equilibrado** (`equilibrado`: 720p, `veryfast`) y **Alto** (`alto`: resolución nativa,
  `veryfast`), con 30 o 60 fps.
- Vídeo **MP4** (faststart) o **MKV**; **Copia rápida** (remux) o **Recodificar** (libx264,
  CRF 14–32).
- **Captura de audio del juego**:
  - Wine/Proton: hook en `mmdevapi.dll` de Wine que captura la mezcla de DirectSound del juego.
  - Windows: WASAPI **process loopback** captura el proceso del juego; si no está disponible, el complemento usa el loopback del dispositivo predeterminado, que puede incluir audio del escritorio y deja una nota en el historial.
- Captura del backbuffer D3D9 dentro del juego con un pool de superficies de staging y reducción en
  GPU (`StretchRect`); el render thread solo lee el cuadro listo (sin `LockRect`/`memcpy`) y la
  codificación corre en 1 hilo con prioridad below-normal.
- Guarda cada replay con la etiqueta `MR-<job>` y copia el `.rep` a la carpeta de la serie sin
  modificar ni mover los replays originales ni `REP-DATA`.
- Finalización en segundo plano sin congelar el juego; archivos temporales `.part` + rename atómico.
- Historial de las últimas 40 grabaciones, recuperación de grabaciones interrumpidas y replays
  `MR-` sin emparejar.
- **UI en F1** con pestañas **Grabación** y **Ajustes**, con el estilo de Rank Wars; las grabaciones recientes aparecen dentro de Grabación, junto a un **icono
  REC** fijo y centrado sobre el GRD durante la partida, con opción de mostrar/ocultar.
- **Localización**: el idioma predeterminado es **inglés**; **Português (Brasil)** y **Español** se
  pueden seleccionar en F1 → Ajustes → Idioma. La elección se guarda en `ModSettings.ini`
  (`Language`) y se aplica a la UI/HUD de Lua y a los textos de estado, respuestas de comandos,
  notas y errores del controlador nativo. La documentación está disponible en inglés (raíz y
  `docs/`), portugués (`docs/pt-BR/`) y español (`docs/es/`).

---

## Instalación

Requisitos: UNI2 Improvement Mod instalado (el juego es de 32 bits; la DLL es Win32 x86) y el juego
funcionando con el mod.

### Opción A — paquete listo (GitHub Releases)

Descarga `MatchRecorder-<versión>.zip` y extrae su contenido en:

- **Linux/Proton:** `.../steamapps/common/UNDER NIGHT IN-BIRTH II Sys Celes/UNI2-IM/Addons/`
- **Windows:** `...\UNDER NIGHT IN-BIRTH II Sys Celes\UNI2-IM\Addons\`

Debe quedar así:

```
UNI2-IM/Addons/MatchRecorder/
├── addon.ini
├── MatchRecorderCore.dll
├── main.lua
└── ui/
    └── logo.png
```

Las carpetas `ipc/` y `work/` las crea el complemento automáticamente en tiempo de ejecución.

### Opción B — compilar desde el código fuente

Requisitos: Rust stable (>= 1.80) con el target `i686-pc-windows-gnu`
(`rustup target add i686-pc-windows-gnu`), el toolchain GNU MinGW-w64 i686 (`gcc-mingw-w64-i686` /
`binutils-mingw-w64-i686` en Debian/Ubuntu) y NASM. El mismo toolchain GNU compila las bibliotecas
FFmpeg/x264 fijadas y enlaza la DLL; ver [BUILD.md](BUILD.md).

```bash
git clone https://github.com/mistowest/Uni2-MatchRecorder-Addon MatchRecorder
cd MatchRecorder
make deps       # compila las bibliotecas estáticas FFmpeg/x264 en third_party/dist
make build      # compila la DLL Rust como build/MatchRecorderCore.dll
make package    # compila y arma dist/MatchRecorder-<versión>.zip (+ .sha256)
```

`make deps` descarga las fuentes fijadas de FFmpeg y x264, verifica sus checksums SHA-256 y compila
las bibliotecas usadas internamente por la DLL. El crate nativo Rust se compila con Cargo y enlaza
esas bibliotecas estáticas; cuando no están presentes, el check/build de Windows sigue funcionando con
un backend de medios no disponible honesto para CI. GitHub Releases no publica un paquete separado de
esas dependencias: solo contiene el ZIP del complemento y su checksum. Para instalar, extrae el ZIP
del complemento (o copia `build/MatchRecorderCore.dll`, `addon/main.lua`, `addon/addon.ini` y
`addon/ui/logo.png`) en `UNI2-IM/Addons/MatchRecorder/`, o usa tu gestor de mods. Las instrucciones
de compilación, pruebas y release están en [BUILD.md](BUILD.md).

---

## Uso

1. Abre el juego desde Steam (Proton/GE-Proton en Linux, o nativo en Windows).
2. Pulsa **F1** y abre **Match Recorder** (ventana del mod / complementos).
3. En **Grabación**:
   - **Probar captura (5 s)** — graba 5 segundos de pantalla + audio del juego para validar
     (guarda `capture_test_YYYYMMDD-HHMMSS.*`).
   - **Abrir carpeta** — abre la carpeta de salida en el gestor de archivos.
   - Lista de las últimas grabaciones con su estado.
4. En **Ajustes**:

| Opción | Predeterminado | Descripción |
|---|---|---|
| Grabar partidas automáticamente (en línea y fuera de línea) | activado | Activa la grabación automática en partidas en línea y fuera de línea (VS Player / VS CPU) |
| Mostrar icono REC en el HUD | activado | Insignia `REC MM:SS` fija y centrada sobre el GRD durante la partida; desactívala para ocultarla |
| Calidad | Ligero (`leve`) | **Ligero**: 720p, x264 `superfast`, CRF 20, 1 hilo (menor uso de CPU). **Equilibrado**: 720p, `veryfast`, CRF 19. **Alto**: resolución nativa (hasta 1080p), `veryfast`, CRF 18 |
| FPS | 60 | 30 fps (más ligero) o 60 fps |
| Formato | MP4 | MP4 (`+faststart`) o MKV |
| Modo de exportación | Copia rápida | **Copia rápida**: remux de la captura bruta (rápido). **Recodificar**: libx264 `fast` con el CRF elegido (archivo más pequeño) |
| CRF | 20 | Calidad de la recodificación (14–32; menor = más calidad/tamaño) |
| Carpeta de salida | `~/Videos/UNI2-Recordings` | En Windows: `%USERPROFILE%\Videos\UNI2-Recordings`. Acepta ruta personalizada, `~/...` y ruta Unix bajo Wine |
| Idioma | English | **English**, **Português (Brasil)** o **Español** — se aplica a la UI/HUD del complemento y a los mensajes nativos |

Los ajustes se guardan en `ModSettings.ini` del mod, sección `[MatchRecorder]`
(`Enabled`, `Hud`, `Quality`, `Fps`, `Format`, `Encode`, `Crf`, `OutputDir`, `Language`).

### Salida

- Prueba: `capture_test_YYYYMMDD-HHMMSS.mp4|mkv` en la raíz de la carpeta de salida.
- Serie: una subcarpeta propia en `~/Videos/UNI2-Recordings/` (nombrada a partir del primer `.rep`
  de la serie, o `UNI2_<job>` si no hay replay; las colisiones reciben los sufijos `_2`, `_3`, ...)
  que contiene:
  - un único vídeo de la serie (`.mp4`/`.mkv`, mismo nombre base que el primer `.rep`);
  - los `.rep` individuales de cada partida/rematch de la serie, con sus nombres originales.
- Fuera de línea (VS Player / VS CPU): un vídeo por serie con la misma estructura; si el juego no
  genera `.rep`, la carpeta contiene solo el vídeo.
- Replay `MR-` huérfano (sin vídeo): su propia carpeta con el `.rep` (`replay_only`).
- Los `.rep` en `UNI2-IM/Replays` quedan intactos; una **copia** va a la carpeta de la serie.

---

## Cómo funciona

```
main.lua  ◄── ipc/host.json ──  MatchRecorderCore.dll  ──► grabación + finalización
   │              ipc/state.json       │
   │                                   ├─ hook D3D9 Present → backbuffer del juego
   ▼                                   ├─ audio: Wine mmdevapi hook | Windows WASAPI process loopback
F1 / HUD / save_record                 └─ FFmpeg 7.1.1 + libx264 estáticos (MKV bruto → MP4/MKV final)
```

- **Lua** detecta el inicio/fin de las partidas en línea (eventos del host) y fuera de línea
  (polling de escena/battle mode), mantiene la sesión continua entre rematches, guarda cada `.rep`
  con `uni2.replay.save_record`, dibuja la UI/HUD e intercambia archivos JSON en `ipc/`.
- La **DLL** instala un hook encadenado en el `Present` del mod (captura antes del Present
  original, sin overlays), lee el backbuffer D3D9 (reduciendo en la GPU cuando el perfil pide 720p),
  captura el audio del juego y codifica en un hilo de trabajo. El worker de finalización produce el
  MP4/MKV y copia los `.rep` a la carpeta de la serie.

Más detalles: [ARCHITECTURE.md](ARCHITECTURE.md) e [IPC.md](IPC.md).

---

## Estructura del repositorio

```
MatchRecorder/
├── README.md                  documentación principal (inglés, predeterminado)
├── CHANGELOG.md
├── LICENSE                    GPL-3.0
├── Cargo.toml / Cargo.lock    workspace Rust raíz + paquete match-recorder-core
├── Makefile                   deps / build / package / release / clean
├── addon/                     complemento Lua + manifiesto + logo
│   ├── addon.ini
│   ├── main.lua
│   └── ui/logo.png
├── docs/
│   ├── ARCHITECTURE.md        arquitectura, captura, audio, encoding, recovery (inglés)
│   ├── BUILD.md               cómo compilar, probar y empaquetar (inglés)
│   ├── IPC.md                 protocolo state.json / host.json (inglés)
│   ├── pt-BR/                 documentación en portugués
│   └── es/                    documentación en español
├── src/                       match-recorder-core: protocolo v1, controlador, historial, i18n,
│                              plataforma, logging y frontera de medios
├── native/                    crate de la DLL nativa Win32 x86 (match-recorder-native)
│   ├── Cargo.toml
│   ├── build.rs               detección y enlace de las bibliotecas estáticas FFmpeg/x264
│   └── src/                   exports API v7, worker IPC, logging, ABI y backend de medios
│       └── media/             hook/captura D3D9, audio WASAPI/Wine, remux/encode FFmpeg
├── dist/                      paquete del complemento + checksum (generados por `make package`, ignorados por git)
└── third_party/               manifiesto de fuentes, licencias y build con `make deps` (dist/cache/src ignorados)
```

---

## Estado

**Validación automatizada (implementación Rust en esta rama):**

- `cargo fmt --all -- --check`, `cargo test --workspace --all-targets` y
  `cargo clippy --workspace --all-targets -- -D warnings` pasan; las pruebas cubren protocolo v1,
  sesión/jobs, transiciones del controlador, historial, localización, recuperación y finalización.
- Los checks y el build release de la DLL Win32 x86 pasan tanto sin bibliotecas FFmpeg (ruta de
  fallback de CI) como con las bibliotecas estáticas fijadas FFmpeg 7.1.1/x264. La DLL PE32 i386
  resultante exporta `UNI2_AddonInit` y `UNI2_AddonShutdown`, y los layouts FFI i686 de
  FFmpeg/Win32/D3D9 tienen aserciones en tiempo de compilación.
- `make package` compila la DLL Rust como `MatchRecorderCore.dll` y produce el ZIP de release con
  checksum `.sha256` verificado.

**Pendiente de validación en runtime:**

- Captura/audio/encoding de extremo a extremo y flujo en el juego bajo Wine/Proton y Windows real
  (detección fuera de línea, escenas de rematch/fin, icono REC sobre el GRD, `.rep` emparejado por
  sesión, WASAPI process loopback/fallback, rutas de shell/carpetas y rendimiento) todavía necesitan
  un entorno de 32 bits con el juego. La validación heredada anterior en Wine/GE-Proton 11-17
  ejercitó esas rutas en la implementación anterior y orientó los perfiles actuales; la validación
  equivalente en runtime de la DLL Rust está pendiente.

Detalles en [ARCHITECTURE.md](ARCHITECTURE.md#limitaciones-y-notas).

---

## Solución de problemas

| Dónde mirar | Qué contiene |
|---|---|
| `UNI2-IM/Logs/UNI2_IM_*.log` | Log del mod; las líneas `[MatchRecorder]` vienen de Lua y de la DLL |
| `UNI2-IM/Addons/MatchRecorder/work/native.log` | Log de la DLL (captura, audio, finalización, recovery); prefijos `ERROR`/`WARN` |
| `.../ipc/host.json` | Estado actual, `last_error`, jobs recientes, `host_config` (textos en el idioma elegido) |
| `.../ipc/state.json` | Estado publicado por Lua (escenas, fase, eventos, ajustes) |
| `.../work/history.json` | Historial de las últimas 40 grabaciones (con `status`, `error`, `note`) |

- **"Controlador nativo no disponible" en F1** (en inglés: `Native controller unavailable`): la DLL
  no se cargó o no está actualizando `host.json`. Comprueba en los logs del mod si apareció
  `MatchRecorderCore v... init`; verifica que `MatchRecorderCore.dll` esté en la carpeta (32 bits) y
  que `addon.ini` tenga `Native = MatchRecorderCore.dll`.
- **Grabación interrumpida:** el `.mkv` bruto en `work/*_raw.mkv` (con su `.json`) se finaliza en el
  próximo inicio.
- **Replay sin vídeo:** los archivos `*_MR-*.rep` en `UNI2-IM/Replays` sin vídeo correspondiente se
  copian como `replay_only` en el próximo inicio. Los replays sin la etiqueta `MR-` nunca se tocan.
- **Audio del escritorio en Windows:** si aparece la nota
  `audio del dispositivo predeterminado (no aislado por proceso)` (en inglés:
  `audio from default device (not isolated per process)`), el process loopback no estaba
  disponible y se usó el loopback del dispositivo predeterminado como fallback.
- **Idioma incorrecto:** abre F1 → Ajustes → Idioma y elige English, Português (Brasil) o Español.
  El idioma elegido se guarda en `ModSettings.ini` y se aplica a la DLL nativa en la próxima
  actualización de estado.

---

## Documentación

- [ARCHITECTURE.md](ARCHITECTURE.md) — arquitectura, captura, audio, encoding, nombres, recovery, límites.
- [IPC.md](IPC.md) — protocolo `state.json` / `host.json`, eventos, comandos y ajustes.
- [BUILD.md](BUILD.md) — toolchain, compilación de la DLL, pruebas, empaquetado y release en GitHub.
- [English documentation](../../README.md) — documentación predeterminada en inglés.
- [Português (Brasil)](../pt-BR/README.md) — área en portugués.
- [third_party/README.md](../../third_party/README.md) — cómo se compilan y licencian las bibliotecas
  estáticas FFmpeg/x264 ([SOURCES.md](../../third_party/SOURCES.md) tiene pins, checksums y GPL).

---

## Licencia

El proyecto se distribuye bajo **GPL-3.0** (ver [LICENSE](../../LICENSE)), debido al enlace estático
con FFmpeg (compilado con `--enable-gpl` y `--enable-libx264`) y x264 (GPLv2+). Los textos de
licencia de terceros están en `third_party/licenses/`. La API pública de complementos v7 de UNI2
Improvement Mod está reflejada en `native/src/abi.rs`.
