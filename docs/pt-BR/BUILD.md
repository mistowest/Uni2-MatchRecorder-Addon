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

O workflow automatizado do GitHub Actions compila a DLL nativa, monta o pacote do add-on, valida a arquitetura Win32 x86 e os exports obrigatórios, confere o checksum e publica **somente**:

- `MatchRecorder-<versão>.zip` — add-on completo para instalação (arquivos Lua, logo, manifesto e DLL).
- `MatchRecorder-<versão>.zip.sha256` — checksum do pacote.

O workflow executa `make deps` para compilar as bibliotecas estáticas FFmpeg/x264 exigidas pela DLL e, em seguida, executa `make package`. Essas bibliotecas são linkadas dentro de `MatchRecorderCore.dll`; nenhum executável FFmpeg, ZIP separado de dependências ou tarball de fontes FFmpeg/x264 é anexado ao GitHub Release.

Para compilar localmente:

```bash
make deps
make package
```

Isso gera os mesmos dois arquivos de pacote em `dist/`. O Makefile ainda mantém os alvos opcionais `make release-deps` e `make release` para montar bundles de dependências/fontes localmente; **eles não são usados pelo workflow automatizado de GitHub Release**.

A DLL faz link estático com FFmpeg e x264 em configuração GPL. Publicar somente o ZIP instalável não elimina as obrigações aplicáveis de disponibilização do código-fonte correspondente. URLs, checksums, versões, receita de compilação e licenças estão documentados em [../../third_party/SOURCES.md](../../third_party/SOURCES.md). O pacote do add-on não é uma distribuição separada do FFmpeg.

O release normal é publicado executando o workflow em [GitHub Actions](https://github.com/mistowest/Uni2-MatchRecorder-Addon/actions/workflows/release.yml) ou enviando uma tag de versão compatível com `addon/addon.ini`. O workflow deriva a tag dessa versão e rejeita tags enviadas com versão divergente.

`dist/MatchRecorder-<versão>.zip` contém a pasta `MatchRecorder/` com `addon.ini`, `main.lua`, `ui/logo.png` e `MatchRecorderCore.dll` (não inclui `ipc/` nem `work/`). A versão é lida de `addon/addon.ini` e comparada com `kNativeVersion` em `native/src/util.h` e `VERSION` em `addon/main.lua`. Extraia o ZIP na pasta de add-ons do UNI2-IM para instalar.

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
