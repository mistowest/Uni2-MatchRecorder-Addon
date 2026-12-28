# Protocolo IPC (v1)

> [English](../IPC.md) · **Português (Brasil)** · [Español](../es/IPC.md)

Arquivos JSON UTF-8 trocados entre `addon/main.lua` e `MatchRecorderCore.dll` em
`UNI2-IM/Addons/MatchRecorder/ipc/`. O `host.json` é escrito atomicamente (temporário + rename); o
`state.json` é escrito pelo Lua via `uni2.fs.write` e a DLL ignora leituras parciais (só grava o stamp
do arquivo depois de ler um JSON válido, tentando de novo a cada 50 ms).

- `state.json` — escrito pelo **Lua** (eventos e comandos na hora; heartbeat de estado a cada ~1 s).
- `host.json` — escrito pela **DLL** (a cada ~1 s em repouso, ou imediatamente quando algo muda, com
  intervalo mínimo de 1 s entre publicações periódicas; mudanças de estado/eventos/comandos marcam
  dirty).

O Lua considera o host ativo somente se `updated_epoch` da DLL tiver menos de **4 s**
(`host_is_fresh()`). A DLL considera a sessão Lua ativa se `state.json` for renovado dentro de
**20 s** (durante captura) e emite `ack_event` para confirmar eventos processados.

Para reduzir I/O e uso de CPU, o Lua só relê `host.json` a cada ~500 ms (e imediatamente após enviar um
evento/comando) e a DLL só relê `state.json` quando tamanho ou mtime do arquivo mudam
(`GetFileAttributesExW`).

---

## `state.json` (Lua → DLL)

| Campo | Tipo | Descrição |
|---|---|---|
| `proto` | int | `1` |
| `session` | string | `<epoch>-<aleatório>` gerado ao carregar o add-on |
| `seq` | int | Incrementa a cada escrita de estado |
| `rev` | int | Incrementa quando settings/eventos/comandos mudam |
| `time_ms` | int | Tempo do Lua em ms |
| `clock` | number | Relógio de jogo (`uni2.clock()`) em segundos |
| `epoch` | int | Unix time (s) da última escrita |
| `scene` | int | Cena atual do jogo (`GameOffsets`) |
| `scene_frames` | int | Frames na cena |
| `in_match` | bool | Em partida |
| `online` | bool | Em contexto online |
| `spectating` | bool | Assistindo (não grava) |
| `training` | bool | Treino (não grava) |
| `phase` | string | Fase local do Lua (`idle`, `armed`, `recording`, `ending`) |
| `job` | string | Job/sessão ativo (id `YYYYMMDD-HHMMSS`) ou vazio |
| `active` | object | `{job, phase, offline, match_index, match_active, started_clock, ended_clock, rep_name}` |
| `events` | object | Mapa `id -> evento` ainda não confirmado (ver abaixo) |
| `cmd` | object | Comando pendente `{seq, name, arg}` ou vazio `{}` |
| `settings` | object | `{enabled, format, encode, crf, tail_sec, output_dir, hud, quality, fps, language}` |

### Eventos (`events`)

Cada evento tem `id` (int crescente), `type`, `job`, `clock`, `time` (Unix s) e `payload`.
O Lua remove eventos com `id <= host.ack_event` quando `host.lua_session == state.session`.

| `type` | `payload` | Ação da DLL |
|---|---|---|
| `prepare` | `{offline, local_side}` | Inicia a captura de uma **série** (`kind=match`). Se já houver captura ativa de outro job, finaliza a anterior antes ("nova série iniciada"). Se o mesmo job já estiver ativo, apenas atualiza `offline` se preciso. |
| `started` | `{offline, match_index, start_clock, fallback}` | Marca o início de mais uma partida/rematch dentro da mesma captura (`matchesStarted`, `match_index`); não reinicia o vídeo. |
| `ended` | `{job, offline, match_index, ending, winner, local_side, chara, chara_name, steam_id, rep_name, rep_bytes, save_error, no_capture}` | Fim de uma partida da série: anexa o `.rep` (se houver) à lista da captura e atualiza `matchesEnded`. **Não encerra a captura.** Se o job não estiver ativo, cai no fluxo `replay_only`. |
| `finish` | `{reason, match_index}` | Encerra a série: para a captura ativa e finaliza vídeo + todos os `.rep` anexados. |
| `abort` | `{reason}` | Cancela uma preparação que nunca virou partida (descarta a captura, sem job final). |
| `shutdown` | `{}` | Encerramento do add-on/jogo (finaliza a captura ativa). |

Observações:

- Eventos com mais de `8 s` (`time` em relação ao relógio local) são tratados como *stale* e ignorados
  (exceto `ended`, que ainda tenta copiar o `.rep`).
- `no_capture=true` em `ended` (ex.: add-on carregado no meio da partida, sem `prepare`) copia o `.rep`
  como `replay_only` na pasta própria do replay.
- `offline=true` + `rep_name` vazio em `ended`: só contabiliza a partida (sem `.rep`); em `replay_only`,
  um `ended` offline sem `.rep` é ignorado.
- `save_error` não vazio é registrado no job; o `.rep` só é copiado se existir e tiver tamanho > 0.
- No fluxo online, o Lua salva o replay com `uni2.replay.save_record(record, "MR-"..job_id, "", "")`;
  todos os `.rep` da mesma série usam a mesma tag `MR-<job>` (o jogo gera nomes distintos por partida
  com timestamp + número da partida).

### Comandos (`cmd`)

| `name` | `arg` | Efeito | Resposta (`cmd_result`, padrão em inglês) |
|---|---|---|---|
| `test` | `""` | Captura de teste de 5 s (job `test-YYYYMMDD-HHMMSS`, arquivo `capture_test_*` na raiz da pasta de saída) | `ok=true`, `Capture test started (5 s)` |
| `open_folder` | `""` | Abre a pasta de saída no gerenciador | `ok=true`, `Folder opened: <caminho>` |
| outro | — | — | `ok=false`, `Unknown command: <nome>` |

As respostas são localizadas pela DLL conforme `settings.language` (`en`, `pt-BR` ou `es`); com
`pt-BR`, por exemplo: `Teste de captura iniciado (5 s)`, `Pasta aberta: <caminho>`,
`Comando desconhecido: <nome>`. O Lua envia `seq` crescente e casa `cmd_result` por `seq`.

---

## `host.json` (DLL → Lua)

| Campo | Tipo | Descrição |
|---|---|---|
| `proto` | int | `1` |
| `host_pid` | int | PID do processo (jogo) |
| `host_version` | string | Versão nativa (`1.3.0`) |
| `updated_epoch` | number | Unix time da última atualização (freshness ≤ 4 s) |
| `updated_mono` | number | Tempo monotônico interno |
| `lua_session` | string | `session` do `state.json` mais recente lido pela DLL |
| `ack_event` | int | Maior `id` de evento processado |
| `cmd_seq` | int | `seq` do último comando processado |
| `cmd_result` | object/null | `{seq, ok, message, at}` do último comando |
| `state` | string | `idle`, `capturing`, `encoding` ou `test` |
| `status_text` | string | Texto curto para a UI (`Waiting for match`, `Recording online series`, `Recording offline match`, ...; traduzido conforme o idioma) |
| `detail` | string | Detalhe (ex.: `Match 2 - 1 replay(s)` ou `Job <id>`) |
| `active_job` | string/null | Job em captura/finalização |
| `capture_elapsed` | number | Segundos desde o início da captura ativa |
| `active_matches` | int | Partidas iniciadas na captura ativa |
| `active_reps` | int | Replays anexados à captura ativa |
| `active_offline` | bool | Captura ativa é offline |
| `output_dir` | string | Pasta de saída efetiva (caminho exibível) |
| `jobs` | array | Até 12 jobs recentes (em andamento, testes e concluídos) |
| `last_error` | string | Último erro relevante (vazio se nenhum) |
| `host_config` | object | `{geometry, offset, audio, audio_only_game, audio_fallback, encoder}` |

`status_text`, `detail`, `cmd_result.message`, `last_error`, `title`/`error`/`note` dos jobs e os
valores de `host_config` são emitidos no idioma selecionado em `state.json.settings.language`
(inglês por padrão; `pt-BR` e `es` suportados).

### Job em `jobs[]`

Campos: `job`, `kind` (`match`/`test`), `status` (`recording`, `ending`, `ok`, `partial`,
`failed`, `replay_only`), `title`, `video`, `rep`, `folder`, `duration`, `size`, `format`, `encode`, `crf`,
`created_epoch`, `finished_epoch`, `ending`, `winner`, `chara_name`, `error`, `note`, `rep_name`,
`rep_bytes`, `offline`, `matches`, `rep_count`, `reps[]` (`{name, path, rep_name, match_index, ending,
winner, chara_name, rep_bytes, offline}`), `profile`, `out_width`, `out_height`.

- `ok`: vídeo final e todos os `.rep` esperados copiados (online), ou vídeo final gerado (offline).
- `partial`: vídeo final gerado, mas algum `.rep` esperado não foi encontrado/copiado.
- `failed`: nem vídeo nem `.rep`.
- `replay_only`: apenas `.rep` recuperado (sem vídeo).
- `folder`: pasta da série (ou do replay, em `replay_only`); para `kind=test`, a própria pasta de saída.
- `note`: avisos, localizados (ex.: `audio from default device (not isolated per process)` /
  `áudio do dispositivo padrão (não isolado por processo)`, `recovered after controller restart` /
  `recuperado após reinício do controlador`, `no audio track` / `sem faixa de áudio`).

### `host_config`

| Campo | Exemplo (inglês) | Descrição |
|---|---|---|
| `geometry` | `backbuffer` | Origem do vídeo (backbuffer D3D9) |
| `offset` | `0,0` | Offset (não usado no backbuffer) |
| `audio` | `hook mmdevapi (game only)` ou `WASAPI process loopback (game only)` | Modo de áudio ativo no SO (localizado) |
| `audio_only_game` | `true` | Se a captura de áudio está isolada no processo do jogo |
| `audio_fallback` | `default device loopback` | Fallback do Windows se process loopback falhar (localizado) |
| `encoder` | `internal libx264` | Encoder embutido (localizado) |

---

## Settings (`state.json.settings` ↔ `[MatchRecorder]` no mod)

| Campo JSON | Chave INI | Padrão | Valores |
|---|---|---|---|
| `enabled` | `Enabled` | `true` | bool |
| `format` | `Format` | `mp4` | `mp4` / `mkv` |
| `encode` | `Encode` | `copy` | `copy` (cópia rápida) / `encode` (reencodar) |
| `crf` | `Crf` | `20` | 14–32 (usado só em `Encode=encode` na exportação) |
| `tail_sec` | `TailSec` | `0` | Sempre `0` no protocolo atual (a série só termina em `finish`) |
| `output_dir` | `OutputDir` | `""` | Vazio = padrão do SO; aceita `~`, caminho relativo/absoluto |
| `hud` | `Hud` | `true` | Mostrar o ícone REC no HUD (fixo, centralizado acima do GRD) |
| `quality` | `Quality` | `leve` | `leve` (720p, superfast, CRF 20) / `equilibrado` (720p, veryfast, CRF 19) / `alto` (nativo, veryfast, CRF 18) |
| `fps` | `Fps` | `60` | `30` ou `60` |
| `language` | `Language` | `en` | `en` / `pt-BR` / `es` — idioma da UI e das mensagens nativas |

A pasta de saída padrão é `~/Videos/UNI2-Recordings` no Wine (`Z:\home\<USER>\Videos\UNI2-Recordings`)
e `%USERPROFILE%\Videos\UNI2-Recordings` (via `CSIDL_MYVIDEO`) no Windows.
