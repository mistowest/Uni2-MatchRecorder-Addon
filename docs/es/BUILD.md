# Compilación, pruebas y release

> [English](../BUILD.md) · [Português (Brasil)](../pt-BR/BUILD.md) · **Español**

## Visión general

`MatchRecorderCore.dll` es un binario **Win32 x86 (PE32)** compilado a partir del workspace Rust
en la raíz del repositorio y enlazado con las bibliotecas estáticas FFmpeg 7.1.1 y x264. Las
bibliotecas estáticas se generan localmente desde las fuentes fijadas en `third_party/dist` con
`make deps`. GitHub Releases no ofrece un asset separado de dependencias. El complemento Lua y el
logo se copian sin cambios.

```
src/*.rs (match-recorder-core) + native/src/*.rs (match-recorder-native)
        + FFmpeg/x264 estáticos (third_party/dist) + FFI Win32/D3D9
        │  rustc / cargo (i686-pc-windows-gnu, enlazador GNU)
        ▼
build/MatchRecorderCore.dll  (exports UNI2_AddonInit / UNI2_AddonShutdown)
        │  make package
        ▼
dist/MatchRecorder-<versión>.zip
  └── MatchRecorder/{addon.ini, main.lua, ui/logo.png, MatchRecorderCore.dll}
```

`make build` compila `target/i686-pc-windows-gnu/release/match_recorder_native.dll` y lo instala
como `build/MatchRecorderCore.dll`. `make package` compila la DLL y escribe el zip de release y su
checksum `.sha256` en `dist/`. La instalación en `UNI2-IM/Addons/MatchRecorder/` es un paso aparte:
extrae el zip o copia los cuatro archivos de ejecución (o usa tu gestor de mods).

## Requisitos previos

- Linux x86_64 (probado en Ubuntu 22.04) con `make`, `bash`, `python3` (armado del zip), `curl`,
  `tar`, `xz` y `sha256sum`.
- **Rust stable (>= 1.80)** con el target **`i686-pc-windows-gnu`**
  (`rustup target add i686-pc-windows-gnu`) y Cargo.
- **Toolchain GNU MinGW-w64 i686** — en Debian/Ubuntu, `gcc-mingw-w64-i686` y
  `binutils-mingw-w64-i686` proporcionan `i686-w64-mingw32-gcc`, `i686-w64-mingw32-ar`,
  `i686-w64-mingw32-ranlib` e `i686-w64-mingw32-objdump`. El **mismo** toolchain compila las
  bibliotecas estáticas FFmpeg/x264 y enlaza la DLL Rust. No lo mezcles con llvm-mingw: el Makefile
  rechaza LLVM/Clang y toolchains distintos entre dependencias y enlazador, en lugar de fallar
  después con símbolos ausentes de `libgcc` o `ftime32`.
- **NASM** (paquete `nasm`; 2.16.03 probado) para los fuentes de ensamblador de x264/FFmpeg.
  Instálalo en el `PATH` o pasa `NASM=/ruta/a/nasm`.
- La ABI de la API v7 de UNI2-IM Addon está reflejada en `native/src/abi.rs`.

Las bibliotecas estáticas de FFmpeg/x264 no se guardan en git. `make deps` descarga los tarballs
fijados, verifica sus checksums SHA-256 y los compila en `third_party/dist` (detalles en
[../../third_party/README.md](../../third_party/README.md)). GitHub Releases no ofrece un ZIP
precompilado de estas dependencias.

El Makefile detecta `i686-w64-mingw32-gcc` en el `PATH` (con fallback a `/usr/bin`), pasa ese
compilador explícitamente a Cargo como enlazador Rust y registra la versión del compilador, las
versiones fijadas y la configuración de build en `third_party/dist/.matchrecorder-deps`. `make deps`
recompila cuando el compilador registrado ya no coincide, y `make build` rechaza un directorio de
dependencias generado por otro toolchain o sin manifiesto.

## Bibliotecas de terceros

```bash
make deps
```

Compila x264 (commit `c24e06c2e184345ceb33eb20a15d1024d9fd3497`) y FFmpeg 7.1.1 como bibliotecas
estáticas i686 mínimas, con el prefijo neutro `/opt/uni2-mr`:

- bibliotecas FFmpeg: `libavformat`, `libavcodec`, `libavutil`, `libswscale`, `libswresample`;
- componentes FFmpeg: decodificador/parser H.264, codificadores AAC y libx264, muxers MP4/Matroska,
  demuxers Matroska/MOV, protocolo `file` (`--enable-gpl --enable-libx264`, sin red, avdevice,
  avfilter ni postproc);
- biblioteca estática x264 sin CLI, OpenCL, lavf, ffms, gpac, swscale, avs ni soporte entrelazado;
- salida instalada: `third_party/dist/include/` y seis archivos `.a` en `third_party/dist/lib/`.

Solo se compilan y conservan las seis bibliotecas que enlaza la DLL. Versiones exactas, URLs,
checksums y notas de cumplimiento GPL en [../../third_party/SOURCES.md](../../third_party/SOURCES.md).

## Compilar la DLL

```bash
make deps        # una vez: genera third_party/dist
make build
```

Objetivos del Makefile raíz:

| Objetivo | Descripción |
|---|---|
| `make check-env` | Valida `Version` en `addon/addon.ini` y `NATIVE_VERSION` en `src/platform.rs`, y comprueba las bibliotecas estáticas |
| `make check-rust` | Comprueba que Cargo y el target Rust estén instalados |
| `make deps` | Descarga (con SHA-256) y compila FFmpeg 7.1.1 + x264 en `third_party/dist` |
| `make build` (o `make`) | Compila la DLL Rust en `target/` y la copia a `build/MatchRecorderCore.dll` |
| `make package` | Compila la DLL y crea `dist/MatchRecorder-<versión>.zip` + `.sha256` |
| `make release-deps` | Objetivo local heredado: crea ZIP de dependencias + checksum; GitHub Actions no lo usa |
| `make release` | Objetivo local heredado: crea paquetes del complemento, dependencias y fuentes; GitHub Actions no lo usa |
| `make clean` | Elimina `build/`, `dist/` y el directorio `target/` de Cargo |
| `make distclean` | `clean` + `third_party/dist/`, `third_party/cache/` y `third_party/src/` |

Variables opcionales:

| Variable | Predeterminado | Descripción |
|---|---|---|
| `TC` | directorio de `i686-w64-mingw32-gcc` en el `PATH`, si no `/usr/bin` | Directorio `bin/` de GNU MinGW-w64 i686 usado en `make deps` y en el enlace Rust |
| `NASM` | `nasm` del `PATH` | Ejecutable de NASM |
| `JOBS` | `nproc` | Trabajos en paralelo de `make deps` |
| `FFMPEG_DIST` | `third_party/dist` | Prefijo de instalación de `include/` y `lib/` (FFmpeg/x264 estáticos) |
| `DEPS_CACHE` | `third_party/cache` | Caché de los tarballs de fuentes verificados |
| `DEPS_PREFIX` | `/opt/uni2-mr` | Prefijo de configure incrustado en las bibliotecas estáticas |
| `CARGO` | `cargo` | Ejecutable de Cargo |
| `RUST_TARGET` | `i686-pc-windows-gnu` | Target Rust de la DLL |
| `CARGO_TARGET_DIR` | `target` | Directorio de build de Cargo |
| `RUST_LINKER` | `$(TC)/i686-w64-mingw32-gcc` | Enlazador Rust Windows GNU; debe coincidir con el toolchain que generó `third_party/dist` (normalmente no lo definas) |
| `BUILD_DIR` | `build` | Directorio de salida/build |
| `DIST_DIR` | `dist` | Directorio de los assets de release |
| `VERSION` | leída de `addon/addon.ini` | Sobrescribe la versión del paquete (`x.y.z`) |

El Makefile ejecuta:

```bash
FFMPEG_DIST="$PWD/third_party/dist" \
  CARGO_TARGET_I686_PC_WINDOWS_GNU_LINKER="$TC/i686-w64-mingw32-gcc" \
  cargo build --locked -p match-recorder-native \
  --target i686-pc-windows-gnu --release
```

`native/build.rs` localiza las bibliotecas estáticas en `FFMPEG_DIST` (predeterminado
`third_party/dist`), exige que el manifiesto `.matchrecorder-deps` coincida con las
versiones/configuración fijadas, imprime la ruta de búsqueda y enlaza:

```
avformat avcodec swresample swscale avutil x264 bcrypt ole32 shell32
```

También pasa `-Wl,--kill-at` para el target Windows GNU, de modo que los exports `extern "system"`
queden sin decoración. Cuando no hay ninguna biblioteca FFmpeg presente (por ejemplo en el check de
CI de Rust), la compilación sigue funcionando sin la cfg `ffmpeg` y usa el fallback honesto
`UnavailableMediaBackend`. Un directorio incompleto o sin manifiesto se rechaza en vez de enlazarse
por accidente.

Comprobar los exports:

```bash
i686-w64-mingw32-objdump -p build/MatchRecorderCore.dll | sed -n '/Export Table/,/Import Table/p'
# 1  0x...  UNI2_AddonInit
# 2  0x...  UNI2_AddonShutdown
```

### Notas de compilación

- `-Wl,--kill-at` elimina la decoración `@N` de los exports `__stdcall`, que es lo que UNI2-IM busca
  (`UNI2_AddonInit`, `UNI2_AddonShutdown`).
- `native/src/abi.rs` refleja la API v7 de UNI2-IM Addon con el mismo layout de punteros que la tabla
  de callbacks proporcionada por el host.
- El backend de medios usa FFI manual de Win32, D3D9, WASAPI y FFmpeg. Todo layout de struct FFmpeg
  tiene aserciones de tamaño/offset en tiempo de compilación para la ABI i686; la configuración de
  FFmpeg queda fijada por `make deps`.
- La DLL importa solo DLLs del sistema (`KERNEL32`, `msvcrt`, `ole32`, `SHELL32`, `USER32`,
  `USERENV`, `WS2_32`, `bcrypt`, `NTDLL`, además de forwarding de API sets de Windows); FFmpeg y x264
  son estáticos y el soporte de red no se compila.
- El catálogo nativo de mensajes está en `src/i18n.rs` (`en`, `pt-BR`, `es`). Al añadir un mensaje
  nativo, agrega la clave al catálogo y usa los helpers de localización del controlador.

### Recompilar en Windows

El código es Rust (edición 2021, MSRV 1.80) con FFI Win32/D3D9 y no usa APIs exclusivas de Linux.
Para generar la DLL en Windows:

1. Instala un toolchain Rust con el target **i686-pc-windows-gnu** y un enlazador/toolchain GNU
   MinGW-w64 de 32 bits (por ejemplo MSYS2 `mingw-w64-i686-gcc`).
2. Compila localmente las bibliotecas estáticas i686 de FFmpeg/x264 según
   [../../third_party/README.md](../../third_party/README.md), o define `FFMPEG_DIST` apuntando a un
   prefijo existente.
3. Ejecuta `cargo build --locked -p match-recorder-native --target i686-pc-windows-gnu --release` y
   copia `target/i686-pc-windows-gnu/release/match_recorder_native.dll` a `MatchRecorderCore.dll`.

En tiempo de ejecución en Windows, la DLL solo depende de las DLLs del sistema indicadas y del juego.

## Instalar en el complemento (manual)

`make package` escribe el zip de release en `dist/`; copia o extrae su contenido en la carpeta del mod:

- `build/MatchRecorderCore.dll` → `UNI2-IM/Addons/MatchRecorder/MatchRecorderCore.dll`
- `addon/main.lua` → `UNI2-IM/Addons/MatchRecorder/main.lua`
- `addon/addon.ini` → `UNI2-IM/Addons/MatchRecorder/addon.ini`
- `addon/ui/logo.png` → `UNI2-IM/Addons/MatchRecorder/ui/logo.png`

O simplemente extrae `dist/MatchRecorder-<versión>.zip` en `UNI2-IM/Addons/` (el zip ya contiene la
carpeta `MatchRecorder/`). En la instalación estándar de Steam Linux, ese directorio es:
`$HOME/.local/share/Steam/steamapps/common/UNDER NIGHT IN-BIRTH II Sys Celes/UNI2-IM/Addons/`.

`ipc/` y `work/` se crean en tiempo de ejecución.

## Pruebas

Ejecuta desde la raíz del repositorio:

```bash
cargo fmt --all -- --check
cargo test --workspace --all-targets
cargo clippy --workspace --all-targets -- -D warnings
```

Las pruebas del workspace cubren el contrato del controlador independiente de plataforma
(parse/encode del protocolo v1, estado de sesión/jobs, historial, localización, settings, comandos,
recuperación y finalización) y detalles del adaptador nativo (layout de la ABI, helpers de
IPC/plataforma, logging, backend de fallback). El workflow Rust de CI también ejecuta:

```bash
cargo check -p match-recorder-native --target i686-pc-windows-gnu
# tras instalar el enlazador GNU MinGW:
cargo build -p match-recorder-native --target i686-pc-windows-gnu --release
```

y verifica los exports de la DLL PE32 i386 generada. Con las bibliotecas FFmpeg disponibles, pasa
`FFMPEG_DIST=/ruta/a/dist` para habilitar el backend de medios real en la compilación Windows.

Comprobación de sintaxis de Lua (opcional, si `luacheck` está disponible):

```bash
luacheck addon/main.lua
```

## Empaquetado y GitHub Releases

El workflow automatizado de GitHub Actions compila la DLL nativa, crea el paquete del complemento, valida la arquitectura Win32 x86 y las exportaciones requeridas, comprueba el checksum y publica **solamente**:

- `MatchRecorder-<versión>.zip` — complemento completo para instalar (archivos Lua, logo, manifiesto y DLL).
- `MatchRecorder-<versión>.zip.sha256` — checksum del paquete.

El workflow instala el toolchain GNU MinGW-w64 i686 y NASM, ejecuta `make deps` para compilar las bibliotecas estáticas FFmpeg/x264 que necesita la DLL y después ejecuta `make package` con el mismo enlazador GNU MinGW para generar `MatchRecorderCore.dll`. Estas bibliotecas quedan enlazadas dentro de la DLL; no se adjunta al GitHub Release ningún ejecutable FFmpeg, ZIP separado de dependencias ni archivo de fuentes FFmpeg/x264.

Para compilar localmente:

```bash
make deps
make package
```

Esto genera los mismos dos archivos del paquete en `dist/`. El Makefile conserva los objetivos opcionales `make release-deps` y `make release` para preparar bundles de dependencias/fuentes en local; **no se utilizan en el workflow automatizado de GitHub Release**.

La DLL enlaza estáticamente FFmpeg y x264 con configuración GPL. Publicar solamente el ZIP instalable no elimina las obligaciones aplicables de proporcionar el código fuente correspondiente. Las URL, checksums, versiones, receta de compilación y licencias están documentadas en [../../third_party/SOURCES.md](../../third_party/SOURCES.md). El paquete del complemento no es una distribución independiente de FFmpeg.

El release normal se publica ejecutando el workflow en [GitHub Actions](https://github.com/mistowest/Uni2-MatchRecorder-Addon/actions/workflows/release.yml) o enviando una etiqueta de versión que coincida con `addon/addon.ini`. El workflow obtiene la etiqueta de esa versión y rechaza las etiquetas enviadas con una versión diferente.

`dist/MatchRecorder-<versión>.zip` contiene la carpeta `MatchRecorder/` con `addon.ini`, `main.lua`, `ui/logo.png` y `MatchRecorderCore.dll` (no incluye `ipc/` ni `work/`). La versión se lee de `addon/addon.ini` y se comprueba contra `NATIVE_VERSION` en `src/platform.rs` y `VERSION` en `addon/main.lua`. Extrae el ZIP en la carpeta de complementos de UNI2-IM para instalar.

## Archivos generados

Ignorados por git:

- `build/` — copia de la DLL compilada y directorios temporales de empaquetado.
- `dist/` — ZIP del complemento y checksum generados por `make package` (el objetivo local opcional `make release` también crea bundles adicionales).
- `target/` — salida de compilación incremental de Cargo.
- `third_party/dist/` — bibliotecas y headers generados localmente por `make deps`.
- `third_party/cache/` — tarballs de fuentes descargados y verificados.
- `third_party/src/` — árbol temporal de build y logs durante `make deps`.
- `*.dll`, `*.pdb`, `*.o`, `*.obj`, `*.exe` — artefactos locales de compilación.
