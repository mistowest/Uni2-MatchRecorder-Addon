# Compilación, pruebas y release

> [English](../BUILD.md) · [Português (Brasil)](../pt-BR/BUILD.md) · **Español**

## Visión general

La DLL `MatchRecorderCore.dll` es un binario **Win32 x86 (PE32)** estático, compilado en Linux con
llvm-mingw i686. Incluye FFmpeg 7.1.1 y x264; las bibliotecas estáticas se generan desde las fuentes
fijadas en `third_party/dist` con `make deps` (o se restauran desde el asset ya compilado del
release). El complemento Lua y el logo se copian sin cambios.

```
native/src/*.cpp + native/include/AddonApi.h + FFmpeg/x264 estáticos (third_party/dist)
        │  llvm-mingw i686 (C++17)
        ▼
build/MatchRecorderCore.dll  (exports UNI2_AddonInit / UNI2_AddonShutdown)
        │  make package
        ▼
dist/MatchRecorder-<versión>.zip
  └── MatchRecorder/{addon.ini, main.lua, ui/logo.png, MatchRecorderCore.dll}
```

`make package` compila la DLL y escribe el zip de release y su checksum `.sha256` en `dist/`. La
instalación en `UNI2-IM/Addons/MatchRecorder/` es un paso aparte: extrae el zip o copia los cuatro
archivos de ejecución (o usa tu gestor de mods).

## Requisitos previos

- Linux x86_64 (probado en Ubuntu 22.04) con `make`, `bash`, `python3` (armado del zip), `curl`,
  `tar`, `xz` y `sha256sum`.
- **llvm-mingw i686** — probado con `llvm-mingw-20261215-msvcrt-ubuntu-22.04-x86_64` (binarios
  `i686-w64-mingw32-clang++`, `i686-w64-mingw32-gcc`, `i686-w64-mingw32-ar`,
  `i686-w64-mingw32-ranlib` e `i686-w64-mingw32-objdump`). El Makefile lo busca por defecto en
  `$HOME/build-uni2-mr/toolchain/llvm-mingw-20261215-msvcrt-ubuntu-22.04-x86_64/bin`; usa
  `TC=/ruta/a/bin` para indicar otra ubicación.
- **NASM 2.16.03** para los fuentes de ensamblador de x264/FFmpeg. El Makefile usa el `nasm` del
  `PATH` si existe; si no, `$HOME/build-uni2-mr/nasm/nasm`. Usa `NASM=/ruta/a/nasm` para indicar otro
  ejecutable.
- `native/include/AddonApi.h` (API de complementos v7) está incluido en el repositorio.

Las bibliotecas estáticas de FFmpeg/x264 no se guardan en git. `make deps` descarga los tarballs
fijados, verifica sus checksums SHA-256 y los compila en `third_party/dist` (detalles en
[../../third_party/README.md](../../third_party/README.md)). Como alternativa, descarga
`MatchRecorder-<versión>-win32-deps.zip` desde GitHub Releases y extráelo en la raíz del repositorio;
deja `third_party/dist` con los mismos headers y bibliotecas.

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
| `make check-env` | Valida `Version` en `addon/addon.ini`, el compilador y las bibliotecas estáticas |
| `make deps` | Descarga (con SHA-256) y compila FFmpeg 7.1.1 + x264 en `third_party/dist` |
| `make build` (o `make`) | Compila `build/MatchRecorderCore.dll` |
| `make package` | Compila la DLL y crea `dist/MatchRecorder-<versión>.zip` + `.sha256` |
| `make release-deps` | Crea `dist/MatchRecorder-<versión>-win32-deps.zip` + `.sha256` (bibliotecas + licencias) |
| `make release` | Crea todos los assets en `dist/`: zip del complemento, zip de dependencias y los dos tarballs de fuentes |
| `make test-tools` | Compila los harnesses de prueba en `tests/*.exe` |
| `make clean` | Elimina `build/`, `dist/`, `tests/*.exe`, `tests/harness_work/`, `tests/capture_work/` |
| `make distclean` | `clean` + `third_party/dist/`, `third_party/cache/` y `third_party/src/` |

Variables opcionales:

| Variable | Predeterminado | Descripción |
|---|---|---|
| `TC` | `$HOME/build-uni2-mr/toolchain/llvm-mingw-20261215-msvcrt-ubuntu-22.04-x86_64/bin` | Directorio `bin/` de llvm-mingw i686 |
| `NASM` | `nasm` del `PATH`, si no `$HOME/build-uni2-mr/nasm/nasm` | Ejecutable de NASM |
| `JOBS` | `nproc` | Trabajos en paralelo de `make deps` |
| `FFMPEG_DIST` | `third_party/dist` | Prefijo de instalación de `include/` y `lib/` (FFmpeg/x264 estáticos) |
| `DEPS_CACHE` | `third_party/cache` | Caché de los tarballs de fuentes verificados |
| `DEPS_PREFIX` | `/opt/uni2-mr` | Prefijo de configure incrustado en las bibliotecas estáticas |
| `BUILD_DIR` | `build` | Directorio de salida/build |
| `DIST_DIR` | `dist` | Directorio de los assets de release |
| `VERSION` | leída de `addon/addon.ini` | Sobrescribe la versión del paquete (`x.y.z`) |

El Makefile compila, con `-std=c++17 -O2 -Wall -Wno-unused-function`:

`json.cpp`, `util.cpp`, `i18n.cpp`, `audio_capture.cpp`, `recorder.cpp`, `controller.cpp`,
`dllmain.cpp`.

Y enlaza:

```bash
i686-w64-mingw32-clang++ -shared -static -o build/MatchRecorderCore.dll \
  build/obj/*.o -Wl,--kill-at \
  -Lthird_party/dist/lib -lavformat -lavcodec -lswresample -lswscale -lavutil -lx264 \
  -lbcrypt -lole32 -lshell32
```

Comprobar los exports:

```bash
i686-w64-mingw32-objdump -p build/MatchRecorderCore.dll | sed -n '/Export Table/,/Import Table/p'
# 1  0x...  UNI2_AddonInit
# 2  0x...  UNI2_AddonShutdown
```

### Notas de compilación

- `-Wl,--kill-at` elimina la decoración `@N` de los exports `__stdcall`, que es lo que UNI2-IM busca
  (`UNI2_AddonInit`, `UNI2_AddonShutdown`).
- `dllmain.cpp` incluye la API v7 (`native/include/AddonApi.h`) y usa solo Win32 + D3D9.
- La DLL importa solo DLLs del sistema (`bcrypt`, `KERNEL32`, `msvcrt`, `ole32`, `SHELL32`);
  FFmpeg y x264 son estáticos y el soporte de red no se compila.
- Warnings conocidos e inofensivos: `delete` en una clase con destructor no virtual en
  `audio_capture.cpp`, campos sin usar en `recorder.h` y precedencia de `&&`/`||` en `util.cpp`.
- El catálogo nativo de mensajes es `native/src/i18n.cpp` (tabla con columnas `en`, `pt-BR` y `es`).
  Al añadir un mensaje nativo, agrega la clave al catálogo y usa `Tr`/`Trf`.

### Recompilar en Windows

El código es C++17 + Win32/D3D9 y no usa APIs exclusivas de Linux. Para generar la DLL en Windows:

1. Instala un toolchain **i686 MinGW/LLVM-MinGW** (32 bits, p. ej. MSYS2 `mingw-w64-i686-gcc` o
   llvm-mingw i686).
2. Obtén las bibliotecas estáticas i686: extrae `MatchRecorder-<versión>-win32-deps.zip` del release
   en la raíz del repositorio (proporciona `third_party/dist/include` y `third_party/dist/lib`) o
   recompila FFmpeg/x264 para el mismo ABI según [../../third_party/README.md](../../third_party/README.md).
3. Compila los mismos `native/src/*.cpp` con
   `-std=c++17 -O2 -Inative/include -Ithird_party/dist/include` y enlaza como DLL con las mismas
   bibliotecas (`-Wl,--kill-at` en lld/MinGW).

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

Detalles en [../../tests/README.md](../../tests/README.md). Resumen:

```bash
make deps
make build
make test-tools   # compila tests/*.exe con el mismo toolchain

cd tests
rm -rf harness_work
WINE="$HOME/.local/share/Steam/compatibilitytools.d/GE-Proton11-17-x86_64/files/bin/wine"
PFX="$HOME/.local/share/Steam/steamapps/compatdata/2076010/pfx"
WINEDEBUG=-all WINEPREFIX="$PFX" "$WINE" ./dll_harness.exe

# Opcional: probar la localización nativa
MR_HARNESS_LANG=pt-BR WINEDEBUG=-all WINEPREFIX="$PFX" "$WINE" ./dll_harness.exe
```

El harness crea `tests/harness_work/` (se puede borrar después). `capture_harness.cpp` (D3D9 falso +
DirectSound) prueba la captura real y crea `tests/capture_work/`; los comandos están en
[../../tests/README.md](../../tests/README.md).

Comprobación de sintaxis de Lua (opcional, si `luacheck` está disponible):

```bash
luacheck addon/main.lua
```

## Empaquetado y GitHub Releases

El workflow automatizado de GitHub Actions compila la DLL nativa, crea el paquete del complemento, valida la arquitectura Win32 x86 y las exportaciones requeridas, comprueba el checksum y publica **solamente**:

- `MatchRecorder-<versión>.zip` — complemento completo para instalar (archivos Lua, logo, manifiesto y DLL).
- `MatchRecorder-<versión>.zip.sha256` — checksum del paquete.

El workflow ejecuta `make deps` para compilar las bibliotecas estáticas FFmpeg/x264 que necesita la DLL y después ejecuta `make package`. Estas bibliotecas quedan enlazadas dentro de `MatchRecorderCore.dll`; no se adjunta al GitHub Release ningún ejecutable FFmpeg, ZIP separado de dependencias ni archivo de fuentes FFmpeg/x264.

Para compilar localmente:

```bash
make deps
make package
```

Esto genera los mismos dos archivos del paquete en `dist/`. El Makefile conserva los objetivos opcionales `make release-deps` y `make release` para preparar bundles de dependencias/fuentes en local; **no se utilizan en el workflow automatizado de GitHub Release**.

La DLL enlaza estáticamente FFmpeg y x264 con configuración GPL. Publicar solamente el ZIP instalable no elimina las obligaciones aplicables de proporcionar el código fuente correspondiente. Las URL, checksums, versiones, receta de compilación y licencias están documentadas en [../../third_party/SOURCES.md](../../third_party/SOURCES.md). El paquete del complemento no es una distribución independiente de FFmpeg.

El release normal se publica ejecutando el workflow en [GitHub Actions](https://github.com/mistowest/Uni2-MatchRecorder-Addon/actions/workflows/release.yml) o enviando una etiqueta de versión que coincida con `addon/addon.ini`. El workflow obtiene la etiqueta de esa versión y rechaza las etiquetas enviadas con una versión diferente.

`dist/MatchRecorder-<versión>.zip` contiene la carpeta `MatchRecorder/` con `addon.ini`, `main.lua`, `ui/logo.png` y `MatchRecorderCore.dll` (no incluye `ipc/` ni `work/`). La versión se lee de `addon/addon.ini` y se comprueba contra `kNativeVersion` en `native/src/util.h` y `VERSION` en `addon/main.lua`. Extrae el ZIP en la carpeta de complementos de UNI2-IM para instalar.

## Archivos generados

Ignorados por git:

- `build/` — objetos, DLL compilada y directorios temporales de empaquetado.
- `dist/` — zips/checksums de release y tarballs de fuentes (`make package`, `make release`).
- `third_party/dist/` — bibliotecas y headers generados por `make deps` (o extraídos del asset de deps).
- `third_party/cache/` — tarballs de fuentes descargados y verificados.
- `third_party/src/` — árbol temporal de build y logs durante `make deps`.
- `tests/harness_work/` — directorio temporal de `dll_harness`.
- `tests/capture_work/` — directorio temporal de `capture_harness` (D3D9 falso + DirectSound).
- `*.exe`, `*.o` — binarios de prueba/objetos.
