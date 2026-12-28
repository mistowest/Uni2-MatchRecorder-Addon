# IPC protocol (v1)

UTF-8 JSON files exchanged between `addon/main.lua` and `MatchRecorderCore.dll` in
`UNI2-IM/Addons/MatchRecorder/ipc/`. `host.json` is written atomically (temporary + rename);
`state.json` is written by Lua via `uni2.fs.write` and the DLL ignores partial reads (it only saves
the file stamp after parsing valid JSON, retrying every 50 ms).

- `state.json` — written by **Lua** (events and commands immediately; state heartbeat about every 1 s).
- `host.json` — written by the **DLL** (about every 1 s when idle, or immediately when something
  changes; periodic publishes are at least 1 s apart; state/event/command changes mark it dirty).

Lua considers the host alive only if the DLL's `updated_epoch` is less than **4 s** old
(`host_is_fresh()`). The DLL considers the Lua session alive if `state.json` was refreshed within
**20 s** (during capture) and emits `ack_event` to confirm processed events.

To reduce I/O and CPU usage, Lua only re-reads `host.json` every ~500 ms (and immediately after sending
an event/command), and the DLL only re-reads `state.json` when the file's size or mtime changes
(`GetFileAttributesExW`).

---

## `state.json` (Lua → DLL)

| Field | Type | Description |
|---|---|---|
| `proto` | int | `1` |
| `session` | string | `<epoch>-<random>` generated when the add-on loads |
| `seq` | int | Increments on every state write |
| `rev` | int | Increments when settings/events/commands change |
| `time_ms` | int | Lua time in ms |
| `clock` | number | Game clock (`uni2.clock()`) in seconds |
| `epoch` | int | Unix time (s) of the last write |
| `scene` | int | Current game scene (`GameOffsets`) |
| `scene_frames` | int | Frames in the current scene |
| `in_match` | bool | In a match |
| `online` | bool | In an online context |
| `spectating` | bool | Spectating (not recorded) |
| `training` | bool | Training (not recorded) |
| `phase` | string | Lua local phase (`idle`, `armed`, `recording`, `ending`) |
| `job` | string | Active job/session (id `YYYYMMDD-HHMMSS`) or empty |
| `active` | object | `{job, phase, offline, match_index, match_active, started_clock, ended_clock, rep_name}` |
| `events` | object | Map `id -> event` not yet acknowledged (see below) |
| `cmd` | object | Pending command `{seq, name, arg}` or empty `{}` |
| `settings` | object | `{enabled, format, encode, crf, tail_sec, output_dir, hud, quality, fps, language}` |

### Events (`events`)

Each event has `id` (increasing int), `type`, `job`, `clock`, `time` (Unix s) and `payload`. Lua removes
events with `id <= host.ack_event` when `host.lua_session == state.session`.

| `type` | `payload` | DLL action |
|---|---|---|
| `prepare` | `{offline, local_side}` | Starts the **series** capture (`kind=match`). If another job has an active capture, finalizes it first ("new series started"). If the same job is already active, only updates `offline` if needed. |
| `started` | `{offline, match_index, start_clock, fallback}` | Marks the start of one more match/rematch in the same capture (`matchesStarted`, `match_index`); does not restart the video. |
| `ended` | `{job, offline, match_index, ending, winner, local_side, chara, chara_name, steam_id, rep_name, rep_bytes, save_error, no_capture}` | End of one match in the series: attaches the `.rep` (if any) to the capture list and updates `matchesEnded`. **Does not end the capture.** If the job is not active, falls back to the `replay_only` flow. |
| `finish` | `{reason, match_index}` | Ends the series: stops the active capture and finalizes the video + all attached `.rep` files. |
| `abort` | `{reason}` | Cancels a preparation that never became a match (discards the capture, no final job). |
| `shutdown` | `{}` | Add-on/game shutdown (finalizes the active capture). |

Notes:

- Events older than `8 s` (`time` relative to local clock) are treated as *stale* and ignored (except
  `ended`, which still tries to copy the `.rep`).
- `no_capture=true` in `ended` (e.g. add-on loaded mid-match, no `prepare`) copies the `.rep` as
  `replay_only` into the replay's own folder.
- `offline=true` + empty `rep_name` in `ended`: only counts the match (no `.rep`); in `replay_only`, an
  offline `ended` without `.rep` is ignored.
- Non-empty `save_error` is recorded in the job; the `.rep` is only copied if it exists and has size > 0.
- In the online flow, Lua saves the replay with
  `uni2.replay.save_record(record, "MR-"..job_id, "", "")`; all `.rep` files of the same series use the
  same `MR-<job>` tag (the game generates distinct names per match with timestamp + match number).

### Commands (`cmd`)

| `name` | `arg` | Effect | Reply (`cmd_result`, English default) |
|---|---|---|---|
| `test` | `""` | 5 s test capture (job `test-YYYYMMDD-HHMMSS`, file `capture_test_*` in the output folder root) | `ok=true`, `Capture test started (5 s)` |
| `open_folder` | `""` | Opens the output folder in the file manager | `ok=true`, `Folder opened: <path>` |
| other | — | — | `ok=false`, `Unknown command: <name>` |

Reply messages are localized by the DLL using `settings.language` (`en`, `pt-BR` or `es`). Lua sends an
increasing `seq` and matches `cmd_result` by `seq`.

---

## `host.json` (DLL → Lua)

| Field | Type | Description |
|---|---|---|
| `proto` | int | `1` |
| `host_pid` | int | PID of the process (game) |
| `host_version` | string | Native version (`1.3.0`) |
| `updated_epoch` | number | Unix time of the last update (freshness ≤ 4 s) |
| `updated_mono` | number | Internal monotonic time |
| `lua_session` | string | `session` from the most recent `state.json` read by the DLL |
| `ack_event` | int | Highest processed event `id` |
| `cmd_seq` | int | `seq` of the last processed command |
| `cmd_result` | object/null | `{seq, ok, message, at}` of the last command |
| `state` | string | `idle`, `capturing`, `encoding` or `test` |
| `status_text` | string | Short UI text (`Waiting for match`, `Recording online series`, `Recording offline match`, ...) |
| `detail` | string | Detail (e.g. `Match 2 - 1 replay(s)` or `Job <id>`) |
| `active_job` | string/null | Job being captured/finalized |
| `capture_elapsed` | number | Seconds since the active capture started |
| `active_matches` | int | Matches started in the active capture |
| `active_reps` | int | Replays attached to the active capture |
| `active_offline` | bool | Active capture is offline |
| `output_dir` | string | Effective output folder (display path) |
| `jobs` | array | Up to 12 recent jobs (in progress, tests and finished) |
| `last_error` | string | Last relevant error (empty if none) |
| `host_config` | object | `{geometry, offset, audio, audio_only_game, audio_fallback, encoder}` |

`status_text`, `detail`, `cmd_result.message`, `last_error`, job `title`/`error`/`note` and
`host_config` values are emitted in the language selected by `state.json.settings.language`
(English by default; `pt-BR` and `es` supported).

### Job in `jobs[]`

Fields: `job`, `kind` (`match`/`test`), `status` (`recording`, `ending`, `ok`, `partial`, `failed`,
`replay_only`), `title`, `video`, `rep`, `folder`, `duration`, `size`, `format`, `encode`, `crf`,
`created_epoch`, `finished_epoch`, `ending`, `winner`, `chara_name`, `error`, `note`, `rep_name`,
`rep_bytes`, `offline`, `matches`, `rep_count`, `reps[]` (`{name, path, rep_name, match_index, ending,
winner, chara_name, rep_bytes, offline}`), `profile`, `out_width`, `out_height`.

- `ok`: final video and all expected `.rep` files copied (online), or final video generated (offline).
- `partial`: final video generated, but an expected `.rep` was not found/copied.
- `failed`: neither video nor `.rep`.
- `replay_only`: only a recovered `.rep` (no video).
- `folder`: series folder (or replay folder, in `replay_only`); for `kind=test`, the output folder itself.
- `note`: warnings, localized (e.g. `audio from default device (not isolated per process)`,
  `recovered after controller restart`, `no audio track`).

### `host_config`

| Field | Example (English) | Description |
|---|---|---|
| `geometry` | `backbuffer` | Video source (D3D9 backbuffer) |
| `offset` | `0,0` | Offset (unused for the backbuffer) |
| `audio` | `hook mmdevapi (game only)` or `WASAPI process loopback (game only)` | Active audio mode on the OS |
| `audio_only_game` | `true` | Whether audio capture is isolated to the game process |
| `audio_fallback` | `default device loopback` | Windows fallback if process loopback fails |
| `encoder` | `internal libx264` | Embedded encoder |

---

## Settings (`state.json.settings` ↔ `[MatchRecorder]` in the mod)

| JSON field | INI key | Default | Values |
|---|---|---|---|
| `enabled` | `Enabled` | `true` | bool |
| `format` | `Format` | `mp4` | `mp4` / `mkv` |
| `encode` | `Encode` | `copy` | `copy` (quick copy) / `encode` (re-encode) |
| `crf` | `Crf` | `20` | 14–32 (used only for `Encode=encode` export) |
| `tail_sec` | `TailSec` | `0` | Always `0` in the current protocol (a series only ends on `finish`) |
| `output_dir` | `OutputDir` | `""` | Empty = OS default; accepts `~`, relative/absolute path |
| `hud` | `Hud` | `true` | Show REC icon on HUD (fixed, centered above the GRD) |
| `quality` | `Quality` | `leve` | `leve` (720p, superfast, CRF 20) / `equilibrado` (720p, veryfast, CRF 19) / `alto` (native, veryfast, CRF 18) |
| `fps` | `Fps` | `60` | `30` or `60` |
| `language` | `Language` | `en` | `en` / `pt-BR` / `es` — UI and native message language |

The default output folder is `~/Videos/UNI2-Recordings` on Wine (`Z:\home\<USER>\Videos\UNI2-Recordings`)
and `%USERPROFILE%\Videos\UNI2-Recordings` (via `CSIDL_MYVIDEO`) on Windows.
