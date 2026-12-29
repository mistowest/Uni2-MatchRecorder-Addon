# Compilação, testes e release

> [English](../BUILD.md) · **Português (Brasil)** · [Español](../es/BUILD.md)

## Visão geral

`MatchRecorderCore.dll` é um binário **Win32 x86 (PE32)** compilado a partir do workspace Rust
na raiz do repositório e linkado com as bibliotecas estáticas FFmpeg 7.1.1 e x264. As bibliotecas
estáticas são geradas localmente a partir das fontes fixadas em `third_party/dist` pelo `make deps`.
O GitHub Release não fornece um asset separado de dependências. O add-on Lua e o logo são copiados
sem transformação.

```
src/*.rs (match-recorder-core) + native/src/*.rs (match-recorder-native)
        + FFmpeg/x264 estáticos (third_party/dist) + FFI Win32/D3D9
        │  rustc / cargo (i686-pc-windows-gnu, linker GNU)
        ▼
build/MatchRecorderCore.dll  (exports UNI2_AddonInit / UNI2_AddonShutdown)
        │  make package
        ▼
dist/MatchRecorder-<versão>.zip
  └── MatchRecorder/{addon.ini, main.lua, ui/logo.png, MatchRecorderCore.dll}
```

O `make build` compila `target/i686-pc-windows-gnu/release/match_recorder_native.dll` e o instala
como `build/MatchRecorderCore.dll`. O `make package` compila a DLL e grava o zip de release e seu
checksum `.sha256` em `dist/`. A instalação em `UNI2-IM/Addons/MatchRecorder/` é uma etapa separada:
extraia o zip ou copie os quatro arquivos de execução (ou use o gerenciador de mods).

## Pré-requisitos

- Linux x86_64 (testado em Ubuntu 22.04) com `make`, `bash`, `python3` (montagem do zip), `curl`,
  `tar`, `xz` e `sha256sum`.
- **Rust stable (>= 1.80)** com o target **`i686-pc-windows-gnu`**
  (`rustup target add i686-pc-windows-gnu`) e Cargo.
- **Toolchain GNU MinGW-w64 i686** — no Debian/Ubuntu, `gcc-mingw-w64-i686` e
  `binutils-mingw-w64-i686` fornecem `i686-w64-mingw32-gcc`, `i686-w64-mingw32-ar`,
  `i686-w64-mingw32-ranlib` e `i686-w64-mingw32-objdump`. O **mesmo** toolchain compila as
  bibliotecas estáticas FFmpeg/x264 e linka a DLL Rust. Não misture com llvm-mingw: o Makefile
  rejeita LLVM/Clang e toolchains divergentes entre dependências e linker, em vez de falhar depois
  com símbolos ausentes de `libgcc` ou `ftime32`.
- **NASM** (pacote `nasm`; 2.16.03 testado) para os fontes de assembly do x264/FFmpeg. Instale no
  `PATH` ou passe `NASM=/caminho/para/nasm`.
- A ABI da API v7 do UNI2-IM Addon é espelhada em `native/src/abi.rs`.

As bibliotecas estáticas FFmpeg/x264 não ficam no git. O `make deps` baixa os tarballs fixados,
confere os checksums SHA-256 e compila tudo em `third_party/dist` (detalhes em
[../../third_party/README.md](../../third_party/README.md)). Não existe ZIP pré-compilado dessas
dependências nos GitHub Releases.

O Makefile detecta `i686-w64-mingw32-gcc` no `PATH` (com fallback para `/usr/bin`), passa esse
compilador explicitamente ao Cargo como linker Rust e registra a versão do compilador, as versões
fixadas e a configuração de build em `third_party/dist/.matchrecorder-deps`. O `make deps` reconstrói
quando o compilador registrado não corresponde mais, e o `make build` recusa um diretório de
dependências gerado por outro toolchain ou sem manifesto.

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
| `make check-env` | Valida `Version` em `addon/addon.ini` e `NATIVE_VERSION` em `src/platform.rs`, e verifica as bibliotecas estáticas |
| `make check-rust` | Verifica se Cargo e o target Rust estão instalados |
| `make deps` | Baixa (com SHA-256) e compila FFmpeg 7.1.1 + x264 em `third_party/dist` |
| `make build` (ou `make`) | Compila a DLL Rust em `target/` e a copia para `build/MatchRecorderCore.dll` |
| `make package` | Compila a DLL e cria `dist/MatchRecorder-<versão>.zip` + `.sha256` |
| `make release-deps` | Alvo local legado: cria ZIP de dependências + checksum; não é usado pelo GitHub Actions |
| `make release` | Alvo local legado: cria pacotes do add-on, dependências e fontes; não é usado pelo GitHub Actions |
| `make clean` | Remove `build/`, `dist/` e o diretório `target/` do Cargo |
| `make distclean` | `clean` + `third_party/dist/`, `third_party/cache/` e `third_party/src/` |

Variáveis opcionais:

| Variável | Padrão | Descrição |
|---|---|---|
| `TC` | diretório do `i686-w64-mingw32-gcc` no `PATH`, senão `/usr/bin` | Diretório `bin/` do GNU MinGW-w64 i686 usado no `make deps` e no link Rust |
| `NASM` | `nasm` do `PATH` | Executável do NASM |
| `JOBS` | `nproc` | Trabalhos paralelos do `make deps` |
| `FFMPEG_DIST` | `third_party/dist` | Prefixo de instalação de `include/` e `lib/` (FFmpeg/x264 estáticos) |
| `DEPS_CACHE` | `third_party/cache` | Cache dos tarballs de fonte verificados |
| `DEPS_PREFIX` | `/opt/uni2-mr` | Prefixo de configure embutido nas bibliotecas estáticas |
| `CARGO` | `cargo` | Executável do Cargo |
| `RUST_TARGET` | `i686-pc-windows-gnu` | Target Rust da DLL |
| `CARGO_TARGET_DIR` | `target` | Diretório de build do Cargo |
| `RUST_LINKER` | `$(TC)/i686-w64-mingw32-gcc` | Linker Rust Windows GNU; deve corresponder ao toolchain que gerou `third_party/dist` (normalmente não defina) |
| `BUILD_DIR` | `build` | Diretório de saída/build |
| `DIST_DIR` | `dist` | Diretório dos assets de release |
| `VERSION` | lida de `addon/addon.ini` | Sobrescreve a versão do pacote (`x.y.z`) |

O Makefile executa:

```bash
FFMPEG_DIST="$PWD/third_party/dist" \
  CARGO_TARGET_I686_PC_WINDOWS_GNU_LINKER="$TC/i686-w64-mingw32-gcc" \
  cargo build --locked -p match-recorder-native \
  --target i686-pc-windows-gnu --release
```

O `native/build.rs` localiza as bibliotecas estáticas em `FFMPEG_DIST` (padrão
`third_party/dist`), exige que o manifesto `.matchrecorder-deps` corresponda às versões/configuração
fixadas, imprime o caminho de busca e linka:

```
avformat avcodec swresample swscale avutil x264 bcrypt ole32 shell32
```

Ele também passa `-Wl,--kill-at` para o target Windows GNU, para que os exports `extern "system"`
fiquem sem decoração. Quando não há nenhuma biblioteca FFmpeg presente (por exemplo no check de CI
do Rust), a compilação ainda funciona sem a cfg `ffmpeg` e usa o fallback honesto
`UnavailableMediaBackend`. Um diretório incompleto ou sem manifesto é rejeitado em vez de ser
linkado por acidente.

Conferir os exports:

```bash
i686-w64-mingw32-objdump -p build/MatchRecorderCore.dll | sed -n '/Export Table/,/Import Table/p'
# 1  0x...  UNI2_AddonInit
# 2  0x...  UNI2_AddonShutdown
```

### Observações de compilação

- `-Wl,--kill-at` remove a decoração `@N` dos exports `__stdcall`, que é o que o UNI2-IM procura
  (`UNI2_AddonInit`, `UNI2_AddonShutdown`).
- `native/src/abi.rs` espelha a API v7 do UNI2-IM Addon com o mesmo layout de ponteiros da tabela de
  callbacks fornecida pelo host.
- O backend de mídia usa FFI manual de Win32, D3D9, WASAPI e FFmpeg. Todo layout de struct FFmpeg tem
  asserções de tamanho/offset em tempo de compilação para a ABI i686; a configuração do FFmpeg é
  fixada pelo `make deps`.
- A DLL importa apenas DLLs do sistema (`KERNEL32`, `msvcrt`, `ole32`, `SHELL32`, `USER32`,
  `USERENV`, `WS2_32`, `bcrypt`, `NTDLL`, além de forwarding de API sets do Windows); FFmpeg e x264
  são estáticos e o suporte a rede não é compilado.
- O catálogo nativo de mensagens fica em `src/i18n.rs` (`en`, `pt-BR`, `es`). Ao adicionar uma
  mensagem nativa, acrescente a chave ao catálogo e use os helpers de localização do controlador.

### Recompilar no Windows

O código é Rust (edição 2021, MSRV 1.80) com FFI Win32/D3D9 e não usa APIs exclusivas do Linux. Para
gerar a DLL no Windows:

1. Instale um toolchain Rust com o target **i686-pc-windows-gnu** e um linker/toolchain GNU
   MinGW-w64 32 bits (por exemplo MSYS2 `mingw-w64-i686-gcc`).
2. Compile localmente as bibliotecas estáticas i686 do FFmpeg/x264 conforme
   [../../third_party/README.md](../../third_party/README.md), ou defina `FFMPEG_DIST` para um
   prefixo existente.
3. Execute `cargo build --locked -p match-recorder-native --target i686-pc-windows-gnu --release` e
   copie `target/i686-pc-windows-gnu/release/match_recorder_native.dll` para `MatchRecorderCore.dll`.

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

Execute na raiz do repositório:

```bash
cargo fmt --all -- --check
cargo test --workspace --all-targets
cargo clippy --workspace --all-targets -- -D warnings
```

Os testes do workspace cobrem o contrato do controlador independente de plataforma
(parse/encode do protocolo v1, estado de sessão/jobs, histórico, localização, settings, comandos,
recuperação e finalização) e detalhes do adaptador nativo (layout da ABI, helpers de IPC/plataforma,
logging, backend de fallback). O workflow Rust de CI também executa:

```bash
cargo check -p match-recorder-native --target i686-pc-windows-gnu
# após instalar o linker GNU MinGW:
cargo build -p match-recorder-native --target i686-pc-windows-gnu --release
```

e verifica os exports da DLL PE32 i386 gerada. Com as bibliotecas FFmpeg disponíveis, passe
`FFMPEG_DIST=/caminho/para/dist` para habilitar o backend de mídia real na compilação Windows.

Checagem de sintaxe do Lua (opcional, se `luacheck` estiver disponível):

```bash
luacheck addon/main.lua
```

## Empacotamento e GitHub Releases

O workflow automatizado do GitHub Actions compila a DLL nativa, monta o pacote do add-on, valida a arquitetura Win32 x86 e os exports obrigatórios, confere o checksum e publica **somente**:

- `MatchRecorder-<versão>.zip` — add-on completo para instalação (arquivos Lua, logo, manifesto e DLL).
- `MatchRecorder-<versão>.zip.sha256` — checksum do pacote.

O workflow instala o toolchain GNU MinGW-w64 i686 e o NASM, executa `make deps` para compilar as bibliotecas estáticas FFmpeg/x264 exigidas pela DLL e, em seguida, executa `make package` com o mesmo linker GNU MinGW para gerar `MatchRecorderCore.dll`. Essas bibliotecas são linkadas dentro da DLL; nenhum executável FFmpeg, ZIP separado de dependências ou tarball de fontes FFmpeg/x264 é anexado ao GitHub Release.

Para compilar localmente:

```bash
make deps
make package
```

Isso gera os mesmos dois arquivos de pacote em `dist/`. O Makefile ainda mantém os alvos opcionais `make release-deps` e `make release` para montar bundles de dependências/fontes localmente; **eles não são usados pelo workflow automatizado de GitHub Release**.

A DLL faz link estático com FFmpeg e x264 em configuração GPL. Publicar somente o ZIP instalável não elimina as obrigações aplicáveis de disponibilização do código-fonte correspondente. URLs, checksums, versões, receita de compilação e licenças estão documentados em [../../third_party/SOURCES.md](../../third_party/SOURCES.md). O pacote do add-on não é uma distribuição separada do FFmpeg.

O release normal é publicado executando o workflow em [GitHub Actions](https://github.com/mistowest/Uni2-MatchRecorder-Addon/actions/workflows/release.yml) ou enviando uma tag de versão compatível com `addon/addon.ini`. O workflow deriva a tag dessa versão e rejeita tags enviadas com versão divergente.

`dist/MatchRecorder-<versão>.zip` contém a pasta `MatchRecorder/` com `addon.ini`, `main.lua`, `ui/logo.png` e `MatchRecorderCore.dll` (não inclui `ipc/` nem `work/`). A versão é lida de `addon/addon.ini` e comparada com `NATIVE_VERSION` em `src/platform.rs` e `VERSION` em `addon/main.lua`. Extraia o ZIP na pasta de add-ons do UNI2-IM para instalar.

## Arquivos gerados

Ignorados pelo git:

- `build/` — cópia da DLL compilada e diretórios temporários de empacotamento.
- `dist/` — ZIP do add-on e checksum gerados por `make package` (o alvo local opcional `make release` também cria bundles adicionais).
- `target/` — saída de compilação incremental do Cargo.
- `third_party/dist/` — bibliotecas e headers gerados localmente pelo `make deps`.
- `third_party/cache/` — tarballs de fonte baixados e verificados.
- `third_party/src/` — árvore temporária de build e logs durante o `make deps`.
- `*.dll`, `*.pdb`, `*.o`, `*.obj`, `*.exe` — artefatos locais de compilação.
