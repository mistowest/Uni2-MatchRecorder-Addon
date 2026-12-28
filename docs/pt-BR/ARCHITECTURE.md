# Arquitetura

> [English](../ARCHITECTURE.md) · **Português (Brasil)** · [Español](../es/ARCHITECTURE.md)

O Match Recorder tem duas partes que rodam dentro do processo do jogo (`uni2.exe`), carregadas pelo
UNI2 Improvement Mod:

1. **`addon/main.lua`** — add-on Lua: UI no F1, HUD, detecção de partidas online e offline, sessão
   contínua entre rematches, eventos/comandos e `uni2.replay.save_record`.
2. **`MatchRecorderCore.dll`** — DLL nativa 32-bit (Win32 x86) compilada no workspace Rust e
   registrada como `Native` no `addon.ini`. É o controlador, a captura de vídeo/áudio e o encoder
   (FFmpeg/libx264 estáticos).

Elas conversam por dois arquivos JSON em `UNI2-IM/Addons/MatchRecorder/ipc/` (`state.json` e
`host.json`). O protocolo está descrito em [IPC.md](IPC.md).

```
┌────────────────────────────── uni2.exe (UNI2-IM) ──────────────────────────────┐
│                                                                                 │
│  addon/main.lua (UI, HUD, cenas, sessão, i18n)                                  │
│    │  escreve ipc/state.json (eventos na hora + heartbeat ~1 s)                │
│    │  lê ipc/host.json (~500 ms, ack_event, cmd_result, jobs)                   │
│    │  salva .rep via uni2.replay.save_record(record, "MR-"..job, "", "")        │
│    ▼                                                                             │
│  MatchRecorderCore.dll (MatchRecorderCore v1.3.0, API v7)                       │
│    Controller (thread)                                                          │
│      ├─ lê state.json só quando tamanho/mtime mudam → ack_event                 │
│      ├─ aplica settings (incluindo idioma) e executa comandos: test, open_folder │
│      ├─ timers: stop_at (teste), stale (heartbeat), max capture                 │
│      ├─ publica host.json (~1 s / imediato se dirty), histórico e last_error   │
│      │  (localizados pelo catálogo nativo i18n: en / pt-BR / es)                │
│      └─ worker de finalização (thread separada)                                 │
│    Recorder (captura)                                                           │
│      ├─ hook D3D9 Present (vtable[17], encadeado no Present do mod)             │
│      ├─ backbuffer → pool de staging → encode thread (LockRect + sws_scale)      │
│      ├─ downscale na GPU (StretchRect 720p) quando o perfil pede                │
│      ├─ áudio: Wine mmdevapi hook | Windows WASAPI process loopback             │
│      └─ libx264 (1 thread) + AAC → work/<job>_<seq>_raw.mkv                      │
│    AudioCapture                                                                 │
│      ├─ Wine: vtable de IAudioRenderClient (mmdevapi.dll)                       │
│      └─ Windows: process loopback (target = PID atual) → fallback dispositivo   │
│                                                                                 │
└─────────────────────────────────────────────────────────────────────────────────┘
        │ finalização (worker)
        ▼
  ~/Videos/UNI2-Recordings/<serie>/<serie>.mp4|mkv  +  <replay da partida>.rep ...   [ou pasta configurada]
```

---

## 1. Add-on Lua (`addon/main.lua`)

- **Fases locais**: `idle` → `armed` (sessão preparada) → `recording` (captura rodando; pode estar
  entre partidas aguardando rematch) → `ending` (série encerrada, aguardando a DLL finalizar).
- **Sessão contínua**: uma sessão = um `job.id` (`YYYYMMDD-HHMMSS`) e uma única captura. Cada partida
  da sessão (incluindo rematches) emite `started` com `match_index` crescente. O fim de cada partida
  emite `ended` (com o `.rep`, se houver) e **não** encerra a captura. A sessão só termina com
  `finish`.

### Localização (Lua)

- Todas as strings visíveis ficam na tabela `I18N` com três blocos: `en` (padrão), `["pt-BR"]` e
  `es`. `normalize_language()` mapeia `pt`, `pt_br`, `pt-br`, `es`, `es-es` para os códigos canônicos
  e cai em `en` para qualquer outro valor.
- `cfg.language` é lido de `[MatchRecorder] Language` (padrão `"en"`), persistido por
  `update_setting("language", ...)` e enviado em `state.settings.language` para que o controlador
  nativo traduza as próprias mensagens no mesmo idioma.
- `L(key, ...)` formata a string traduzida (fallback para `en`, depois para a chave). Argumentos de
  formatação ausentes são tratados com `pcall(string.format, ...)`.
- O seletor de idioma fica em F1 → Ajustes (English / Português (Brasil) / Español); trocar o idioma
  atualiza a UI imediatamente e estende a seção de configuração.

### Online

- Eventos do host do mod (via `uni2.on`):
  - `game_started` → se não há sessão, cria (`start_session` + `begin_match`); se há sessão em
    `recording` entre partidas, inicia a próxima partida na mesma captura (`match_index+1`); se está
    em `ending`, só cria nova sessão após 0,3 s do `finish` (evita duplicar).
  - `game_ended(report)` → salva o replay com
    `uni2.replay.save_record(record, "MR-"..job_id, "", "")` (todos os replays da série usam a mesma
    tag; o jogo gera nomes distintos por partida), emite `ended` com `match_index`, `ending`,
    `winner`, `chara`, `steam_id`, `rep_name`, etc., e mantém a fase `recording` (a captura segue).
  - Se `game_ended` chega sem sessão ativa (add-on carregado no meio da partida), salva o replay com
    `no_capture=true` (a DLL copia como `replay_only`) e volta para `idle` após a finalização.
- **Fallback por polling** (eventos perdidos): cena 15 (`ROOM_BATTLE_START`, online, sem
  treino/espectador) prepara nova sessão quando ocioso; cena 1 em partida online inicia/continua a
  partida na sessão ativa.
- **Fim da série** (`finish`):
  - volta para lobby/menu/rede/replay/boot (`cenas 49, 5, 3, 46, 2, 11`) por ≥ 0,3 s;
  - `WinDemo` (cena 12) persistente por ≥ 25 s (a tela de vitória online normalmente sai para o lobby
    antes disso; se o jogo ficar preso nela, encerra);
  - sair da partida antes do combate (`armed`) emite `abort` (descarta a captura);
  - desligar a gravação nas configurações, `shutdown` ou limite de tempo da DLL.

### Offline (VS Player / VS CPU)

- O host do mod só dispara `game_started`/`game_ended` para partidas online; o offline é detectado por
  polling no `frame`:
  `scene == 1 && in_match && !is_online() && !is_spectating() && !is_training() && battle_mode != 1`.
  `battle_mode` é lido em `uni2.mem.read_rva_i32(0x5a5948)`: modo 1 = replay (ignorado); treino (3/4/5
  ou modo 0 exceto 1) já é coberto por `is_training()`.
- 8 frames consecutivos em batalha offline:
  - sem sessão / ocioso / `ending` → inicia sessão offline (`prepare {offline:true}`) + partida 1;
  - sessão offline em `recording` sem partida ativa → rematch: inicia a partida seguinte
    (`match_index+1`, mesma captura);
  - sessão online em `recording` → finaliza a série online e inicia a offline no frame seguinte.
- Fim de partida offline: sair do estado de batalha por 12 frames com partida ativa emite `ended`
  sintético (`offline:true`, `rep_name` vazio, `ending:"offline"`) e mantém a sessão aguardando
  rematch.
- Rematch offline passa por cena 15 (transição) e volta para cena 1; a sessão continua.
- Sem rematch por 30 s (`kOfflineRematchGrace`) ou volta ao lobby/menu → `finish`
  (`fim da série offline` / `voltou ao lobby/menu`). Offline normalmente não gera `.rep`; se o jogo
  tiver salvo algum, a DLL anexa o que existir. O resultado offline é vídeo único da série na pasta.

### HUD, UI e configurações

- **HUD REC**: selo `REC MM:SS` (164×28 px lógicos em 1280×720) fixo em `x=558, y=606` — centralizado
  acima do GRD (base em y=634). Só aparece com `Enabled` + `Hud` ligados, em `recording`, com partida
  ativa (`match_active`) e `in_match()`. O tempo exibido é desde o início da sessão (`start_clock`).
- **UI**: janela `match_recorder` (F1) com abas Gravação, Ajustes e Histórico. Ajustes inclui:
  - gravar automaticamente (online e offline);
  - mostrar ícone REC no HUD (liga/desliga);
  - qualidade: **Leve** (padrão), **Equilibrado**, **Alto**; FPS 30/60;
  - formato MP4/MKV, Cópia rápida/Reencodar + CRF;
  - pasta de saída;
  - idioma: English / Português (Brasil) / Español.
- **Configurações**: `uni2.config` na seção `[MatchRecorder]` (`Enabled`, `Hud`, `Quality`, `Fps`,
  `Format`, `Encode`, `Crf`, `OutputDir`, `Language`). `HudPos`/`TailSec` foram removidos (HUD é fixo;
  a série só termina com `finish`).
- **Comandos** (via `cmd{seq,name,arg}`): `test` (5 s) e `open_folder`.
- **IPC otimizado**: `state.json` é reescrito em eventos/comandos e a cada ~1 s (heartbeat); o Lua lê
  `host.json` a cada ~500 ms e imediatamente após enviar comando/evento.

## 2. DLL nativa (`src/` + `native/`)

A DLL nativa é implementada em Rust. O crate raiz (`match-recorder-core`) contém a lógica
independente de plataforma em `src/` (`controller.rs`, `platform.rs`, `i18n.rs`, `history.rs`,
`jobs.rs`, `host.rs`, `logging.rs`, `media.rs`); o crate adaptador Win32 (`match-recorder-native`)
fica em `native/src/` (`lib.rs`, `abi.rs`, `ipc.rs`, `logging.rs` e
`media/{mod,hook,recorder,audio,remux,ffi,win}.rs`). O `native/build.rs` linka as bibliotecas
estáticas fixadas de FFmpeg/x264 em `FFMPEG_DIST` ou `third_party/dist`; quando elas não existem, o
crate ainda compila com o fallback honesto `UnavailableMediaBackend` (nenhuma gravação é fabricada).

### Ciclo de vida

- Exporta `UNI2_AddonInit(const Uni2AddonHost* host, const char* addonDir)` e
  `UNI2_AddonShutdown()` (`extern "system"`, `__stdcall`; exportados sem decoração via `-Wl,--kill-at`).
- `UNI2_AddonInit` (`native/src/lib.rs`): valida a API (`UNI2_ADDON_API_VERSION == 7`), cria `ipc/`
  e `work/`, inicializa o logging e instala o sink de log do core, registra callbacks de frame,
  render e device lost/reset, e inicia o worker IPC/controlador (que carrega histórico, faz recovery
  e inicia o worker de finalização).
- `UNI2_AddonShutdown`: registra o shutdown, desativa o hook de Present (`hook::before_shutdown`),
  para o worker/controlador IPC (finaliza a captura ativa, espera o worker até ~5 s, cancela o
  restante), encerra os hooks de mídia/áudio (`audio::instance().shutdown()`, `hook::shutdown`) e
  limpa o sink de log/estado do host.
- O mod chama `UNI2_AddonShutdown` no `DllMain(DLL_PROCESS_DETACH)` antes do `FreeLibrary`.

### Localização (nativa)

- `src/i18n.rs` implementa um catálogo de mensagens com chaves mapeadas para strings `en` (padrão),
  `pt-BR` e `es`:
  - `normalize_language(code)` seleciona o código canônico do idioma;
  - `translate_for(language, key)` retorna a string traduzida (chaves ausentes caem no inglês ou na
    própria chave);
  - `format_for(language, key, args)` formata a string traduzida com os placeholders compatíveis
    com o Lua.
- O idioma ativo vem de `state.json` → `settings.language`; o controlador o aplica quando a
  configuração muda e na inicialização (`en` por padrão).
- Todas as strings visíveis produzidas pelo controlador, recorder e captura de áudio (status,
  detalhes, respostas de comando, notas, erros, `last_error`, histórico, `host_config`) usam o
  catálogo, então `host.json` fica no mesmo idioma da UI do Lua.
- Logs (`work/native.log` e log do mod) são sempre em inglês (prefixos `INFO`, `WARN`, `ERROR`) e não
  são localizados.

### Hook de vídeo (D3D9)

- A DLL tenta instalar o hook a partir do callback de frame e do callback de render
  (`host->createHook(vtable[17], present_hook, &original, "MatchRecorderPresent")`, com retry a cada
  2 s) via `native/src/media/hook.rs`.
- O `Present` do jogo (alvo) tem o gate do mod; `createHook` encadeia nosso hook no topo do
  `Present` do mod. `original` aponta para o gate/trampolim anterior.
- O hook de Present chama `present_capture(device)` **antes** de `original`, para capturar o
  backbuffer do jogo sem os overlays do mod, e depois repassa a chamada ao `original`.
- Fallback: se o hook não estiver instalado, o callback de render (`registerRenderCallback`) chama
  `render_callback`.
- `DeviceLost`/`DeviceReset` liberam/recriam os recursos de captura (pool, RTs e flag de fallback).

### Captura e encode (`native/src/media/recorder.rs`)

- **Perfis** (`QualityProfile`):

  | Perfil | Captura | Encode | swscale | x264 |
  |---|---|---|---|---|
  | `leve` (padrão) | 720p (downscale GPU) | 720p | `fast_bilinear` | `superfast`, CRF 20, 1 thread |
  | `equilibrado` | 720p (downscale GPU) | 720p | `bilinear` | `veryfast`, CRF 19, 1 thread |
  | `alto` | nativa (até 1080p) | nativa | `bilinear` | `veryfast`, CRF 18, 1 thread |

  Todos usam `tune=zerolatency`, GOP = `fps * 2`, sem B-frames; FPS configurável (30/60).
- **Render thread** (`capture_frame`, chamada no `Present`):
  1. limita a taxa (`next_capture_qpc`) e obtém o backbuffer (`GetBackBuffer`);
  2. se o perfil pede 720p e o backbuffer é maior, reduz na GPU com
     `StretchRect(backbuffer → RT 720p, LINEAR/NONE)` e faz `GetRenderTargetData` para uma superfície
     `SYSTEMMEM` do pool (3,7 MB em vez de 8,3 MB); em falha, cai automaticamente para leitura direta
     nativa (`scale_path_failed`, loga uma vez) e recria o pool no tamanho nativo;
  3. se a leitura direta do backbuffer falhar, tenta um RT intermediário (`StretchRect` + leitura);
  4. enfileira `QueuedFrame` com um `Arc<StagingEntry>` (pool de 4 superfícies) — sem
     `LockRect`, `memcpy` nem encode no render thread.
- **Encode thread** (`THREAD_PRIORITY_BELOW_NORMAL`, 1 thread):
  - `LockRect` + `sws_scale` (BGRA → YUV420P) + `UnlockRect`, devolve a superfície ao pool
    (`release_staging` → graveyard drenado no próximo frame, descartando gerações antigas do pool);
  - `libx264` (`preset`/`crf`/`tune`/`thread_count=1`) e `AAC` 192 kbps 48 kHz estéreo;
  - áudio: buffers reciclados (`audio_free`) no `on_audio_data`; a encode thread processa lotes de até
    8 chunks por iteração; `swr_convert` para float planar estéreo 48 kHz, silêncio em lacunas por QPC;
  - pool esgotado (encoder atrasado) → quadro descartado (`frames_dropped`), sem bloquear o render.
- **Bruto** (`work/<job>_<seq>_raw.mkv`): Matroska com vídeo H.264 e áudio AAC; metadados em
  `..._raw.mkv.json` para recovery.
- **Finalização** (`remux_media`, no worker): gera `.part.<pid>.<tid>.<fmt>` na pasta da série e
  renomeia atomicamente ao final:
  - `encode=copy` (**Cópia rápida**): copia o stream H.264 (`-c:v copy`) e o AAC; em MP4 aplica
    `movflags=+faststart`. Rápido, tamanho do bruto.
  - `encode=encode` (**Reencodar**): decodifica o H.264 bruto e recodifica com libx264
    `preset=fast`, `crf` (14–32), GOP ≈ 2 s; copia/remuxa o AAC. Gera arquivo menor.
  - A finalização é cancelável (`cancel` flag) para não travar o shutdown.
- **Validação**: `probe_media` confere se o bruto/final tem vídeo e duração mínima (bruto ≥ 0,4 s,
  final ≥ 0,3 s); caso contrário o job fica `failed`/`partial` com `error` descritivo. Se o final
  não tiver áudio, adiciona a nota `sem faixa de áudio` (localizada via `note.no_audio_track`).

### Áudio (`native/src/media/audio.rs`)

- Detecção de Wine: `GetProcAddress(GetModuleHandleA("ntdll.dll"), "wine_get_version")`.
- **Wine/Proton** (`start_wine`):
  - Cria um cliente WASAPI auxiliar (`IMMDeviceEnumerator` → `IAudioClient::Initialize` shared →
    `GetService(IAudioRenderClient)`) e lê a vtable de `IAudioRenderClient`.
  - Aplica `VirtualProtect(PAGE_EXECUTE_READWRITE)` na página da vtable e troca as entradas
    `3` (`GetBuffer`) e `4` (`ReleaseBuffer`) por hooks. O hook de `ReleaseBuffer` copia o buffer
    de mixagem (float32 estéreo 48 kHz no Wine; outros formatos são convertidos via libswresample)
    para um sink interno.
  - O mix do `dsound`/`mmdevapi` do jogo inclui somente o áudio do processo do jogo. O descritor
    do host fica `game audio (Wine DirectSound)` / `áudio do jogo (Wine DirectSound)`,
    `audio_only_game=true`.
  - No shutdown, `restore_wine_hook()` restaura as entradas originais da vtable.
- **Windows real** (`start_windows`):
  1. **Process loopback** (`start_process_loopback`): `ActivateAudioInterfaceAsync` com
     `AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK`,
     `VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK`, `TargetProcessId = GetCurrentProcessId()`,
     `ProcessLoopbackMode = INCLUDE_TARGET_PROCESS_TREE`,
     `AUDCLNT_STREAMFLAGS_LOOPBACK | EVENTCALLBACK | AUTOCONVERTPCM | SRC_DEFAULT_QUALITY`.
     Captura apenas o processo do jogo (`game audio (process loopback)`, `audio_only_game=true`).
  2. **Fallback** (`start_device_loopback`): loopback do endpoint padrão
     (`AUDCLNT_STREAMFLAGS_LOOPBACK | EVENTCALLBACK`) se o process loopback falhar
     (ex.: Windows sem suporte). `audio_only_game=false`; o controlador registra a nota
     `audio from default device (not isolated per process)` no histórico do job (localizada).
  3. Se ambos falharem, a captura segue sem áudio e a nota é `sem áudio: <erro>` (localizada).
- O descritor de áudio e `audio_only_game` ficam em `host_config` (`ipc/host.json`).

### Controlador (`src/controller.rs`)

- **Loop principal** (`LOOP_SLEEP_MS = 50 ms`): só lê/parseia `state.json` quando tamanho ou mtime
  mudam (`GetFileAttributesExW`); o stamp só é gravado após ler um JSON `proto=1` válido (se o add-on
  estiver no meio da escrita, tenta de novo no próximo tick). Aplica settings (incluindo idioma),
  processa eventos e comandos, roda timers e publica `host.json` (~1 s em repouso, imediato se
  `dirty`).
- **Eventos**: aceitos por `id` crescente; a DLL responde `ack_event`.
  - `prepare`: inicia a captura da série (`kind=match`); se já existe outra, finaliza a anterior
    ("nova série iniciada").
  - `started`: registra mais uma partida na mesma captura (`matchesStarted`, `match_index`).
  - `ended`: anexa o `.rep`/relatório à captura (`cap.replays`, `matchesEnded`, meta), sem parar a
    captura; `.rep` ausente fica pendente (`pending_replays_`) para ser consolidado na finalização.
    Se o job não é o ativo, cai em `handle_replay_only` (copia o replay para pasta própria; offline sem
    `.rep` é ignorado).
  - `finish`: encerra a captura ativa e enfileira a finalização ("série encerrada"/motivo).
  - `abort`: cancela a captura (preparação que nunca virou partida); `shutdown`: finaliza a captura.
- **Timers e limites**:
  - `stale`: sem `state.json` renovado por `STALE_TIMEOUT_SECONDS = 20 s` durante captura ativa, a
    captura é parada e finalizada (protege contra fechar o jogo/travar).
  - `MAX_CAPTURE_SECONDS = 1800 s` (30 min) por captura.
  - `EVENT_MAX_AGE_SECONDS = 8 s`: eventos mais velhos que isso são marcados *stale*.
  - `TEST_SECONDS = 5 s`: duração do comando `test`.
  - `SHUTDOWN_GRACE_SECONDS = 5 s` para o worker de finalização antes de cancelar.
- **Comandos**:
  - `test`: inicia captura `kind=test` com `stop_at = now + 5 s`; nome final
    `capture_test_YYYYMMDD-HHMMSS` na raiz da pasta de saída. Resposta:
    `Capture test started (5 s)` (localizada).
  - `open_folder`: abre a pasta de saída efetiva no gerenciador de arquivos (`ShellExecuteW`).
    Resposta: `Folder opened: <caminho>` (localizada).
  - Desconhecidos: `cmd_result.ok=false` com `Unknown command: <nome>` (localizada).
- **Nomes e pastas de saída**:
  - Teste: `capture_test_<horário local da captura>.<fmt>` (raiz da pasta de saída).
  - Série (`kind=match`): pasta própria `unique_dir_path(baseOutDir, <stem do 1º .rep da série ou
    UNI2_<job>>)` (sufixo `_2`, `_3`, ... em colisão), contendo:
    - vídeo `<stem do 1º .rep>.<fmt>` (ou `UNI2_<job>.<fmt>` sem replay), via `unique_output_base`;
    - cada `.rep` da série copiado com o **nome original** (sufixo em colisão) via `copy_file_atomic`
      (temporário + rename). Os originais em `UNI2-IM/Replays` nunca são movidos nem apagados.
  - `replay_only`: pasta própria nomeada pelo stem do replay (ou `UNI2_<job>`), com o `.rep` copiado.
  - `folder`, `reps[]`, `matches`, `rep_count`, `profile`, `out_width/out_height` são publicados no job.
- **Histórico** (`work/history.json`):
  - Guarda até `MAX_HISTORY_ENTRIES = 40` entradas concluídas (`ok`, `partial`, `failed`,
    `replay_only`), ordenadas por criação decrescente; jobs `kind=test` não entram.
  - `host.json.jobs` publica no máximo 12 jobs recentes (inclui testes e em andamento) para a UI.
- **Recovery** (no início do controlador e durante `Finished`):
  - `work/*_raw.mkv` com mais de 20 KB viram jobs recuperados: usa o `.json` de metadados
    (`offline`, `matches_started`, `matches_ended`, `replays[]`, `folder`, `profile`, ...) ou
    reconstrói a partir do nome; enfileira finalização com a nota
    `recovered after controller restart` (localizada).
  - Brutos < 20 KB e `.json` órfãos são apagados.
  - `.part.*` antigos são removidos no início (raiz e subpastas de 1 nível).
  - `scan_unpaired_replays`: varre `UNI2-IM/Replays/*_MR-*.rep`; para cada um sem job/cópia conhecida,
    copia para uma pasta própria como `replay_only` (nota
    `replay recovered (controller was not active at match end)`, localizada), mantendo o nome
    original do arquivo.
- **Pasta de saída**:
  - Vazio = padrão: Wine → `Z:\home\<USER>\Videos\UNI2-Recordings` (exibido como
    `/home/<USER>/Videos/UNI2-Recordings` no JSON/UI); Windows → `CSIDL_MYVIDEO\UNI2-Recordings`
    (normalmente `%USERPROFILE%\Videos\UNI2-Recordings`).
  - Caminhos relativos são resolvidos contra a home (`Z:\home\<USER>` no Wine, `%USERPROFILE%` no
    Windows); `~/...` e caminhos Unix absolutos no Wine (`/...` → `Z:\...`) são aceitos.
  - A pasta é criada se não existir (`ensure_dir`).
- **Logs**: `work/native.log` (timestamp local, prefixos `WARN`/`ERROR`) e espelho no log do mod via
  `host->log` (prefixo `[MatchRecorder]`).

## 3. Formato dos arquivos de runtime

- `ipc/state.json` (Lua) e `ipc/host.json` (DLL; temporário + `MoveFileExW(REPLACE_EXISTING|WRITE_THROUGH)`).
- `work/<job>_<seq>_raw.mkv`: Matroska bruto; `work/<job>_<seq>_raw.mkv.json`: metadados para
  recovery (`job`, `kind`, `uid`, `raw`, `offline`, `matches_started`, `matches_ended`, `replays[]`,
  `settings`, `started_epoch`, `ended_epoch`, `rep_name`, `report`, `note`, `reason`, `stop_epoch`,
  `audio_note`).
- Saída final: `<pasta-da-serie>/<stem>.mp4|mkv` + `<pasta-da-serie>/<replay>.rep` (um por partida);
  temporários `.part` são apagados ao final.
- Falha de finalização com bruto preservado: o bruto é renomeado para
  `work/<...>_failed_raw.mkv` (com `.json`) para não entrar em loop de recovery.

## 4. Segurança e limites

- O add-on **nunca** move, apaga ou altera os replays do jogo (`UNI2-IM/Replays`) nem o `REP-DATA`;
  apenas lê o `.rep` salvo pelo próprio jogo com a tag `MR-` e copia.
- O hook de Present é encadeado no hook do mod e é desativado antes do `FreeLibrary`; o hook de
  áudio do Wine restaura as entradas originais da vtable no shutdown.
- O worker de finalização usa uma flag atômica de cancelamento para cancelar remux/reencode e manter
  o bruto para recovery quando o jogo fecha durante a exportação.

## Limitações e observações

- **Validação automatizada (Rust)**: `cargo fmt --all -- --check`,
  `cargo test --workspace --all-targets` (protocolo v1, sessão/jobs, controlador, histórico,
  localização, recovery e finalização) e `cargo clippy --workspace --all-targets -- -D warnings`. O
  target Windows x86 é checado e compilado em release tanto sem bibliotecas FFmpeg (caminho de
  fallback da CI) quanto com as bibliotecas estáticas fixadas de FFmpeg/x264; a DLL PE32 i386 exporta
  `UNI2_AddonInit` e `UNI2_AddonShutdown`, e os layouts FFI i686 de FFmpeg/Win32/D3D9 têm asserções em
  tempo de compilação.
- **Validação de runtime pendente**: captura/áudio/encoding de ponta a ponta sob Wine/Proton e
  Windows real (WASAPI process loopback/fallback, caminhos de shell/pastas), além do fluxo completo
  em jogo (detecção offline, cenas de rematch, HUD acima do GRD, desempenho e idioma na UI real),
  ainda precisam de um ambiente 32-bit com o jogo. A validação legada anterior no Wine/GE-Proton
  11-17 cobriu o ciclo de eventos, sessões contínuas, dispositivos falsos de captura (`leve` 60 fps
  720p, `equilibrado` 30 fps MKV, `leve` com Reencodar, `alto` 1080p e fallbacks) e orientou os
  padrões dos perfis; o port Rust preserva esse comportamento, mas aguarda checagens de runtime
  equivalentes.
- **Histórico de perfis em jogo real**: o teste real de 28/12/2026 (v1.1.0) mostrou drops/hitches com
  captura 1080p + `veryfast`; por isso a v1.2.0 passou a usar por padrão o perfil `leve` (720p
  `superfast`, 1 thread, downscale na GPU, sem `LockRect`/`memcpy` no render thread).
- **Offline**: a detecção depende das cenas/`in_match`/battle mode observados nos logs do mod (cena 1
  = batalha; cena 15 = transição de rematch; 3/5/11 = menus; modo 1 = replay). Se o jogo permanecer em
  cena 1 com `in_match=true` na tela de resultado offline, o fim da partida só será detectado ao sair
  dela (o rematch continua na mesma sessão).
- **Windows**: o caminho de process loopback, fallback de dispositivo, `SHGetFolderPathW` e
  `ShellExecuteW` compila para Win32, mas não foi executado em um Windows real neste ambiente.
  Process loopback requer Windows com suporte a `AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK`
  (Windows 10 build 20348+/Windows 11); em versões sem suporte o fallback de dispositivo é usado
  e registrado em `note`.
- **Legado**: o host externo Python + ffmpeg + PipeWire/PulseAudio das versões anteriores foi
  substituído pela DLL nativa na v1.1.0; agora a DLL nativa é implementada em Rust.
