# Compilação, testes e release

> [English](../BUILD.md) · **Português (Brasil)** · [Español](../es/BUILD.md)

## Visão geral

A DLL `MatchRecorderCore.dll` é um binário **Win32 x86 (PE32)** estático, compilado no Linux com
llvm-mingw i686. Ela embute FFmpeg 7.1.1 e x264; as bibliotecas estáticas são geradas a partir das
fontes fixadas em `third_party/dist` pelo `make deps` (ou restauradas do asset pronto de release). O
add-on Lua e o logo são copiados sem transformação.

```
native/src/*.cpp + native/include/AddonApi.h + FFmpeg/x264 estáticos (third_party/dist)
        │  llvm-mingw i686 (C++17)
        ▼
build/MatchRecorderCore.dll  (exports UNI2_AddonInit / UNI2_AddonShutdown)
        │  make package
        ▼
dist/MatchRecorder-<versão>.zip
  └── MatchRecorder/{addon.ini, main.lua, ui/logo.png, MatchRecorderCore.dll}
```

O `make package` compila a DLL e grava o zip de release e seu checksum `.sha256` em `dist/`. A
instalação em `UNI2-IM/Addons/MatchRecorder/` é uma etapa separada: extraia o zip ou copie os quatro
arquivos de execução (ou use o gerenciador de mods).

## Pré-requisitos

- Linux x86_64 (testado em Ubuntu 22.04) com `make`, `bash`, `python3` (montagem do zip), `curl`,
  `tar`, `xz` e `sha256sum`.
- **llvm-mingw i686** — testado com `llvm-mingw-20261215-msvcrt-ubuntu-22.04-x86_64` (binários
  `i686-w64-mingw32-clang++`, `i686-w64-mingw32-gcc`, `i686-w64-mingw32-ar`,
  `i686-w64-mingw32-ranlib` e `i686-w64-mingw32-objdump`). O Makefile procura por padrão em
  `$HOME/build-uni2-mr/toolchain/llvm-mingw-20261215-msvcrt-ubuntu-22.04-x86_64/bin`; use
  `TC=/caminho/para/bin` para apontar para outro local.
- **NASM 2.16.03** para os fontes de assembly do x264/FFmpeg. O Makefile usa o `nasm` do `PATH` se
  existir e, caso contrário, `$HOME/build-uni2-mr/nasm/nasm`; use `NASM=/caminho/para/nasm` para
  indicar outro executável.
- `native/include/AddonApi.h` (API de add-on v7) já incluído no repositório.

As bibliotecas estáticas FFmpeg/x264 não ficam no git. O `make deps` baixa os tarballs fixados,
confere os checksums SHA-256 e compila tudo em `third_party/dist` (detalhes em
[../../third_party/README.md](../../third_party/README.md)). Como alternativa, baixe
`MatchRecorder-<versão>-win32-deps.zip` nos GitHub Releases e extraia na raiz do repositório; ele
popula `third_party/dist` com os mesmos headers e bibliotecas.

## Bibliotecas de terceiros

```bash
make deps
```

Compila o x264 (commit `c24e06c2e184345ceb33eb20a15d1024d9fd3497`) e o FFmpeg 7.1.1 como bibliotecas
estáticas i686 mínimas, com prefixo neutro `/opt/uni2-mr`:

- bibliotecas FFmpeg: `libavformat`, `libavcodec`, `libavutil`, `libswscale`, `libswresample`;
- componentes FFmpeg: decoder/parser H.264, encoders AAC e libx264, muxers MP4/Matroska, demuxers
  Matroska/MOV, protocolo `file` (`--enable-gpl --enable-libx264`, sem rede, avdevice, avfilter ou
  postproc);
- biblioteca estática x264 sem CLI, OpenCL, lavf, ffms, gpac, swscale, avs ou suporte entrelaçado;
- saída instalada: `third_party/dist/include/` e seis arquivos `.a` em `third_party/dist/lib/`.

Apenas as seis bibliotecas linkadas pela DLL são compiladas e mantidas. Versões exatas, URLs,
checksums e notas de conformidade GPL estão em
[../../third_party/SOURCES.md](../../third_party/SOURCES.md).

## Compilar a DLL

```bash
make deps        # uma vez: gera third_party/dist
make build
```

Alvos do Makefile na raiz:

| Alvo | Descrição |
|---|---|
| `make check-env` | Valida `Version` em `addon/addon.ini`, o compilador e as bibliotecas estáticas |
| `make deps` | Baixa (com SHA-256) e compila FFmpeg 7.1.1 + x264 em `third_party/dist` |
| `make build` (ou `make`) | Compila `build/MatchRecorderCore.dll` |
| `make package` | Compila a DLL e cria `dist/MatchRecorder-<versão>.zip` + `.sha256` |
| `make release-deps` | Cria `dist/MatchRecorder-<versão>-win32-deps.zip` + `.sha256` (bibliotecas + licenças) |
| `make release` | Cria todos os assets em `dist/`: zip do add-on, zip de dependências e os dois tarballs de fonte |
| `make test-tools` | Compila os harnesses de teste em `tests/*.exe` |
| `make clean` | Remove `build/`, `dist/`, `tests/*.exe`, `tests/harness_work/`, `tests/capture_work/` |
| `make distclean` | `clean` + `third_party/dist/`, `third_party/cache/` e `third_party/src/` |

Variáveis opcionais:

| Variável | Padrão | Descrição |
|---|---|---|
| `TC` | `$HOME/build-uni2-mr/toolchain/llvm-mingw-20261215-msvcrt-ubuntu-22.04-x86_64/bin` | Diretório `bin/` do llvm-mingw i686 |
| `NASM` | `nasm` do `PATH`, senão `$HOME/build-uni2-mr/nasm/nasm` | Executável do NASM |
| `JOBS` | `nproc` | Trabalhos paralelos do `make deps` |
| `FFMPEG_DIST` | `third_party/dist` | Prefixo de instalação de `include/` e `lib/` (FFmpeg/x264 estáticos) |
| `DEPS_CACHE` | `third_party/cache` | Cache dos tarballs de fonte verificados |
| `DEPS_PREFIX` | `/opt/uni2-mr` | Prefixo de configure embutido nas bibliotecas estáticas |
| `BUILD_DIR` | `build` | Diretório de saída/build |
| `DIST_DIR` | `dist` | Diretório dos assets de release |
| `VERSION` | lida de `addon/addon.ini` | Sobrescreve a versão do pacote (`x.y.z`) |

O Makefile compila, com `-std=c++17 -O2 -Wall -Wno-unused-function`:

`json.cpp`, `util.cpp`, `i18n.cpp`, `audio_capture.cpp`, `recorder.cpp`, `controller.cpp`,
`dllmain.cpp`.

E linka:

```bash
i686-w64-mingw32-clang++ -shared -static -o build/MatchRecorderCore.dll \
  build/obj/*.o -Wl,--kill-at \
  -Lthird_party/dist/lib -lavformat -lavcodec -lswresample -lswscale -lavutil -lx264 \
  -lbcrypt -lole32 -lshell32
```

Conferir os exports:

```bash
i686-w64-mingw32-objdump -p build/MatchRecorderCore.dll | sed -n '/Export Table/,/Import Table/p'
# 1  0x...  UNI2_AddonInit
# 2  0x...  UNI2_AddonShutdown
```

### Observações de compilação

- `-Wl,--kill-at` remove a decoração `@N` dos exports `__stdcall`, que é o que o UNI2-IM procura
  (`UNI2_AddonInit`, `UNI2_AddonShutdown`).
- `dllmain.cpp` inclui a API v7 (`native/include/AddonApi.h`) e usa apenas Win32 + D3D9.
- A DLL importa somente DLLs do sistema (`bcrypt`, `KERNEL32`, `msvcrt`, `ole32`, `SHELL32`); FFmpeg e
  x264 são estáticos e o suporte a rede não é compilado.
- Warnings conhecidos e inofensivos: `delete` em classe com destrutor não virtual em
  `audio_capture.cpp`, campos não usados em `recorder.h` e precedência de `&&`/`||` em `util.cpp`.
- O catálogo nativo de mensagens é `native/src/i18n.cpp` (tabela com colunas `en`, `pt-BR` e `es`).
  Ao adicionar uma mensagem nativa, acrescente a chave ao catálogo e use `Tr`/`Trf`.

### Recompilar no Windows

O código é C++17 + Win32/D3D9 e não usa APIs exclusivas do Linux. Para gerar a DLL no Windows:

1. Instale um toolchain **i686 MinGW/LLVM-MinGW** (32-bit, ex.: MSYS2 `mingw-w64-i686-gcc` ou
   llvm-mingw i686).
2. Obtenha as bibliotecas estáticas i686: extraia `MatchRecorder-<versão>-win32-deps.zip` do release
   na raiz do repositório (fornece `third_party/dist/include` e `third_party/dist/lib`) ou recompile
   FFmpeg/x264 para o mesmo ABI conforme [../../third_party/README.md](../../third_party/README.md).
3. Compile os mesmos `native/src/*.cpp` com
   `-std=c++17 -O2 -Inative/include -Ithird_party/dist/include` e linke como DLL com as mesmas
   bibliotecas (`-Wl,--kill-at` no lld/MinGW).

Em tempo de execução no Windows, a DLL depende apenas das DLLs do sistema citadas e do jogo.

## Instalar no add-on (manual)

O `make package` grava o zip de release em `dist/`; copie ou extraia o conteúdo para a pasta do mod:

- `build/MatchRecorderCore.dll` → `UNI2-IM/Addons/MatchRecorder/MatchRecorderCore.dll`
- `addon/main.lua` → `UNI2-IM/Addons/MatchRecorder/main.lua`
- `addon/addon.ini` → `UNI2-IM/Addons/MatchRecorder/addon.ini`
- `addon/ui/logo.png` → `UNI2-IM/Addons/MatchRecorder/ui/logo.png`

Ou simplesmente extraia `dist/MatchRecorder-<versão>.zip` em `UNI2-IM/Addons/` (o zip já contém a
pasta `MatchRecorder/`). No Steam Linux padrão, o diretório é:
`$HOME/.local/share/Steam/steamapps/common/UNDER NIGHT IN-BIRTH II Sys Celes/UNI2-IM/Addons/`.

`ipc/` e `work/` são criados em runtime.

## Testes

Detalhes em [../../tests/README.md](../../tests/README.md). Resumo:

```bash
make deps
make build
make test-tools   # compila tests/*.exe com o mesmo toolchain

cd tests
rm -rf harness_work
WINE="$HOME/.local/share/Steam/compatibilitytools.d/GE-Proton11-17-x86_64/files/bin/wine"
PFX="$HOME/.local/share/Steam/steamapps/compatdata/2076010/pfx"
WINEDEBUG=-all WINEPREFIX="$PFX" "$WINE" ./dll_harness.exe

# Opcional: testar a localização nativa
MR_HARNESS_LANG=pt-BR WINEDEBUG=-all WINEPREFIX="$PFX" "$WINE" ./dll_harness.exe
```

O harness cria `tests/harness_work/` (pode apagar depois). O `capture_harness.cpp` (D3D9 falso +
DirectSound) testa a captura real e gera `tests/capture_work/`; os comandos estão em
[../../tests/README.md](../../tests/README.md).

Checagem de sintaxe do Lua (opcional, se `luacheck` estiver disponível):

```bash
luacheck addon/main.lua
```

## Empacotamento e GitHub Releases

```bash
make package
# gera dist/MatchRecorder-<versão>.zip e dist/MatchRecorder-<versão>.zip.sha256

make release
# gera também:
#   dist/MatchRecorder-<versão>-win32-deps.zip (+ .sha256)
#   dist/ffmpeg-7.1.1.tar.xz
#   dist/x264-c24e06c2e184345ceb33eb20a15d1024d9fd3497.tar.gz
```

O zip do add-on contém a pasta `MatchRecorder/` com `addon.ini`, `main.lua`, `ui/logo.png` e
`MatchRecorderCore.dll` (sem código-fonte, sem `ipc/`/`work/`). A versão vem de `addon/addon.ini` e
deve bater com `kNativeVersion` em `native/src/util.h`, `VERSION` em `addon/main.lua` e a documentação.
As saídas ficam em `build/` e `dist/`; extraia `dist/MatchRecorder-<versão>.zip` na pasta de add-ons
para instalar.

Como a DLL linka estaticamente FFmpeg/x264 sob GPL, um release que inclui o zip do add-on também deve
publicar as bibliotecas pré-compiladas e os tarballs das fontes correspondentes. O `make release`
prepara o conjunto completo de assets; publique todos juntos:

```bash
git add .
git commit -m "Match Recorder 1.3.0"
git remote add origin git@github.com:<usuario>/MatchRecorder.git
git push -u origin main
make release
gh release create v1.3.0 \
  dist/MatchRecorder-1.3.0.zip dist/MatchRecorder-1.3.0.zip.sha256 \
  dist/MatchRecorder-1.3.0-win32-deps.zip dist/MatchRecorder-1.3.0-win32-deps.zip.sha256 \
  dist/ffmpeg-7.1.1.tar.xz dist/x264-c24e06c2e184345ceb33eb20a15d1024d9fd3497.tar.gz \
  --title "Match Recorder 1.3.0" --notes-file CHANGELOG.md
```

(O `gh` é opcional; você também pode anexar os seis assets manualmente na página de Releases.)
Detalhes de licença e fontes em [../../third_party/SOURCES.md](../../third_party/SOURCES.md).

## Arquivos gerados

Ignorados pelo git:

- `build/` — objetos, DLL compilada e diretórios temporários de empacotamento.
- `dist/` — zips/checksums de release e tarballs de fonte (`make package`, `make release`).
- `third_party/dist/` — bibliotecas e headers gerados pelo `make deps` (ou extraídos do asset de deps).
- `third_party/cache/` — tarballs de fonte baixados e verificados.
- `third_party/src/` — árvore temporária de build e logs durante o `make deps`.
- `tests/harness_work/` — diretório temporário do `dll_harness`.
- `tests/capture_work/` — diretório temporário do `capture_harness` (D3D9 falso + DirectSound).
- `*.exe`, `*.o` — binários de teste/objetos.
