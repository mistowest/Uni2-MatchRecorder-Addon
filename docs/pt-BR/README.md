# Match Recorder

> Documentação em **Português (Brasil)**. Idioma padrão do projeto: **inglês** · [English](../../README.md) · [Español](../es/README.md)

Add-on do **UNI2 Improvement Mod** (UNDER NIGHT IN-BIRTH II Sys:Celes) que grava automaticamente
partidas **online e offline** (VS Player / VS CPU) e exporta o vídeo (MP4 ou MKV) **pareado com os
replays `.rep`** em uma pasta por série, capturando o áudio do jogo com fallback documentado para loopback do dispositivo no Windows.

Tudo roda dentro do mod: uma DLL nativa 32-bit (Win32 x86) com FFmpeg/libx264 estáticos cuida da
captura, áudio e encoding, e um add-on Lua fornece a UI, o HUD e os eventos das partidas. Funciona
no Linux via Proton/Wine e no Windows.

> Versão atual: **1.3.0** · Licença: **GPL-3.0** · Veja o [CHANGELOG](../../CHANGELOG.md).

---

## Recursos

- Gravação automática de partidas **online e offline** (VS Player / VS CPU); treino, replay e
  espectador são ignorados.
- **Série contínua**: uma gravação por série — rematches continuam no mesmo vídeo; ela só termina
  quando você volta ao lobby/menu, a série acaba ou o jogo fecha. Cada partida da série tem seu `.rep`
  salvo individualmente e anexado à mesma pasta.
- **Pastas separadas**: cada série (ou replay avulso) fica em sua própria subpasta de
  `~/Videos/UNI2-Recordings/`, com o vídeo e os `.rep` da série.
- Perfis de desempenho **Leve** (padrão: 720p, `superfast`, 1 thread), **Equilibrado** (720p,
  `veryfast`) e **Alto** (resolução nativa, `veryfast`), com 30 ou 60 fps.
- Vídeo **MP4** (faststart) ou **MKV**; modo **Cópia rápida** (remux) ou **Reencodar** (libx264,
  CRF 14–32).
- **Captura de áudio do jogo**:
  - Wine/Proton: hook no `mmdevapi.dll` do Wine captura o mix do DirectSound do jogo.
  - Windows: WASAPI **process loopback** captura o processo do jogo; se indisponível, o add-on usa o loopback do dispositivo padrão, que pode incluir áudio da área de trabalho e gera uma observação no histórico.
- Captura in-game do backbuffer D3D9 com pool de superfícies de leitura e redução na GPU
  (`StretchRect`); o render thread só lê o quadro pronto (sem `LockRect`/`memcpy`) e o encode roda com
  1 thread em prioridade abaixo do normal (`below normal`).
- Salva cada replay com a tag `MR-<job>` e copia o `.rep` para a pasta da série sem alterar nem mover
  os replays originais ou o `REP-DATA`.
- Finalização em segundo plano sem travar o jogo; arquivos temporários `.part` + rename atômico.
- Histórico das últimas 40 gravações, recuperação de gravações interrompidas e de replays `MR-` não
  pareados.
- UI no **F1** com abas **Gravação** e **Ajustes**, no visual do Rank Wars; as gravações recentes aparecem dentro da aba Gravação, junto do **ícone REC** fixo
  centralizado acima do GRD durante a partida, com opção de mostrar/ocultar.
- **Idiomas**: o padrão é **inglês**; **Português (Brasil)** e **Español** podem ser selecionados em
  F1 → Ajustes → Idioma. A escolha fica salva em `ModSettings.ini` (`Language`) e vale para a UI/HUD do
  Lua e para textos de status, respostas de comando, notas e erros do controlador nativo. A
  documentação está disponível em inglês (raiz e `docs/`), português (`docs/pt-BR/`) e espanhol
  (`docs/es/`).

---

## Instalação

Requisitos: UNI2 Improvement Mod instalado (o jogo é 32-bit; a DLL é Win32 x86) e o jogo com o mod
funcionando.

### Opção A — pacote pronto (GitHub Releases)

Baixe `MatchRecorder-<versão>.zip` e extraia o conteúdo em:

- **Linux/Proton:** `.../steamapps/common/UNDER NIGHT IN-BIRTH II Sys Celes/UNI2-IM/Addons/`
- **Windows:** `...\UNDER NIGHT IN-BIRTH II Sys Celes\UNI2-IM\Addons\`

Deve ficar assim:

```
UNI2-IM/Addons/MatchRecorder/
├── addon.ini
├── MatchRecorderCore.dll
├── main.lua
└── ui/
    └── logo.png
```

As pastas `ipc/` e `work/` são criadas automaticamente pelo add-on em tempo de execução.

### Opção B — compilar do código-fonte

```bash
git clone https://github.com/mistowest/Uni2-MatchRecorder-Addon MatchRecorder
cd MatchRecorder
make deps       # compila as bibliotecas estáticas FFmpeg/x264 em third_party/dist
make build      # gera build/MatchRecorderCore.dll
make package    # compila e monta dist/MatchRecorder-<versão>.zip (+ .sha256)
```

O `make deps` baixa os fontes fixados do FFmpeg e do x264, confere os checksums SHA-256 e compila
as bibliotecas usadas internamente pela DLL. O GitHub Release não publica um pacote separado dessas
dependências: ele contém somente o ZIP do add-on e seu checksum. Para instalar, extraia o ZIP do add-on
(ou copie `build/MatchRecorderCore.dll`,
`addon/main.lua`, `addon/addon.ini` e `addon/ui/logo.png`) para `UNI2-IM/Addons/MatchRecorder/`, ou
use o gerenciador de mods. Instruções de compilação, testes e release estão em [BUILD.md](BUILD.md).

---

## Uso

1. Abra o jogo pelo Steam (Proton/GE-Proton no Linux, ou nativo no Windows).
2. Pressione **F1** e abra **Match Recorder** (janela do mod / add-ons).
3. Em **Gravação**:
   - **Testar captura (5 s)** — grava 5 segundos da tela + áudio do jogo para validar (salva
     `capture_test_YYYYMMDD-HHMMSS.*`).
   - **Abrir pasta** — abre a pasta de saída no gerenciador de arquivos.
   - Lista das últimas gravações com status.
4. Em **Ajustes**:

| Opção | Padrão | Descrição |
|---|---|---|
| Gravar automaticamente partidas (online e offline) | ligado | Ativa a gravação automática em partidas online e offline (VS Player / VS CPU) |
| Mostrar ícone REC no HUD | ligado | Selo `REC MM:SS` fixo centralizado acima do GRD durante a partida; desligue para não exibir |
| Qualidade | Leve | **Leve**: 720p, x264 `superfast`, CRF 20, 1 thread (menor uso de CPU). **Equilibrado**: 720p, `veryfast`, CRF 19. **Alto**: resolução nativa (até 1080p), `veryfast`, CRF 18 |
| FPS | 60 | 30 fps (mais leve) ou 60 fps |
| Formato | MP4 | MP4 (`+faststart`) ou MKV |
| Modo de exportação | Cópia rápida | **Cópia rápida**: remux do bruto (rápido). **Reencodar**: libx264 `fast` no CRF escolhido (arquivo menor) |
| CRF | 20 | Qualidade do reencode (14–32; menor = mais qualidade/tamanho) |
| Pasta de saída | `~/Videos/UNI2-Recordings` | No Windows: `%USERPROFILE%\Videos\UNI2-Recordings`. Aceita caminho personalizado, `~/...` e caminho Unix no Wine |
| Idioma | English | **English**, **Português (Brasil)** ou **Español** — vale para a UI/HUD do add-on e para as mensagens nativas |

As configurações ficam em `ModSettings.ini` do mod, seção `[MatchRecorder]`
(`Enabled`, `Hud`, `Quality`, `Fps`, `Format`, `Encode`, `Crf`, `OutputDir`, `Language`).

### Saída

- Teste: `capture_test_YYYYMMDD-HHMMSS.mp4|mkv` na raiz da pasta de saída.
- Série: uma subpasta própria em `~/Videos/UNI2-Recordings/` (nomeada a partir do primeiro `.rep` da
  série, ou `UNI2_<job>` se não houver replay; colisões recebem sufixo `_2`, `_3`, ...) contendo:
  - um vídeo único da série (`.mp4`/`.mkv`, mesmo nome-base do primeiro `.rep`);
  - os `.rep` individuais de cada partida/rematch da série, com os nomes originais.
- Offline (VS Player / VS CPU): vídeo único da série na mesma estrutura; se o jogo não gerar `.rep`, a
  pasta contém apenas o vídeo.
- Replay `MR-` avulso (sem vídeo): pasta própria com o `.rep` (`replay_only`).
- Os `.rep` em `UNI2-IM/Replays` permanecem intactos; uma **cópia** vai para a pasta da série.

---

## Como funciona

```
main.lua  ◄── ipc/host.json ──  MatchRecorderCore.dll  ──► gravação + finalização
   │              ipc/state.json       │
   │                                   ├─ hook D3D9 Present → backbuffer do jogo
   ▼                                   ├─ áudio: Wine mmdevapi hook | Windows WASAPI process loopback
F1 / HUD / save_record                 └─ FFmpeg 7.1.1 + libx264 estáticos (MKV bruto → MP4/MKV final)
```

- O **Lua** detecta início/fim de partida online (eventos do host) e offline (polling de cena/battle
  mode), mantém a sessão contínua entre rematches, salva cada `.rep` com `uni2.replay.save_record`,
  desenha a UI/HUD e troca arquivos JSON em `ipc/`.
- A **DLL** instala um hook encadeado no `Present` do mod (captura antes do Present original, sem
  overlays), lê o backbuffer D3D9 (reduzindo na GPU quando o perfil pede 720p), captura o áudio do jogo
  e codifica em thread de trabalho. O worker de finalização gera o MP4/MKV e copia os `.rep` para a
  pasta da série.

Mais detalhes: [ARCHITECTURE.md](ARCHITECTURE.md) e [IPC.md](IPC.md).

---

## Estrutura do repositório

```
MatchRecorder/
├── README.md                  documentação principal (inglês, padrão)
├── CHANGELOG.md
├── LICENSE                    GPL-3.0
├── Makefile                   deps / build / package / release / test-tools / clean
├── addon/                     add-on Lua + manifesto + logo
│   ├── addon.ini
│   ├── main.lua
│   └── ui/logo.png
├── docs/
│   ├── ARCHITECTURE.md        arquitetura, captura, áudio, encoding, recovery (inglês)
│   ├── BUILD.md               como compilar, testar e empacotar (inglês)
│   ├── IPC.md                 protocolo state.json / host.json (inglês)
│   ├── pt-BR/                 documentação em português
│   └── es/                    documentación en español
├── native/                    código C++ da DLL (Win32 x86)
│   ├── include/AddonApi.h     API de add-on do UNI2-IM v7
│   └── src/
│       ├── dllmain.cpp
│       ├── controller.cpp/.h
│       ├── recorder.cpp/.h
│       ├── audio_capture.cpp/.h
│       ├── i18n.cpp/.h        catálogo de mensagens nativo (en / pt-BR / es)
│       ├── json.cpp/.h
│       └── util.cpp/.h
├── tests/                     harness da DLL, harness de captura D3D9, benchmark e sonda de áudio
├── dist/                      pacote do add-on + checksum (gerados por `make package`, ignorados pelo git)
└── third_party/               manifesto de fontes, licenças e build via `make deps` (dist/cache/src ignorados)
```

---

## Status

**Validado (Linux, GE-Proton 11-17):**

- Add-on carrega e a DLL inicializa (`MatchRecorderCore v1.3.0 init (api=7, wine=1)`).
- Hook de `Present` encadeado no Present do mod; harness de captura sem o jogo
  (`tests/capture_harness.cpp`) com dispositivo D3D9 falso 1920×1080 + DirectSound:
  - `leve` 60 fps: 360/360 quadros, 0 drops, 720p H.264 + AAC 48 kHz, 6,04 s, `status=ok`, vídeo + `.rep`
    na pasta da série;
  - `equilibrado` 30 fps MKV, `leve` com Reencodar, `alto` 1080p e fallback de `StretchRect` testados;
  - linha do tempo do render thread (sem encode) ~3,5–4,7 ms por Present no harness (inclui `memcpy`
    do dispositivo falso); o encode roda em thread separada abaixo do normal.
- Sessão contínua (rematch → `finish`) e fluxo offline sintético (2 partidas sem `.rep` → pasta
  própria) testados em `tests/dll_harness.cpp`; `host_version` reporta `1.3.0`.
- Localização testada de ponta a ponta no harness da DLL com `MR_HARNESS_LANG=pt-BR` e `es` (status,
  detalhes, respostas de comando, erros e `host_config` traduzidos) e tabelas do Lua verificadas
  (`en`, `pt-BR`, `es` com as mesmas chaves).
- Comando `open_folder`, teste de captura de 5 s e shutdown/`FreeLibrary` da DLL testados.

**Pendente de validação em jogo real:**

- Fluxo completo em partidas reais: detecção offline (VS Player / VS CPU), cenas de rematch/fim, ícone
  REC acima do GRD, `.rep` pareado por sessão, desempenho e idioma na UI real.
- Caminho do Windows real (WASAPI process loopback / fallback, `SHGetFolderPathW`, `ShellExecuteW`):
  compila, mas não foi executado num Windows neste ambiente.

Detalhes em [ARCHITECTURE.md](ARCHITECTURE.md#limitações-e-observações).

---

## Solução de problemas

| Onde olhar | O que contém |
|---|---|
| `UNI2-IM/Logs/UNI2_IM_*.log` | Log do mod; linhas `[MatchRecorder]` vêm do Lua e da DLL |
| `UNI2-IM/Addons/MatchRecorder/work/native.log` | Log da DLL (captura, áudio, finalização, recovery); prefixos `ERROR`/`WARN` |
| `.../ipc/host.json` | Estado atual, `last_error`, jobs recentes, `host_config` (textos no idioma selecionado) |
| `.../ipc/state.json` | Estado publicado pelo Lua (cenas, fase, eventos, configurações) |
| `.../work/history.json` | Histórico das 40 últimas gravações (com `status`, `error`, `note`) |

- **"Controlador nativo indisponível" no F1** (em inglês: `Native controller unavailable`): a DLL não
  carregou ou não está atualizando `host.json`. Confira nos logs do mod se apareceu
  `MatchRecorderCore v... init`; verifique se `MatchRecorderCore.dll` está na pasta (32-bit) e se
  `addon.ini` tem `Native = MatchRecorderCore.dll`.
- **Gravação interrompida:** o `.mkv` bruto em `work/*_raw.mkv` (com `.json`) é finalizado no próximo
  início.
- **Replay sem vídeo:** arquivos `*_MR-*.rep` em `UNI2-IM/Replays` sem vídeo correspondente são
  copiados como `replay_only` no próximo início. Replays sem a tag `MR-` nunca são tocados.
- **Áudio do desktop no Windows:** se aparecer a nota
  `áudio do dispositivo padrão (não isolado por processo)` (em inglês:
  `audio from default device (not isolated per process)`), o process loopback não estava disponível e
  o loopback do dispositivo padrão foi usado como fallback.
- **Idioma errado:** abra F1 → Ajustes → Idioma e escolha English, Português (Brasil) ou Español. O
  idioma escolhido é salvo em `ModSettings.ini` e aplicado à DLL nativa na próxima atualização de
  estado.

---

## Documentação

- [ARCHITECTURE.md](ARCHITECTURE.md) — arquitetura, captura, áudio, encoding, nomes, recovery, limites.
- [IPC.md](IPC.md) — protocolo `state.json` / `host.json`, eventos, comandos e configurações.
- [BUILD.md](BUILD.md) — toolchain, compilação da DLL, testes, empacotamento e release no GitHub.
- [English documentation](../../README.md) — documentação padrão em inglês.
- [Documentación en español](../es/README.md) — área em espanhol.
- [third_party/README.md](../../third_party/README.md) — como as bibliotecas estáticas FFmpeg/x264 são
  compiladas e licenciadas ([SOURCES.md](../../third_party/SOURCES.md) tem pins, checksums e GPL).
- [tests/README.md](../../tests/README.md) — harness e ferramentas de teste.

---

## Licença

O projeto é distribuído sob **GPL-3.0** (veja [LICENSE](../../LICENSE)), em razão do vínculo estático
com FFmpeg (compilado com `--enable-gpl` e `--enable-libx264`) e x264 (GPLv2+). Os textos de licença de
terceiros estão em `third_party/licenses/`. `native/include/AddonApi.h` é a API pública de add-ons do
UNI2 Improvement Mod.
