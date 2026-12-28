-- Match Recorder - Lua add-on for UNI2 Improvement Mod
-- Detecta partidas online e offline (VS Player/CPU), salva cada replay .rep com
-- uma tag propria e coordena com o controlador nativo (MatchRecorderCore.dll)
-- via arquivos IPC. A gravacao e continua entre rematches: so termina ao voltar
-- ao lobby/menu, quando a serie realmente acaba ou ao fechar o jogo.

local VERSION = "1.3.0"
local SECTION = "MatchRecorder"
local PROTO = 1

-- Cenas do jogo (GameOffsets)
local SCENE_BATTLE = 1
local SCENE_BOOT = 2
local SCENE_MENU = 3
local SCENE_MAIN_MENU = 5
local SCENE_IN_MENUS = 11
local SCENE_WIN_DEMO = 12
local SCENE_ROOM_BATTLE_START = 15
local SCENE_REPLAY_LIST = 46
local SCENE_NETWORK = 49

-- RVAs de estado da batalha (GameOffsets)
local BATTLE_MODE_RVA = 0x5a5948
local kOfflineRematchGrace = 30.0
local kWinDemoTimeout = 25.0

-- Paleta baseada no visual do Rank Wars
local kAccent = { 0.063, 0.725, 0.506, 1.00 }
local kAccentDark = { 0.055, 0.240, 0.180, 1.00 }
local kCard = { 0.075, 0.098, 0.090, 0.96 }
local kCardEdge = { 0.118, 0.161, 0.145, 1.00 }
local kDone = { 0.204, 0.827, 0.600, 1.00 }
local kIdle = { 0.35, 0.42, 0.39, 1.00 }
local kText = { 0.922, 0.949, 0.933, 1.00 }
local kMuted = { 0.490, 0.573, 0.537, 1.00 }
local kGlow = { 0.063, 0.725, 0.506, 0.35 }
local kProblem = { 0.320, 0.078, 0.118, 0.65 }
local kProblemEdge = { 0.957, 0.247, 0.369, 0.85 }
local kPillIdle = { 0.075, 0.120, 0.105, 0.95 }
local kPillRec = { 0.660, 0.105, 0.145, 0.96 }
local kPillWarn = { 0.560, 0.330, 0.060, 0.96 }

-- Localization (default: English; also pt-BR and es)
local cfg = {}

local I18N = {
	en = {
		pill_paused = "PAUSED",
		pill_offline = "OFFLINE",
		pill_recording = "RECORDING",
		pill_exporting = "EXPORTING",
		pill_ready = "READY",
		pill_testing = "TESTING",
		step_waiting = "Waiting",
		step_armed = "Armed",
		step_recording = "Recording",
		step_exporting = "Exporting",
		step_saved = "Saved",
		quality_low = "Low 720p",
		quality_balanced = "Balanced 720p",
		quality_high = "High 1080p",
		enc_quick_copy = "quick copy",
		status_recording = "Recording...",
		status_finalizing = "Finalizing recording...",
		status_exporting = "Exporting...",
		status_test_done = "Capture test complete",
		status_offline_saved = "Offline video saved",
		status_offline_saved_n = "Offline video saved (%d matches)",
		status_online_saved = "Video + replay saved",
		status_online_saved_n = "Video + %d replays saved",
		status_partial = "Partial recording",
		status_replay_only = "Replay saved (no video)",
		status_failed = "Recording failed",
		capture_test_title = "Capture test",
		matches_n = "%d matches",
		replays_n = "%d replays",
		copy_short = "copy",
		folder_label = "Folder: ",
		video_label = "Video: ",
		replay_label = "Replay: ",
		more_replays = "... and %d more replay(s)",
		replay_n = "Replay %d: %s",
		btn_copy_folder = "Copy folder",
		btn_copy_video = "Copy video path",
		btn_copy_replay = "Copy replay",
		toast_folder_copied = "Folder path copied",
		toast_video_copied = "Video path copied",
		toast_replay_copied = "Replay path copied",
		disabled_title = "Automatic recording disabled",
		disabled_detail = "Enable it in Settings to automatically record online and offline matches.",
		host_offline_title = "Native controller unavailable",
		host_offline_detail = "Check that MatchRecorderCore.dll loaded (UNI2-IM/Logs and work/native.log).",
		preparing_offline = "Preparing offline match...",
		preparing_online = "Preparing match...",
		preparing_detail = "Job %s · capture started before combat",
		recording_offline = "Recording offline - %s",
		recording_online = "Recording - %s",
		match_detail_offline = "Match %d (offline) · Job %s · %s",
		match_detail = "Match %d · Job %s · %s",
		series_waiting = "Series in progress - waiting for rematch or lobby",
		series_detail = "%d match(es) · %s · %s",
		saved_title = "Recording saved",
		partial_title = "Partial recording",
		export_failed_title = "Export failed",
		exporting_series = "Exporting video and replays...",
		series_ending = "Series ended - finalizing...",
		job_label = "Job %s",
		test_running = "Capture test in progress...",
		test_running_detail = "Recording 5 seconds of screen and game audio",
		capturing_offline = "Capturing offline series...",
		capturing_online = "Capturing series...",
		exporting_state = "Exporting recording...",
		exporting_state_detail = "Wait for the file to finish",
		waiting_title = "Waiting for a match",
		waiting_detail = "Recording starts automatically in online or offline matches (VS Player/CPU).",
		tab_recording = "Recording",
		tab_settings = "Settings",
		latest_test = "LATEST TEST",
		latest_result = "LATEST RESULT",
		no_recordings = "No recordings yet",
		no_recordings_hint = "Recordings appear here as soon as the first match ends.",
		recent_recordings = "RECENT RECORDINGS",
		btn_test_capture = "Test capture (5 s)",
		tip_test_capture = "Records 5 seconds of screen and game audio to validate capture",
		btn_open_folder = "Open folder",
		tip_open_folder = "Opens the output folder in the file manager",
		sec_language = "LANGUAGE",
		language_hint = "Interface language. Default: English.",
		lang_en = "English",
		lang_pt = "Português (Brasil)",
		lang_es = "Español",
		sec_recording = "RECORDING",
		opt_auto = "Automatically record matches (online and offline)",
		opt_hud = "Show REC icon in HUD during matches",
		tip_hud = "The REC badge stays centered above the GRD and only appears during a match",
		hint_recording = "Recording continues across rematches and ends when you return to the lobby, leave the match, or close the game.",
		sec_quality = "QUALITY / PERFORMANCE",
		q_low_btn = "Low",
		q_balanced_btn = "Balanced",
		q_high_btn = "High",
		tip_q_low = "720p, x264 superfast, CRF 20, 1 thread - lowest CPU usage (recommended)",
		tip_q_balanced = "720p, x264 veryfast, CRF 19, 1 thread - better quality with moderate CPU usage",
		tip_q_high = "Native resolution (up to 1080p), x264 veryfast, CRF 18, 1 thread - highest quality and CPU usage",
		tip_fps30 = "Records at 30 frames per second - lighter on the PC",
		tip_fps60 = "Records at 60 frames per second - smoother",
		sec_format = "FORMAT / EXPORT",
		tip_format = "MP4 (H.264 + AAC, faststart) for compatibility; MKV for Matroska",
		enc_copy_btn = "Quick copy",
		enc_encode_btn = "Re-encode (smaller)",
		tip_encode = "Quick copy: remuxes the recorded H.264 video and converts audio to AAC. Re-encode: produces smaller H.264 with the selected CRF on export",
		crf_label = "Export CRF (lower = better)",
		hint_series_folder = "Each series gets its own folder with the video and the .rep replays of every match.",
		hint_profile = "Game audio only; Low profile: 720p x264 superfast, 1 thread.",
		sec_output = "OUTPUT FOLDER",
		output_default_prefix = "Default: %s",
		btn_apply = "Apply",
		btn_default = "Default",
		output_effective = "Effective folder: %s",
		hint_output_1 = "Each recording goes into its own subfolder inside it.",
		hint_output_2 = "Leave blank to use ~/Videos/UNI2-Recordings.",
		cfg_saved_note = "Settings are saved automatically in ModSettings.ini.",
		toast_saved = "Recording saved: %s",
		toast_partial = "Partial recording: %s",
		toast_replay_only = "Replay saved (no video): %s",
		toast_failed = "Recording failed: %s",
		toast_save_failed = "Failed to save replay: %s",
		error_save_empty = "uni2.replay.save_record returned an empty path",
		window_summary = "Automatically records online and offline matches (VS Player/CPU) and exports the video (MP4/MKV) with the .rep replays in separate folders per series.",
		reason_disabled = "recording disabled",
		reason_left_lobby = "returned to lobby/menu",
		reason_win_demo = "end of series",
		reason_switched_offline = "switched to offline match",
		reason_offline_end = "end of offline series",
		reason_prep_cancelled = "preparation cancelled",
	},
	["pt-BR"] = {
		pill_paused = "PAUSADO",
		pill_offline = "OFFLINE",
		pill_recording = "GRAVANDO",
		pill_exporting = "EXPORTANDO",
		pill_ready = "PRONTO",
		pill_testing = "TESTE",
		step_waiting = "Aguardando",
		step_armed = "Armado",
		step_recording = "Gravando",
		step_exporting = "Exportando",
		step_saved = "Salvo",
		quality_low = "Leve 720p",
		quality_balanced = "Equilibrado 720p",
		quality_high = "Alto 1080p",
		enc_quick_copy = "cópia rápida",
		status_recording = "Gravando...",
		status_finalizing = "Finalizando gravação...",
		status_exporting = "Exportando...",
		status_test_done = "Teste concluído",
		status_offline_saved = "Vídeo offline salvo",
		status_offline_saved_n = "Vídeo offline salvo (%d partidas)",
		status_online_saved = "Vídeo + replay salvos",
		status_online_saved_n = "Vídeo + %d replays salvos",
		status_partial = "Gravação parcial",
		status_replay_only = "Replay salvo (sem vídeo)",
		status_failed = "Falha na gravação",
		capture_test_title = "Teste de captura",
		matches_n = "%d partidas",
		replays_n = "%d replays",
		copy_short = "cópia",
		folder_label = "Pasta: ",
		video_label = "Vídeo: ",
		replay_label = "Replay: ",
		more_replays = "... e mais %d replay(s)",
		replay_n = "Replay %d: %s",
		btn_copy_folder = "Copiar pasta",
		btn_copy_video = "Copiar caminho do vídeo",
		btn_copy_replay = "Copiar replay",
		toast_folder_copied = "Caminho da pasta copiado",
		toast_video_copied = "Caminho do vídeo copiado",
		toast_replay_copied = "Caminho do replay copiado",
		disabled_title = "Gravação automática desativada",
		disabled_detail = "Ative em Ajustes para gravar partidas online e offline automaticamente.",
		host_offline_title = "Controlador nativo indisponível",
		host_offline_detail = "Confira se MatchRecorderCore.dll carregou (UNI2-IM/Logs e work/native.log).",
		preparing_offline = "Preparando partida offline...",
		preparing_online = "Preparando partida...",
		preparing_detail = "Job %s · gravação iniciada antes do combate",
		recording_offline = "Gravando offline - %s",
		recording_online = "Gravando - %s",
		match_detail_offline = "Partida %d (offline) · Job %s · %s",
		match_detail = "Partida %d · Job %s · %s",
		series_waiting = "Série em andamento - aguardando rematch ou lobby",
		series_detail = "%d partida(s) · %s · %s",
		saved_title = "Gravação salva",
		partial_title = "Gravação parcial",
		export_failed_title = "Falha ao exportar",
		exporting_series = "Exportando vídeo e replays...",
		series_ending = "Série encerrada - finalizando...",
		job_label = "Job %s",
		test_running = "Teste de captura em andamento...",
		test_running_detail = "Gravando 5 segundos da tela e do áudio do jogo",
		capturing_offline = "Capturando série offline...",
		capturing_online = "Capturando série...",
		exporting_state = "Exportando gravação...",
		exporting_state_detail = "Aguarde a conclusão do arquivo",
		waiting_title = "Aguardando partida",
		waiting_detail = "A gravação começa sozinha em partidas online ou offline (VS Player/CPU).",
		tab_recording = "Gravação",
		tab_settings = "Ajustes",
		latest_test = "ÚLTIMO TESTE",
		latest_result = "ÚLTIMO RESULTADO",
		no_recordings = "Nenhuma gravação ainda",
		no_recordings_hint = "As gravações aparecem aqui assim que a primeira partida terminar.",
		recent_recordings = "GRAVAÇÕES RECENTES",
		btn_test_capture = "Testar captura (5 s)",
		tip_test_capture = "Grava 5 segundos da tela e do áudio do jogo para validar a captura",
		btn_open_folder = "Abrir pasta",
		tip_open_folder = "Abre a pasta de saída no gerenciador de arquivos",
		sec_language = "IDIOMA",
		language_hint = "Idioma da interface. Padrão: English.",
		lang_en = "English",
		lang_pt = "Português (Brasil)",
		lang_es = "Español",
		sec_recording = "GRAVAÇÃO",
		opt_auto = "Gravar automaticamente partidas (online e offline)",
		opt_hud = "Mostrar ícone REC no HUD durante a partida",
		tip_hud = "O selo REC fica fixo centralizado acima do GRD e só aparece durante a partida",
		hint_recording = "A gravação continua entre rematches e termina ao voltar ao lobby, sair da partida ou fechar o jogo.",
		sec_quality = "QUALIDADE / DESEMPENHO",
		q_low_btn = "Leve",
		q_balanced_btn = "Equilibrado",
		q_high_btn = "Alto",
		tip_q_low = "720p, x264 superfast, CRF 20, 1 thread - menor uso de CPU (recomendado)",
		tip_q_balanced = "720p, x264 veryfast, CRF 19, 1 thread - melhor qualidade com uso moderado de CPU",
		tip_q_high = "Resolução nativa (até 1080p), x264 veryfast, CRF 18, 1 thread - maior qualidade e maior uso de CPU",
		tip_fps30 = "Grava a 30 quadros por segundo - mais leve para o PC",
		tip_fps60 = "Grava a 60 quadros por segundo - mais fluido",
		sec_format = "FORMATO / EXPORTAÇÃO",
		tip_format = "MP4 (H.264 + AAC, faststart) para compatibilidade; MKV para matroska",
		enc_copy_btn = "Cópia rápida",
		enc_encode_btn = "Reencodar (menor)",
		tip_encode = "Cópia rápida: remuxa o vídeo H.264 gravado e converte o áudio para AAC. Reencodar: gera H.264 menor com CRF ao exportar",
		crf_label = "CRF da exportação (menor = melhor)",
		hint_series_folder = "Cada série gera uma pasta própria com o vídeo e os replays .rep de cada partida.",
		hint_profile = "Áudio somente do jogo; perfil Leve: 720p x264 superfast, 1 thread.",
		sec_output = "PASTA DE SAÍDA",
		output_default_prefix = "Padrão: %s",
		btn_apply = "Aplicar",
		btn_default = "Padrão",
		output_effective = "Pasta efetiva: %s",
		hint_output_1 = "Cada gravação fica em uma subpasta própria dentro dela.",
		hint_output_2 = "Deixe em branco para usar ~/Videos/UNI2-Recordings.",
		cfg_saved_note = "Configurações salvas automaticamente em ModSettings.ini.",
		toast_saved = "Gravação salva: %s",
		toast_partial = "Gravação parcial: %s",
		toast_replay_only = "Replay salvo (sem vídeo): %s",
		toast_failed = "Falha na gravação: %s",
		toast_save_failed = "Falha ao salvar replay: %s",
		error_save_empty = "uni2.replay.save_record retornou caminho vazio",
		window_summary = "Grava partidas online e offline (VS Player/CPU) automaticamente e exporta o vídeo (MP4/MKV) com os replays .rep em pastas separadas por série.",
		reason_disabled = "gravação desativada",
		reason_left_lobby = "voltou ao lobby/menu",
		reason_win_demo = "fim da série",
		reason_switched_offline = "trocou para partida offline",
		reason_offline_end = "fim da série offline",
		reason_prep_cancelled = "preparação cancelada",
	},
	es = {
		pill_paused = "PAUSADO",
		pill_offline = "OFFLINE",
		pill_recording = "GRABANDO",
		pill_exporting = "EXPORTANDO",
		pill_ready = "LISTO",
		pill_testing = "PRUEBA",
		step_waiting = "Esperando",
		step_armed = "Armado",
		step_recording = "Grabando",
		step_exporting = "Exportando",
		step_saved = "Guardado",
		quality_low = "Bajo 720p",
		quality_balanced = "Equilibrado 720p",
		quality_high = "Alto 1080p",
		enc_quick_copy = "copia rápida",
		status_recording = "Grabando...",
		status_finalizing = "Finalizando grabación...",
		status_exporting = "Exportando...",
		status_test_done = "Prueba de captura completada",
		status_offline_saved = "Video offline guardado",
		status_offline_saved_n = "Video offline guardado (%d partidas)",
		status_online_saved = "Video + replay guardados",
		status_online_saved_n = "Video + %d replays guardados",
		status_partial = "Grabación parcial",
		status_replay_only = "Replay guardado (sin video)",
		status_failed = "Fallo en la grabación",
		capture_test_title = "Prueba de captura",
		matches_n = "%d partidas",
		replays_n = "%d replays",
		copy_short = "copia",
		folder_label = "Carpeta: ",
		video_label = "Video: ",
		replay_label = "Replay: ",
		more_replays = "... y %d replay(s) más",
		replay_n = "Replay %d: %s",
		btn_copy_folder = "Copiar carpeta",
		btn_copy_video = "Copiar ruta del video",
		btn_copy_replay = "Copiar replay",
		toast_folder_copied = "Ruta de la carpeta copiada",
		toast_video_copied = "Ruta del video copiada",
		toast_replay_copied = "Ruta del replay copiada",
		disabled_title = "Grabación automática desactivada",
		disabled_detail = "Actívala en Ajustes para grabar partidas online y offline automáticamente.",
		host_offline_title = "Controlador nativo no disponible",
		host_offline_detail = "Comprueba que MatchRecorderCore.dll se cargó (UNI2-IM/Logs y work/native.log).",
		preparing_offline = "Preparando partida offline...",
		preparing_online = "Preparando partida...",
		preparing_detail = "Job %s · grabación iniciada antes del combate",
		recording_offline = "Grabando offline - %s",
		recording_online = "Grabando - %s",
		match_detail_offline = "Partida %d (offline) · Job %s · %s",
		match_detail = "Partida %d · Job %s · %s",
		series_waiting = "Serie en curso - esperando revancha o lobby",
		series_detail = "%d partida(s) · %s · %s",
		saved_title = "Grabación guardada",
		partial_title = "Grabación parcial",
		export_failed_title = "Fallo al exportar",
		exporting_series = "Exportando video y replays...",
		series_ending = "Serie terminada - finalizando...",
		job_label = "Job %s",
		test_running = "Prueba de captura en curso...",
		test_running_detail = "Grabando 5 segundos de pantalla y audio del juego",
		capturing_offline = "Capturando serie offline...",
		capturing_online = "Capturando serie...",
		exporting_state = "Exportando grabación...",
		exporting_state_detail = "Espera a que termine el archivo",
		waiting_title = "Esperando partida",
		waiting_detail = "La grabación empieza sola en partidas online u offline (VS Player/CPU).",
		tab_recording = "Grabación",
		tab_settings = "Ajustes",
		latest_test = "ÚLTIMA PRUEBA",
		latest_result = "ÚLTIMO RESULTADO",
		no_recordings = "Aún no hay grabaciones",
		no_recordings_hint = "Las grabaciones aparecen aquí en cuanto termina la primera partida.",
		recent_recordings = "GRABACIONES RECIENTES",
		btn_test_capture = "Probar captura (5 s)",
		tip_test_capture = "Graba 5 segundos de pantalla y audio del juego para validar la captura",
		btn_open_folder = "Abrir carpeta",
		tip_open_folder = "Abre la carpeta de salida en el gestor de archivos",
		sec_language = "IDIOMA",
		language_hint = "Idioma de la interfaz. Predeterminado: English.",
		lang_en = "English",
		lang_pt = "Português (Brasil)",
		lang_es = "Español",
		sec_recording = "GRABACIÓN",
		opt_auto = "Grabar partidas automáticamente (online y offline)",
		opt_hud = "Mostrar icono REC en el HUD durante la partida",
		tip_hud = "El indicador REC queda fijo y centrado sobre el GRD y solo aparece durante la partida",
		hint_recording = "La grabación continúa entre revanchas y termina al volver al lobby, salir de la partida o cerrar el juego.",
		sec_quality = "CALIDAD / RENDIMIENTO",
		q_low_btn = "Bajo",
		q_balanced_btn = "Equilibrado",
		q_high_btn = "Alto",
		tip_q_low = "720p, x264 superfast, CRF 20, 1 hilo - menor uso de CPU (recomendado)",
		tip_q_balanced = "720p, x264 veryfast, CRF 19, 1 hilo - mejor calidad con uso moderado de CPU",
		tip_q_high = "Resolución nativa (hasta 1080p), x264 veryfast, CRF 18, 1 hilo - mayor calidad y uso de CPU",
		tip_fps30 = "Graba a 30 fotogramas por segundo - más ligero para el PC",
		tip_fps60 = "Graba a 60 fotogramas por segundo - más fluido",
		sec_format = "FORMATO / EXPORTACIÓN",
		tip_format = "MP4 (H.264 + AAC, faststart) por compatibilidad; MKV para matroska",
		enc_copy_btn = "Copia rápida",
		enc_encode_btn = "Recodificar (más pequeño)",
		tip_encode = "Copia rápida: remuxea el video H.264 grabado y convierte el audio a AAC. Recodificar: genera H.264 más pequeño con el CRF elegido al exportar",
		crf_label = "CRF de exportación (menor = mejor)",
		hint_series_folder = "Cada serie crea su propia carpeta con el video y los replays .rep de cada partida.",
		hint_profile = "Solo audio del juego; perfil Bajo: 720p x264 superfast, 1 hilo.",
		sec_output = "CARPETA DE SALIDA",
		output_default_prefix = "Predeterminado: %s",
		btn_apply = "Aplicar",
		btn_default = "Predeterminado",
		output_effective = "Carpeta efectiva: %s",
		hint_output_1 = "Cada grabación se guarda en su propia subcarpeta dentro de ella.",
		hint_output_2 = "Déjala vacía para usar ~/Videos/UNI2-Recordings.",
		cfg_saved_note = "La configuración se guarda automáticamente en ModSettings.ini.",
		toast_saved = "Grabación guardada: %s",
		toast_partial = "Grabación parcial: %s",
		toast_replay_only = "Replay guardado (sin video): %s",
		toast_failed = "Fallo en la grabación: %s",
		toast_save_failed = "Fallo al guardar el replay: %s",
		error_save_empty = "uni2.replay.save_record devolvió una ruta vacía",
		window_summary = "Graba partidas online y offline (VS Player/CPU) automáticamente y exporta el video (MP4/MKV) con los replays .rep en carpetas separadas por serie.",
		reason_disabled = "grabación desactivada",
		reason_left_lobby = "volvió al lobby/menú",
		reason_win_demo = "fin de la serie",
		reason_switched_offline = "cambió a partida offline",
		reason_offline_end = "fin de la serie offline",
		reason_prep_cancelled = "preparación cancelada",
	},
}

local function normalize_language(value)
	local v = tostring(value or ""):lower()
	if v == "pt-br" or v == "pt" or v == "pt_br" then
		return "pt-BR"
	end
	if v == "es" or v == "es-es" or v == "es_es" then
		return "es"
	end
	return "en"
end

local function L(key, ...)
	local lang = I18N[cfg.language] or I18N.en
	local text = lang[key]
	if text == nil then
		text = I18N.en[key] or key
	end
	if select("#", ...) > 0 then
		local ok, out = pcall(string.format, text, ...)
		if ok then
			return out
		end
	end
	return text
end

-- Caminhos do add-on (o controlador nativo usa a mesma pasta via IPC)
local addon_dir = uni2.fs.addon_dir()
if addon_dir:sub(-1) ~= "\\" and addon_dir:sub(-1) ~= "/" then
	addon_dir = addon_dir .. "\\"
end
local ipc_dir = addon_dir .. "ipc"
local state_path = ipc_dir .. "\\state.json"
local host_path = ipc_dir .. "\\host.json"
uni2.fs.mkdir(ipc_dir)

local function basename(path)
	if type(path) ~= "string" then
		return ""
	end
	return path:match("([^\\/]+)$") or path
end

local function clamp(value, low, high)
	if value < low then
		return low
	end
	if value > high then
		return high
	end
	return value
end

local function fmt_time(total)
	total = math.max(0, math.floor(tonumber(total) or 0))
	local hours = math.floor(total / 3600)
	local minutes = math.floor((total % 3600) / 60)
	local seconds = total % 60
	if hours > 0 then
		return string.format("%d:%02d:%02d", hours, minutes, seconds)
	end
	return string.format("%02d:%02d", minutes, seconds)
end

local function fmt_size(bytes)
	bytes = tonumber(bytes) or 0
	if bytes <= 0 then
		return "-"
	end
	if bytes < 1024 then
		return string.format("%d B", bytes)
	end
	if bytes < 1024 * 1024 then
		return string.format("%.0f KB", bytes / 1024)
	end
	if bytes < 1024 * 1024 * 1024 then
		return string.format("%.1f MB", bytes / (1024 * 1024))
	end
	return string.format("%.2f GB", bytes / (1024 * 1024 * 1024))
end

local function trim(text)
	return (tostring(text or ""):gsub("^%s+", ""):gsub("%s+$", ""))
end

local function ellipsis(text, max_len)
	text = tostring(text or "")
	if #text <= max_len then
		return text
	end
	return text:sub(1, max_len - 3) .. "..."
end

-- Configuration persisted in ModSettings.ini ([MatchRecorder] section)
local function load_cfg()
	cfg.enabled = uni2.config.get_int(SECTION, "Enabled", 1) ~= 0
	local fmt = uni2.config.get_string(SECTION, "Format", "mp4"):lower()
	if fmt ~= "mp4" and fmt ~= "mkv" then
		fmt = "mp4"
	end
	cfg.format = fmt
	local enc = uni2.config.get_string(SECTION, "Encode", "copy"):lower()
	if enc ~= "copy" and enc ~= "encode" then
		enc = "copy"
	end
	cfg.encode = enc
	cfg.crf = clamp(uni2.config.get_int(SECTION, "Crf", 20), 14, 32)
	cfg.output_dir = uni2.config.get_string(SECTION, "OutputDir", "")
	cfg.hud = uni2.config.get_int(SECTION, "Hud", 1) ~= 0
	local quality = uni2.config.get_string(SECTION, "Quality", "leve"):lower()
	if quality ~= "leve" and quality ~= "equilibrado" and quality ~= "alto" then
		quality = "leve"
	end
	cfg.quality = quality
	cfg.fps = uni2.config.get_int(SECTION, "Fps", 60) == 30 and 30 or 60
	cfg.language = normalize_language(uni2.config.get_string(SECTION, "Language", "en"))
end

-- Estado local / IPC
local session = string.format("%d-%d", os.time(), math.floor(uni2.clock() * 1000) % 1000000)
local events = {}
local next_event_id = 1
local state_seq = 0
local state_rev = 0
local last_flush_ms = -1000000
local last_host_poll_ms = -1000000

local host = {
	data = nil,
	initialized = false,
	seen = {},
}

local cmd_seq = 0
local cmd_pending = nil
local cmd_result = nil

local job = nil
local phase = "idle" -- idle | armed | recording | ending
local online_battle_frames = 0
local offline_battle_frames = 0
local offline_out_frames = 0
local leave_since_clock = nil
local scene12_since = nil
local last_id_base = ""
local id_suffix = 0
local output_draft = cfg.output_dir
local logo_id = nil
local logo_tried = false
local logo_aspect = nil

local function host_is_fresh()
	local data = host.data
	if not data then
		return false
	end
	local updated = tonumber(data.updated_epoch) or 0
	return (os.time() - updated) <= 4
end

local function get_jobs()
	if host.data and type(host.data.jobs) == "table" then
		return host.data.jobs
	end
	return {}
end

local function find_active_entry(jobs, job_id)
	if not job_id then
		return nil
	end
	for _, entry in ipairs(jobs) do
		if type(entry) == "table" and entry.job == job_id and entry.kind ~= "test" then
			return entry
		end
	end
	return nil
end

local function flush_state()
	state_seq = state_seq + 1
	local evs = {}
	for key, value in pairs(events) do
		evs[key] = value
	end
	local active = {}
	if job then
		active = {
			job = job.id,
			phase = phase,
			offline = job.offline == true,
			match_index = job.match_index or 0,
			match_active = job.match_active == true,
			started_clock = job.start_clock or 0,
			ended_clock = job.last_ended_clock or 0,
			rep_name = job.rep_name or "",
		}
	end
	local cmd_out = {}
	if cmd_pending then
		cmd_out = { seq = cmd_pending.seq, name = cmd_pending.name, arg = cmd_pending.arg or "" }
	end
	local state = {
		proto = PROTO,
		session = session,
		seq = state_seq,
		rev = state_rev,
		time_ms = uni2.time(),
		clock = uni2.clock(),
		epoch = os.time(),
		scene = uni2.game.scene(),
		scene_frames = uni2.game.scene_frames(),
		in_match = uni2.game.in_match(),
		online = uni2.game.is_online(),
		spectating = uni2.game.is_spectating(),
		training = uni2.game.is_training(),
		phase = phase,
		job = job and job.id or "",
		active = active,
		events = evs,
		cmd = cmd_out,
		settings = {
			enabled = cfg.enabled,
			format = cfg.format,
			encode = cfg.encode,
			crf = cfg.crf,
			tail_sec = 0,
			output_dir = cfg.output_dir,
			hud = cfg.hud,
			quality = cfg.quality,
			fps = cfg.fps,
			language = cfg.language,
		},
	}
	local text = uni2.http.json_encode(state)
	if text then
		uni2.fs.write(state_path, text)
	end
	last_flush_ms = uni2.time()
end

local function emit(kind, job_id, payload)
	local id = next_event_id
	next_event_id = next_event_id + 1
	events[tostring(id)] = {
		id = id,
		type = kind,
		job = job_id or "",
		clock = uni2.clock(),
		time = os.time(),
		payload = payload or {},
	}
	local count = 0
	for _ in pairs(events) do
		count = count + 1
	end
	if count > 80 then
		local ids = {}
		for key in pairs(events) do
			ids[#ids + 1] = tonumber(key) or 0
		end
		table.sort(ids)
		for i = 1, count - 80 do
			events[tostring(ids[i])] = nil
		end
	end
	state_rev = state_rev + 1
	flush_state()
	uni2.log(string.format("[MatchRecorder] event %s job=%s phase=%s", tostring(kind), tostring(job_id), tostring(phase)))
end

local function update_setting(field, value)
	cfg[field] = value
	if field == "enabled" then
		uni2.config.set_int(SECTION, "Enabled", value and 1 or 0)
	elseif field == "hud" then
		uni2.config.set_int(SECTION, "Hud", value and 1 or 0)
	elseif field == "format" then
		uni2.config.set_string(SECTION, "Format", value)
	elseif field == "encode" then
		uni2.config.set_string(SECTION, "Encode", value)
	elseif field == "crf" then
		uni2.config.set_int(SECTION, "Crf", value)
	elseif field == "output_dir" then
		uni2.config.set_string(SECTION, "OutputDir", value)
	elseif field == "quality" then
		uni2.config.set_string(SECTION, "Quality", value)
	elseif field == "fps" then
		uni2.config.set_int(SECTION, "Fps", value)
	elseif field == "language" then
		uni2.config.set_string(SECTION, "Language", value)
	end
	state_rev = state_rev + 1
	flush_state()
end

local function send_cmd(name, arg)
	cmd_seq = cmd_seq + 1
	cmd_pending = { seq = cmd_seq, name = name, arg = arg or "" }
	cmd_result = nil
	state_rev = state_rev + 1
	flush_state()
	uni2.log(string.format("[MatchRecorder] cmd %s seq=%d", tostring(name), cmd_seq))
end

local function poll_host(now_ms, force)
	if not force and (now_ms - last_host_poll_ms) < 500 then
		return
	end
	last_host_poll_ms = now_ms
	local text = uni2.fs.read(host_path)
	if not text or #text == 0 then
		host.data = nil
		return
	end
	local ok, data = pcall(uni2.http.json_decode, text)
	if not ok or type(data) ~= "table" or data.proto ~= PROTO then
		return
	end
	host.data = data

	local dirty = false
	if data.lua_session == session then
		local ack = tonumber(data.ack_event) or 0
		for key, ev in pairs(events) do
			local id = tonumber(ev.id) or tonumber(key) or 0
			if id <= ack then
				events[key] = nil
				dirty = true
			end
		end
		local res = data.cmd_result
		if cmd_pending and type(res) == "table" and tonumber(res.seq) == cmd_pending.seq then
			local result = {
				seq = cmd_pending.seq,
				ok = res.ok == true,
				message = tostring(res.message or ""),
				at = tonumber(res.at) or os.time(),
			}
			cmd_result = result
			cmd_pending = nil
			dirty = true
			if result.ok then
				uni2.toast("info", "MATCH RECORDER", result.message)
			else
				uni2.toast("error", "MATCH RECORDER", result.message)
			end
		end
	end
	if dirty then
		state_rev = state_rev + 1
	end

	local jobs = data.jobs
	if type(jobs) == "table" then
		local first_poll = not host.initialized
		if first_poll then
			host.initialized = true
		end
		for _, entry in ipairs(jobs) do
			if type(entry) == "table" and entry.job then
				local key = string.format("%s:%s:%.3f", tostring(entry.kind or ""), tostring(entry.job), tonumber(entry.created_epoch) or 0)
				local status = tostring(entry.status or "")
				local prev = host.seen[key]
				host.seen[key] = status
				local done = status == "ok" or status == "partial" or status == "failed" or status == "replay_only"
				if done and not first_poll and prev ~= status then
					if status == "ok" then
						local name = basename(entry.folder or entry.video or entry.title or entry.job)
						uni2.toast("success", "MATCH RECORDER", L("toast_saved", name))
					elseif status == "partial" then
						uni2.toast("warn", "MATCH RECORDER", L("toast_partial", ellipsis(entry.note or entry.error or basename(entry.video or entry.job), 80)))
					elseif status == "replay_only" then
						uni2.toast("info", "MATCH RECORDER", L("toast_replay_only", ellipsis(basename(entry.rep or entry.job), 70)))
					else
						uni2.toast("error", "MATCH RECORDER", L("toast_failed", ellipsis(entry.error or entry.note or entry.job, 80)))
					end
				end
			end
		end
	end
end

local function new_job_id()
	local base
	local ok, d = pcall(os.date, "*t")
	if ok and type(d) == "table" then
		base = string.format("%04d%02d%02d-%02d%02d%02d", d.year, d.month, d.day, d.hour, d.min, d.sec)
	else
		base = string.format("job-%d", os.time())
	end
	if base == last_id_base then
		id_suffix = id_suffix + 1
	else
		last_id_base = base
		id_suffix = 0
	end
	if id_suffix > 0 then
		base = base .. "-" .. tostring(id_suffix)
	end
	return base
end

local function save_replay_for(report, job_id)
	local record = (report and report.record) or ""
	local note = "MR-" .. job_id
	local ok, saved = pcall(uni2.replay.save_record, record, note, "", "")
	if ok and type(saved) == "string" and saved ~= "" then
		return basename(saved), #record, ""
	end
	local err = ok and L("error_save_empty") or tostring(saved)
	return "", #record, err
end

local function build_report_payload(report, job_id, rep_name, rep_bytes, save_err, no_capture, match_index, offline)
	local chara = { -1, -1 }
	local chara_names = { "?", "?" }
	if type(report.chara) == "table" then
		for i = 1, 2 do
			local cid = tonumber(report.chara[i]) or -1
			chara[i] = cid
			if cid >= 0 then
				local ok, nm = pcall(uni2.game.character_name, cid)
				if ok and type(nm) == "string" and nm ~= "" then
					chara_names[i] = nm
				end
			end
		end
	end
	local steam = { "", "" }
	if type(report.steam_id) == "table" then
		steam[1] = tostring(report.steam_id[1] or "")
		steam[2] = tostring(report.steam_id[2] or "")
	end
	return {
		job = job_id,
		offline = offline == true,
		match_index = tonumber(match_index) or 1,
		ending = tostring(report.ending or ""),
		winner = tonumber(report.winner) or -1,
		local_side = tonumber(report.local_side) or 0,
		chara = chara,
		chara_name = chara_names,
		steam_id = steam,
		rep_name = rep_name or "",
		rep_bytes = tonumber(rep_bytes) or 0,
		save_error = save_err or "",
		no_capture = no_capture == true,
	}
end

local function read_battle_mode()
	if uni2.mem and uni2.mem.read_rva_i32 then
		local ok, value = pcall(uni2.mem.read_rva_i32, BATTLE_MODE_RVA)
		if ok and type(value) == "number" then
			return value
		end
	end
	return -1
end

local function is_leaving_scene(scene)
	return scene == SCENE_NETWORK or scene == SCENE_MAIN_MENU or scene == SCENE_MENU
		or scene == SCENE_REPLAY_LIST or scene == SCENE_BOOT or scene == SCENE_IN_MENUS
end

local function is_final_status(status)
	return status == "ok" or status == "partial" or status == "failed" or status == "replay_only"
end

-- Inicia uma nova sessao de gravacao (uma serie de partidas/rematches).
local function start_session(now_clock, offline, late)
	local id = new_job_id()
	job = {
		id = id,
		offline = offline == true,
		prepare_clock = now_clock,
		match_index = 0,
		match_active = false,
		reps = {},
		late = late == true,
	}
	phase = "armed"
	scene12_since = nil
	offline_out_frames = 0
	if not job.late then
		emit("prepare", id, { offline = job.offline, local_side = uni2.game.local_side() })
	end
	return job
end

-- Inicia mais uma partida dentro da sessao atual (primeira partida ou rematch).
local function begin_match(now_clock, offline, fallback)
	if not job or job.match_active then
		return
	end
	job.match_index = (job.match_index or 0) + 1
	job.match_active = true
	job.match_start_clock = now_clock
	job.start_clock = job.start_clock or now_clock
	job.last_ended_clock = nil
	phase = "recording"
	emit("started", job.id, {
		offline = offline == true or job.offline == true,
		match_index = job.match_index,
		start_clock = job.start_clock,
		fallback = fallback == true,
	})
end

local function emit_offline_ended(j, now_clock)
	if not j then
		return
	end
	local side = tonumber(uni2.game.local_side()) or 0
	local chara = { -1, -1 }
	local names = { "?", "?" }
	local cid = -1
	local okc, value = pcall(uni2.game.character, side)
	if okc and type(value) == "number" then
		cid = value
	end
	if side == 0 or side == 1 then
		chara[side + 1] = cid
		if cid >= 0 then
			local okn, nm = pcall(uni2.game.character_name, cid)
			if okn and type(nm) == "string" and nm ~= "" then
				names[side + 1] = nm
			end
		end
	end
	emit("ended", j.id, {
		job = j.id,
		offline = true,
		match_index = j.match_index or 1,
		ending = "offline",
		winner = -1,
		local_side = side,
		chara = chara,
		chara_name = names,
		steam_id = { "", "" },
		rep_name = "",
		rep_bytes = 0,
		save_error = "",
		no_capture = false,
	})
	j.match_active = false
	j.last_ended_clock = now_clock
end

-- Encerra a sessao atual: emite finish (ou abort se a partida nunca comecou).
local function finish_session(reason, now_clock)
	if not job then
		return
	end
	if job.late then
		job = nil
		phase = "idle"
		return
	end
	if phase == "armed" then
		local id = job.id
		emit("abort", id, { reason = reason or "prep_cancelled" })
		job = nil
		phase = "idle"
		return
	end
	if phase == "recording" then
		if job.offline and job.match_active then
			emit_offline_ended(job, now_clock)
		end
		job.match_active = false
		job.finish_clock = now_clock
		job.finish_reason = reason or ""
		emit("finish", job.id, {
			reason = reason or "",
			match_index = job.match_index or 0,
		})
		phase = "ending"
	end
end

local function on_game_started()
	if not cfg.enabled then
		return
	end
	local c = uni2.clock()
	if not job or phase == "idle" or phase == "ending" then
		if job and phase == "ending" and not job.late and job.finish_clock and (c - job.finish_clock) < 0.3 then
			return
		end
		start_session(c, false, false)
		begin_match(c, false, false)
		return
	end
	if job.offline then
		return
	end
	if not job.match_active then
		begin_match(c, false, false)
	end
end

local function on_game_ended(report)
	local c = uni2.clock()
	if not cfg.enabled then
		if job and phase == "recording" then
			finish_session("disabled", c)
		end
		return
	end

	if not job or (phase ~= "recording" and phase ~= "armed") then
		-- Evento tardio de uma sessao ja encerrada: ainda tenta anexar o replay.
		if job and phase == "ending" and not job.late and job.finish_clock and (c - job.finish_clock) <= 5.0 then
			local rep_name, rep_bytes, save_err = save_replay_for(report, job.id)
			if save_err ~= "" then
				uni2.toast("error", "MATCH RECORDER", L("toast_save_failed", ellipsis(save_err, 70)))
			end
			emit("ended", job.id, build_report_payload(report, job.id, rep_name, rep_bytes, save_err, false, job.match_index or 1, false))
			return
		end
		if job and job.late and phase == "ending" then
			return
		end
		-- Add-on carregado no meio da partida: salva o replay mesmo sem captura.
		local id = new_job_id()
		local j = {
			id = id,
			offline = false,
			prepare_clock = c,
			match_index = 1,
			match_active = false,
			reps = {},
			late = true,
		}
		local rep_name, rep_bytes, save_err = save_replay_for(report, id)
		j.rep_name = rep_name
		j.finish_clock = c
		job = j
		phase = "ending"
		if save_err ~= "" then
			uni2.toast("error", "MATCH RECORDER", L("toast_save_failed", ellipsis(save_err, 70)))
		end
		emit("ended", id, build_report_payload(report, id, rep_name, rep_bytes, save_err, true, 1, false))
		return
	end

	if job.offline then
		return
	end
	if not job.match_active then
		if job.last_ended_clock and (c - job.last_ended_clock) < 1.0 then
			return
		end
		-- Evento started perdido: garante a partida aberta antes do ended.
		begin_match(c, false, true)
	end
	local rep_name, rep_bytes, save_err = save_replay_for(report, job.id)
	job.rep_name = rep_name
	if rep_name ~= "" then
		job.reps[#job.reps + 1] = rep_name
	end
	if save_err ~= "" then
		uni2.toast("error", "MATCH RECORDER", L("toast_save_failed", ellipsis(save_err, 70)))
	end
	emit("ended", job.id, build_report_payload(report, job.id, rep_name, rep_bytes, save_err, false, job.match_index or 1, false))
	job.match_active = false
	job.last_ended_clock = c
end

-- ----------------------------- UI -----------------------------

local function get_logo()
	if logo_tried then
		return logo_id
	end
	logo_tried = true
	if uni2.image and uni2.image.load then
		local ok, id = pcall(uni2.image.load, addon_dir .. "ui\\logo.png", 128)
		if ok and type(id) == "number" and id >= 0 then
			logo_id = id
		end
	end
	return logo_id
end

local function status_pill()
	if not cfg.enabled then
		return L("pill_paused"), kPillIdle
	end
	if not host_is_fresh() then
		return L("pill_offline"), kPillIdle
	end
	if phase == "recording" or phase == "armed" then
		return L("pill_recording"), kPillRec
	end
	if phase == "ending" then
		return L("pill_exporting"), kPillWarn
	end
	local data = host.data
	if data then
		local st = tostring(data.state or "")
		if st == "capturing" or st == "ending" then
			return L("pill_recording"), kPillRec
		elseif st == "encoding" then
			return L("pill_exporting"), kPillWarn
		elseif st == "test" then
			return L("pill_testing"), kPillWarn
		end
	end
	return L("pill_ready"), kPillIdle
end

local function draw_header(ui)
	local width = ui.avail_width()
	local height = ui.scaled(48.0)
	local x, y = ui.reserve(height)
	local x2 = x + width
	local y2 = y + height

	ui.draw_rect_filled_multi(x, y, x2, y2, kAccent, kAccentDark)
	local pad = ui.scaled(12.0)
	local title_x = x + pad
	local logo = get_logo()
	if logo then
		local size = ui.scaled(34.0)
		local width = size
		if not logo_aspect and uni2.image and uni2.image.size then
			local ok, iw, ih = pcall(uni2.image.size, logo)
			if ok and type(iw) == "number" and type(ih) == "number" and ih > 0 then
				logo_aspect = iw / ih
			end
		end
		if logo_aspect then
			width = size * logo_aspect
		end
		local ly = y + (height - size) * 0.5
		if ui.draw_image(logo, x + pad, ly, x + pad + width, ly + size) then
			title_x = x + pad + width + ui.scaled(8.0)
		end
	end

	local tw, th = ui.calc_text_size("MATCH RECORDER", 1.35)
	local title_y = y + (height - th) * 0.5
	ui.draw_text(title_x, title_y, kText, "MATCH RECORDER", 1.35)
	local vlabel = "v" .. VERSION
	local _, vh = ui.calc_text_size(vlabel, 0.85)
	ui.draw_text(title_x + tw + ui.scaled(8.0), title_y + th - vh, kText, vlabel, 0.85)

	local pill, pill_bg = status_pill()
	local pw, ph = ui.calc_text_size(pill, 1.0)
	local px = ui.scaled(9.0)
	local py = ui.scaled(4.0)
	local rx2 = x2 - ui.scaled(12.0)
	local rx1 = rx2 - pw - px * 2.0
	local mid = y + height * 0.5
	local ry1 = mid - ph * 0.5 - py
	local ry2 = mid + ph * 0.5 + py
	ui.draw_rect_filled(rx1, ry1, rx2, ry2, pill_bg, ui.scaled(8.0))
	ui.draw_text_centered((rx1 + rx2) * 0.5, mid - ph * 0.5, kText, pill, 1.0)
end

local function draw_steps(ui, step, finished)
	local labels = { L("step_waiting"), L("step_armed"), L("step_recording"), L("step_exporting"), L("step_saved") }
	ui.dummy(0.0, ui.scaled(2.0))
	local width = ui.avail_width()
	local x, y = ui.reserve(ui.scaled(52.0))
	local radius = ui.scaled(7.0)
	local pad = ui.scaled(20.0)
	local span = (width - pad * 2.0) / 4.0
	local cy = y + radius + ui.scaled(3.0)
	local line_w = ui.scaled(2.0)

	for i = 0, 3 do
		local done = i < step or (finished and i == step)
		ui.draw_line(x + pad + span * i, cy, x + pad + span * (i + 1), cy, done and kDone or kIdle, line_w)
	end

	for i = 0, 4 do
		local cx = x + pad + span * i
		local done = i < step or (finished and i == step)
		if done then
			ui.draw_circle_filled(cx, cy, radius, kDone)
			ui.draw_line(cx - radius * 0.45, cy + radius * 0.02, cx - radius * 0.10, cy + radius * 0.38, kText, line_w)
			ui.draw_line(cx - radius * 0.10, cy + radius * 0.38, cx + radius * 0.50, cy - radius * 0.35, kText, line_w)
		elseif i > step then
			ui.draw_circle(cx, cy, radius, kIdle, line_w)
		else
			local pulse = 0.5 + 0.5 * math.sin(uni2.clock() * 4.0)
			ui.draw_circle_filled(cx, cy, radius + ui.scaled(3.0) * pulse, kGlow)
			ui.draw_circle_filled(cx, cy, radius, kAccent)
		end
		ui.draw_text_centered(cx, cy + radius + ui.scaled(5.0), (done or i <= step) and kText or kMuted, labels[i + 1], 0.8)
	end
end

local function choice_button(ui, label, selected, width)
	if selected then
		ui.push_button_color(kAccent)
	end
	local pressed = ui.button(label, width, 0)
	if selected then
		ui.pop_style_color(1)
	end
	return pressed
end

local function quality_label()
	if cfg.quality == "alto" then
		return L("quality_high")
	elseif cfg.quality == "equilibrado" then
		return L("quality_balanced")
	end
	return L("quality_low")
end

local function format_summary()
	local fmt = cfg.format == "mkv" and "MKV" or "MP4"
	local enc = cfg.encode == "encode" and ("CRF " .. tostring(cfg.crf)) or L("enc_quick_copy")
	return string.format("%s · %dfps · %s · %s", quality_label(), cfg.fps, fmt, enc)
end

local function job_status_text(entry)
	local status = tostring(entry.status or "")
	if status == "recording" then
		return L("status_recording")
	elseif status == "ending" then
		return L("status_finalizing")
	elseif status == "finalizing" or status == "encoding" then
		return L("status_exporting")
	elseif status == "ok" then
		if entry.kind == "test" then
			return L("status_test_done")
		end
		if entry.offline then
			local n = tonumber(entry.matches) or 0
			return n > 1 and L("status_offline_saved_n", n) or L("status_offline_saved")
		end
		local reps = tonumber(entry.rep_count) or 0
		return reps > 1 and L("status_online_saved_n", reps) or L("status_online_saved")
	elseif status == "partial" then
		return L("status_partial")
	elseif status == "replay_only" then
		return L("status_replay_only")
	elseif status == "failed" then
		return L("status_failed")
	end
	return status
end

local function draw_latest_card(ui, entry)
	local status = tostring(entry.status or "")
	local title = tostring(entry.title or "")
	if title == "" then
		title = basename(entry.video or entry.rep or entry.job or "")
	end
	if entry.kind == "test" and (title == "" or title == entry.job) then
		title = L("capture_test_title")
	end
	ui.text(ellipsis(title, 62))
	if status == "ok" then
		ui.text_good(job_status_text(entry))
	elseif status == "failed" or status == "partial" or status == "replay_only" then
		ui.text_warn(job_status_text(entry))
	elseif status == "recording" then
		ui.text(L("status_recording"))
	else
		ui.text_muted(job_status_text(entry))
	end
	local extra = ""
	if type(entry.error) == "string" and entry.error ~= "" then
		extra = entry.error
	elseif type(entry.note) == "string" and entry.note ~= "" then
		extra = entry.note
	end
	if extra ~= "" then
		ui.text_muted(ellipsis(extra, 120))
	end
	local info = {}
	if (tonumber(entry.matches) or 0) > 1 then
		info[#info + 1] = L("matches_n", tonumber(entry.matches))
	end
	if (tonumber(entry.rep_count) or 0) > 1 then
		info[#info + 1] = L("replays_n", tonumber(entry.rep_count))
	end
	if (tonumber(entry.duration) or 0) > 0 then
		info[#info + 1] = fmt_time(entry.duration)
	end
	if (tonumber(entry.size) or 0) > 0 then
		info[#info + 1] = fmt_size(entry.size)
	end
	if entry.format and entry.format ~= "" then
		info[#info + 1] = tostring(entry.format):upper() .. ((entry.encode == "encode") and (" CRF " .. tostring(entry.crf or cfg.crf)) or (" " .. L("copy_short")))
	end
	if #info > 0 then
		ui.text_muted(table.concat(info, " · "))
	end
	if entry.folder and entry.folder ~= "" then
		ui.text_muted(L("folder_label") .. ellipsis(basename(entry.folder), 56))
	end
	if entry.video and entry.video ~= "" then
		ui.text_muted(L("video_label") .. ellipsis(basename(entry.video), 56))
	end
	if (tonumber(entry.rep_count) or 0) > 1 and type(entry.reps) == "table" then
		for i, rep in ipairs(entry.reps) do
			if i > 4 then
				ui.text_muted(L("more_replays", tostring(#entry.reps - 4)))
				break
			end
			local rname = type(rep) == "table" and basename(rep.name or rep.path or rep.rep_name or "") or ""
			if rname ~= "" then
				ui.text_muted(L("replay_n", i, ellipsis(rname, 50)))
			end
		end
	elseif entry.rep and entry.rep ~= "" then
		ui.text_muted(L("replay_label") .. ellipsis(basename(entry.rep), 56))
	end
	if (entry.folder and entry.folder ~= "") or (entry.video and entry.video ~= "") or (entry.rep and entry.rep ~= "") then
		local first_button = true
		if entry.folder and entry.folder ~= "" then
			if ui.small_button(L("btn_copy_folder")) then
				ui.set_clipboard(entry.folder)
				uni2.toast("info", "MATCH RECORDER", L("toast_folder_copied"))
			end
			if ui.is_item_hovered() then
				ui.set_tooltip(entry.folder)
			end
			first_button = false
		end
		if entry.video and entry.video ~= "" then
			if not first_button then
				ui.same_line()
			end
			if ui.small_button(L("btn_copy_video")) then
				ui.set_clipboard(entry.video)
				uni2.toast("info", "MATCH RECORDER", L("toast_video_copied"))
			end
			if ui.is_item_hovered() then
				ui.set_tooltip(entry.video)
			end
			first_button = false
		end
		if entry.rep and entry.rep ~= "" then
			if not first_button then
				ui.same_line()
			end
			if ui.small_button(L("btn_copy_replay")) then
				ui.set_clipboard(entry.rep)
				uni2.toast("info", "MATCH RECORDER", L("toast_replay_copied"))
			end
			if ui.is_item_hovered() then
				ui.set_tooltip(entry.rep)
			end
		end
	end
end

local function draw_status_card(ui)
	local opened = ui.begin_child_card("##mr_status", kCard, kCardEdge, 8.0)
	if not opened then
		ui.end_child_card()
		return
	end
	local fresh = host_is_fresh()
	local data = host.data
	local jobs = get_jobs()
	local active_entry = job and find_active_entry(jobs, job.id) or nil
	local main_text = ""
	local main_kind = "normal"
	local detail = ""

	if not cfg.enabled then
		main_text = L("disabled_title")
		main_kind = "warn"
		detail = L("disabled_detail")
	elseif not fresh then
		main_text = L("host_offline_title")
		main_kind = "warn"
		detail = L("host_offline_detail")
	elseif phase == "armed" and job then
		main_text = job.offline and L("preparing_offline") or L("preparing_online")
		detail = L("preparing_detail", job.id)
	elseif phase == "recording" and job then
		local elapsed = job.start_clock and math.max(0, math.floor(uni2.clock() - job.start_clock)) or 0
		if job.match_active then
			local n = tonumber(job.match_index) or 1
			if job.offline then
				main_text = L("recording_offline", fmt_time(elapsed))
				detail = L("match_detail_offline", n, job.id, format_summary())
			else
				main_text = L("recording_online", fmt_time(elapsed))
				detail = L("match_detail", n, job.id, format_summary())
			end
			main_kind = "rec"
		else
			main_kind = "rec"
			main_text = L("series_waiting")
			detail = L("series_detail", tonumber(job.match_index) or 0, fmt_time(elapsed), format_summary())
		end
	elseif phase == "ending" and job then
		local st = active_entry and tostring(active_entry.status or "") or "ending"
		if st == "ok" then
			main_text = L("saved_title")
			main_kind = "good"
		elseif st == "partial" or st == "failed" then
			main_text = st == "partial" and L("partial_title") or L("export_failed_title")
			main_kind = "warn"
			detail = ellipsis(active_entry.note or active_entry.error or "", 120)
		elseif st == "finalizing" or st == "encoding" then
			main_text = L("exporting_series")
			detail = L("job_label", job.id) .. " · " .. format_summary()
		else
			main_text = L("series_ending")
			detail = L("job_label", job.id) .. ((job.finish_reason and job.finish_reason ~= "") and (" · " .. L("reason_" .. tostring(job.finish_reason))) or "")
		end
	else
		local st = data and tostring(data.state or "") or ""
		if st == "test" then
			main_text = L("test_running")
			detail = L("test_running_detail")
		elseif st == "capturing" then
			main_text = data.active_offline and L("capturing_offline") or L("capturing_online")
			main_kind = "rec"
			detail = tostring(data.detail or "")
		elseif st == "encoding" then
			main_text = L("exporting_state")
			detail = L("exporting_state_detail")
		else
			main_text = L("waiting_title")
			detail = L("waiting_detail")
		end
	end

	if main_kind == "good" then
		ui.text_good(main_text)
	elseif main_kind == "warn" then
		ui.text_warn(main_text)
	elseif main_kind == "rec" then
		ui.text(main_text)
	else
		ui.text(main_text)
	end
	if detail ~= "" then
		ui.text_muted(detail)
	end
	if cmd_result and (os.time() - (tonumber(cmd_result.at) or 0)) <= 12 then
		if cmd_result.ok then
			ui.text_good(cmd_result.message)
		else
			ui.text_warn(cmd_result.message)
		end
	end
	ui.end_child_card()
end

local function draw_recording_tab(ui)
	local jobs = get_jobs()
	local active_entry = job and find_active_entry(jobs, job.id) or nil

	local step, finished = 0, false
	if job then
		if phase == "armed" then
			step, finished = 1, false
		elseif phase == "recording" then
			step, finished = 2, false
		elseif phase == "ending" then
			local st = active_entry and tostring(active_entry.status or "") or ""
			if st == "ok" then
				step, finished = 4, true
			elseif st == "failed" or st == "partial" then
				step, finished = 4, true
			elseif st == "finalizing" or st == "encoding" then
				step, finished = 3, false
			else
				step, finished = 2, false
			end
		end
	else
		local latest = jobs[1]
		if latest and latest.kind == "test" then
			latest = nil
		end
		if latest and latest.status == "ok" and (os.time() - (tonumber(latest.finished_epoch) or 0)) <= 6 then
			step, finished = 4, true
		end
	end

	draw_status_card(ui)

	ui.dummy(0.0, ui.scaled(6.0))
	if ui.begin_child_card("##mr_steps", kCard, kCardEdge, 8.0) then
		draw_steps(ui, step, finished)
	end
	ui.end_child_card()

	ui.dummy(0.0, ui.scaled(6.0))
	if ui.begin_child_card("##mr_latest", kCard, kCardEdge, 8.0) then
		local latest = jobs[1]
		if latest then
			ui.text_muted(latest.kind == "test" and L("latest_test") or L("latest_result"))
			draw_latest_card(ui, latest)
		else
			ui.text_muted(L("no_recordings"))
			ui.text(L("no_recordings_hint"))
		end
	end
	ui.end_child_card()

	if #jobs > 1 then
		ui.dummy(0.0, ui.scaled(6.0))
		if ui.begin_child_card("##mr_recent", kCard, kCardEdge, 8.0) then
			ui.text_muted(L("recent_recordings"))
			local limit = math.min(#jobs, 6)
			for i = 2, limit do
				local entry = jobs[i]
				if type(entry) == "table" then
					local tag = tostring(entry.status or "") == "ok" and "[OK]" or "[" .. string.upper(tostring(entry.status or "?")) .. "]"
					local name = basename(entry.folder or entry.video or entry.rep or entry.title or entry.job or "")
					ui.text_muted(string.format("%s %s · %s · %s", tag, ellipsis(name, 40), fmt_time(entry.duration), fmt_size(entry.size)))
				end
			end
		end
		ui.end_child_card()
	end

	ui.dummy(0.0, ui.scaled(6.0))
	local fresh = host_is_fresh()
	local data = host.data
	local busy = fresh and data and (data.state == "capturing" or data.state == "ending" or data.state == "test")
	ui.begin_disabled((not fresh) or (busy == true))
	if ui.button(L("btn_test_capture"), ui.scaled(170.0), 0.0) then
		send_cmd("test")
	end
	ui.end_disabled()
	if ui.is_item_hovered() then
		ui.set_tooltip(L("tip_test_capture"))
	end
	ui.same_line()
	ui.begin_disabled(not fresh)
	if ui.button(L("btn_open_folder"), ui.scaled(120.0), 0.0) then
		send_cmd("open_folder")
	end
	ui.end_disabled()
	if ui.is_item_hovered() then
		ui.set_tooltip(L("tip_open_folder"))
	end
end

local function draw_settings_tab(ui)
	-- Language
	if ui.begin_child_card("##mr_set_lang", kCard, kCardEdge, 8.0) then
		ui.text_muted(L("sec_language"))
		if choice_button(ui, L("lang_en"), cfg.language == "en", ui.scaled(92.0)) then
			update_setting("language", "en")
		end
		ui.same_line()
		if choice_button(ui, L("lang_pt"), cfg.language == "pt-BR", ui.scaled(150.0)) then
			update_setting("language", "pt-BR")
		end
		ui.same_line()
		if choice_button(ui, L("lang_es"), cfg.language == "es", ui.scaled(110.0)) then
			update_setting("language", "es")
		end
		ui.text_muted(L("language_hint"))
	end
	ui.end_child_card()

	-- Recording
	ui.dummy(0.0, ui.scaled(6.0))
	if ui.begin_child_card("##mr_set_rec", kCard, kCardEdge, 8.0) then
		ui.text_muted(L("sec_recording"))
		local changed, value = ui.checkbox(L("opt_auto"), cfg.enabled)
		if changed then
			update_setting("enabled", value)
		end
		changed, value = ui.checkbox(L("opt_hud"), cfg.hud)
		if changed then
			update_setting("hud", value)
		end
		if ui.is_item_hovered() then
			ui.set_tooltip(L("tip_hud"))
		end
		ui.text_muted(L("hint_recording"))
	end
	ui.end_child_card()

	-- Video
	ui.dummy(0.0, ui.scaled(6.0))
	if ui.begin_child_card("##mr_set_video", kCard, kCardEdge, 8.0) then
		ui.text_muted(L("sec_quality"))
		if choice_button(ui, L("q_low_btn"), cfg.quality == "leve", ui.scaled(72.0)) then
			update_setting("quality", "leve")
		end
		if ui.is_item_hovered() then
			ui.set_tooltip(L("tip_q_low"))
		end
		ui.same_line()
		if choice_button(ui, L("q_balanced_btn"), cfg.quality == "equilibrado", ui.scaled(118.0)) then
			update_setting("quality", "equilibrado")
		end
		if ui.is_item_hovered() then
			ui.set_tooltip(L("tip_q_balanced"))
		end
		ui.same_line()
		if choice_button(ui, L("q_high_btn"), cfg.quality == "alto", ui.scaled(72.0)) then
			update_setting("quality", "alto")
		end
		if ui.is_item_hovered() then
			ui.set_tooltip(L("tip_q_high"))
		end

		ui.dummy(0.0, ui.scaled(2.0))
		if choice_button(ui, "30 fps", cfg.fps == 30, ui.scaled(90.0)) then
			update_setting("fps", 30)
		end
		if ui.is_item_hovered() then
			ui.set_tooltip(L("tip_fps30"))
		end
		ui.same_line()
		if choice_button(ui, "60 fps", cfg.fps == 60, ui.scaled(90.0)) then
			update_setting("fps", 60)
		end
		if ui.is_item_hovered() then
			ui.set_tooltip(L("tip_fps60"))
		end

		ui.dummy(0.0, ui.scaled(2.0))
		ui.text_muted(L("sec_format"))
		if choice_button(ui, "MP4", cfg.format == "mp4", ui.scaled(86.0)) then
			update_setting("format", "mp4")
		end
		ui.same_line()
		if choice_button(ui, "MKV", cfg.format == "mkv", ui.scaled(86.0)) then
			update_setting("format", "mkv")
		end
		if ui.is_item_hovered() then
			ui.set_tooltip(L("tip_format"))
		end

		ui.dummy(0.0, ui.scaled(2.0))
		if choice_button(ui, L("enc_copy_btn"), cfg.encode == "copy", ui.scaled(120.0)) then
			update_setting("encode", "copy")
		end
		ui.same_line()
		if choice_button(ui, L("enc_encode_btn"), cfg.encode == "encode", ui.scaled(150.0)) then
			update_setting("encode", "encode")
		end
		if ui.is_item_hovered() then
			ui.set_tooltip(L("tip_encode"))
		end
		if cfg.encode == "encode" then
			ui.set_next_item_width(ui.scaled(220.0))
			local changed, value = ui.slider_int(L("crf_label"), cfg.crf, 14, 32, "%d")
			if changed then
				update_setting("crf", value)
			end
		end

		ui.text_muted(L("hint_series_folder"))
		ui.text_muted(L("hint_profile"))
	end
	ui.end_child_card()

	-- Saida
	ui.dummy(0.0, ui.scaled(6.0))
	if ui.begin_child_card("##mr_set_output", kCard, kCardEdge, 8.0) then
		ui.text_muted(L("sec_output"))
		local resolved = host.data and tostring(host.data.output_dir or "") or ""
		if resolved == "" then
			resolved = "~/Videos/UNI2-Recordings"
		end
		local hint = L("output_default_prefix", resolved)
		local changed, value = ui.input_text("##mr_outdir", hint, output_draft)
		if changed then
			output_draft = value
		end
		if ui.button(L("btn_apply"), ui.scaled(90.0), 0.0) then
			update_setting("output_dir", trim(output_draft))
		end
		ui.same_line()
		if ui.button(L("btn_default"), ui.scaled(90.0), 0.0) then
			output_draft = ""
			update_setting("output_dir", "")
		end
		ui.text_muted(L("output_effective", resolved))
		ui.text_muted(L("hint_output_1"))
		ui.text_muted(L("hint_output_2"))
	end
	ui.end_child_card()

	ui.dummy(0.0, ui.scaled(4.0))
	ui.text_muted(L("cfg_saved_note"))
end

local function draw_window()
	local ui = uni2.ui
	draw_header(ui)
	ui.dummy(0.0, ui.scaled(6.0))
	if ui.begin_tab_bar("##mr_tabs") then
		if ui.begin_tab_item(L("tab_recording"), false) then
			draw_recording_tab(ui)
			ui.end_tab_item()
		end
		if ui.begin_tab_item(L("tab_settings"), false) then
			draw_settings_tab(ui)
			ui.end_tab_item()
		end
		ui.end_tab_bar()
	end
end

-- ----------------------- Registro / eventos -----------------------

load_cfg()
output_draft = cfg.output_dir

uni2.ui.register_window("match_recorder", "Match Recorder", {
	summary = L("window_summary"),
	width = 460,
	height = 560,
	min_width = 400,
	min_height = 420,
	max_width = 620,
	max_height = 780,
	open = false,
}, draw_window)

uni2.on("frame", function()
	local now_ms = uni2.time()
	local now_clock = uni2.clock()
	poll_host(now_ms, false)

	local scene = uni2.game.scene()
	local scene_frames = uni2.game.scene_frames()
	local online = uni2.game.is_online()
	local spectating = uni2.game.is_spectating()
	local training = uni2.game.is_training()
	local in_match = uni2.game.in_match()

	-- Sessao finalizada: aguarda o controlador concluir a exportacao e volta a ficar ociosa.
	if job and phase == "ending" then
		local entry = find_active_entry(get_jobs(), job.id)
		local settled = entry and is_final_status(tostring(entry.status or ""))
		local since = now_clock - (job.finish_clock or now_clock)
		if (settled and since >= 1.0) or since > 90.0 or (job.late and since >= 10.0) then
			job = nil
			phase = "idle"
			leave_since_clock = nil
		end
	end

	if not cfg.enabled and job and (phase == "recording" or phase == "armed") then
		finish_session("disabled", now_clock)
	end

	-- Volta ao lobby/menu/rede encerra a sessao (inclusive entre rematches).
	local leaving = is_leaving_scene(scene)
	if job and (phase == "recording" or phase == "armed") and leaving then
		if not leave_since_clock then
			leave_since_clock = now_clock
		elseif (now_clock - leave_since_clock) >= 0.3 then
			finish_session("left_lobby", now_clock)
			leave_since_clock = nil
		end
	else
		leave_since_clock = nil
	end

	-- WinDemo (tela de vitoria/demo online): se persistir sem voltar ao lobby, encerra.
	if scene == SCENE_WIN_DEMO then
		if not scene12_since then
			scene12_since = now_clock
		end
	else
		scene12_since = nil
	end
	if job and phase == "recording" and scene12_since and (now_clock - scene12_since) >= kWinDemoTimeout then
		finish_session("win_demo", now_clock)
		scene12_since = nil
	end

	-- Online: cena 15 (sala de batalha/pre-batalha) prepara uma nova sessao.
	local ready_scene15 = scene == SCENE_ROOM_BATTLE_START and online and not spectating and not training and scene_frames >= 2
	if cfg.enabled and ready_scene15 then
		if not job or phase == "idle" then
			start_session(now_clock, false, false)
		elseif phase == "ending" and job.finish_clock and (now_clock - job.finish_clock) >= 0.3 then
			start_session(now_clock, false, false)
		end
	end

	-- Online: fallback se os eventos do host (prepare/started) foram perdidos.
	if cfg.enabled and online and not spectating and not training and scene == SCENE_BATTLE and in_match then
		online_battle_frames = online_battle_frames + 1
		if online_battle_frames >= 8 then
			if not job or phase == "idle" then
				start_session(now_clock, false, false)
				begin_match(now_clock, false, true)
			elseif phase == "armed" and not job.offline then
				begin_match(now_clock, false, true)
			elseif phase == "recording" and not job.offline and not job.match_active then
				begin_match(now_clock, false, true)
			end
			online_battle_frames = 0
		end
	else
		online_battle_frames = 0
	end

	-- Offline (VS Player / VS CPU / Versus): detectado por polling, sem eventos do host.
	local battle_mode = read_battle_mode()
	local offline_battle = scene == SCENE_BATTLE and in_match and (not online) and (not spectating)
		and (not training) and battle_mode ~= 1
	if offline_battle then
		offline_battle_frames = offline_battle_frames + 1
		offline_out_frames = 0
	else
		offline_battle_frames = 0
		if job and job.offline and phase == "recording" and job.match_active then
			offline_out_frames = offline_out_frames + 1
		else
			offline_out_frames = 0
		end
	end

	if cfg.enabled and offline_battle and offline_battle_frames >= 8 then
		if not job or phase == "idle" or phase == "ending" then
			start_session(now_clock, true, false)
			begin_match(now_clock, true, false)
		elseif phase == "armed" and job.offline then
			begin_match(now_clock, true, false)
		elseif phase == "recording" and not job.offline then
			finish_session("switched_offline", now_clock)
		elseif phase == "recording" and job.offline and not job.match_active then
			begin_match(now_clock, true, false)
		end
	end

	-- Fim de partida offline (saiu da batalha): sintetiza ended e mantem a sessao p/ rematch.
	if job and job.offline and phase == "recording" and job.match_active and not offline_battle and offline_out_frames >= 12 then
		emit_offline_ended(job, now_clock)
		offline_out_frames = 0
	end

	-- Serie offline sem rematch dentro da janela de graca.
	if job and job.offline and phase == "recording" and not job.match_active and job.last_ended_clock then
		if (now_clock - job.last_ended_clock) >= kOfflineRematchGrace then
			finish_session("offline_end", now_clock)
		end
	end

	-- Sessao armada que nunca virou batalha.
	if job and phase == "armed" then
		local age = now_clock - (job.prepare_clock or now_clock)
		if age > 35.0 or (age > 1.5 and leaving) then
			finish_session("prep_cancelled", now_clock)
		end
	end

	if (now_ms - last_flush_ms) >= 1000 then
		flush_state()
	end
end)

uni2.on("game_started", function()
	on_game_started()
end)

uni2.on("game_ended", function(report)
	if type(report) ~= "table" then
		return
	end
	on_game_ended(report)
end)

uni2.on("hud", function()
	if not cfg.enabled or not cfg.hud then
		return
	end
	if not job or not job.start_clock or phase ~= "recording" or not job.match_active then
		return
	end
	if not uni2.game.in_match() then
		return
	end

	local elapsed = math.max(0, math.floor(uni2.clock() - job.start_clock))
	-- Selo fixo centralizado acima do GRD (base y=634; popups do GRD em y~651.6).
	local w, h = 164, 28
	local x, y = 558, 606
	local pulse = (math.floor(uni2.clock() * 2.0) % 2) == 0
	uni2.draw.fill(x + 1, y + 1, w, h, 0x66000000, 946)
	uni2.draw.fill(x, y, w, h, 0xDD0B1210, 947)
	uni2.draw.fill(x, y, 3, h, 0xFFEF4444, 948)
	uni2.draw.fill(x + 11, y + 9, 10, 10, pulse and 0xFFEF4444 or 0x88EF4444, 949)
	uni2.draw.text(0, x + 29, y + 5, "REC  " .. fmt_time(elapsed), 0xFFFFFFFF, 950, nil, 100)
end)

uni2.on("shutdown", function()
	if job then
		emit("shutdown", job.id, {})
	else
		emit("shutdown", "", {})
	end
end)

poll_host(uni2.time(), true)
flush_state()
uni2.log(string.format("[MatchRecorder] v%s carregado (session=%s)", VERSION, session))
