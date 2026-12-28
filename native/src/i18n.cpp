// Generated message catalog for the Match Recorder native controller.
// Languages: en (default), pt-BR, es. Keep keys stable; they are internal only.
#include "i18n.h"

#include <atomic>
#include <cctype>
#include <cstdarg>
#include <cstdio>
#include <cstring>

namespace mr
{
namespace
{
enum LangIndex { kLangEn = 0, kLangPtBr = 1, kLangEs = 2 };
std::atomic<int> g_lang{kLangEn};

struct Entry
{
	const char* key;
	const char* en;
	const char* pt;
	const char* es;
};

const Entry kCatalog[] = {
	{ "start.failed_capture", "failed to start capture", "falha ao iniciar captura", "fallo al iniciar la captura" },
	{ "start.failed_capture_msg", "Failed to start capture: %s", "Falha ao iniciar captura: %s", "Fallo al iniciar la captura: %s" },
	{ "note.no_audio", "no audio: %s", "sem áudio: %s", "sin audio: %s" },
	{ "note.audio_default_device", "audio from default device (not isolated per process)", "áudio do dispositivo padrão (não isolado por processo)", "audio del dispositivo predeterminado (no aislado por proceso)" },
	{ "note.audio_desktop", "audio from desktop (failed to isolate game audio)", "áudio da área de trabalho (falha ao isolar o áudio do jogo)", "audio del escritorio (no se pudo aislar el audio del juego)" },
	{ "note.replay_attached_later", "replay attached later", "replay anexado posteriormente", "replay adjuntado posteriormente" },
	{ "note.replay_only_saved", "saved without video (controller offline or add-on loaded mid-match)", "salvo sem vídeo (controlador offline ou add-on carregado no meio da partida)", "guardado sin video (controlador offline o add-on cargado a mitad de partida)" },
	{ "err.copy_replay_code", "failed to copy replay: error %lu", "falha ao copiar replay: erro %lu", "fallo al copiar replay: error %lu" },
	{ "err.replay_not_found", "replay not found in UNI2-IM/Replays", "replay não encontrado em UNI2-IM/Replays", "replay no encontrado en UNI2-IM/Replays" },
	{ "err.replay_not_found_detail", "replay not found in UNI2-IM/Replays (%s)", "replay não encontrado em UNI2-IM/Replays (%s)", "replay no encontrado en UNI2-IM/Replays (%s)" },
	{ "err.replay_not_saved", "replay was not saved by the add-on", "replay não foi salvo pelo add-on", "el add-on no guardó el replay" },
	{ "err.replay_not_saved_detail", "replay was not saved by the add-on: %s", "replay não foi salvo pelo add-on: %s", "el add-on no guardó el replay: %s" },
	{ "note.save_replay_failed", "failed to save replay: %s", "falha ao salvar replay: %s", "fallo al guardar el replay: %s" },
	{ "cmd.recording_busy", "A recording is already in progress", "Já existe uma gravação em andamento", "Ya hay una grabación en curso" },
	{ "test.title", "Capture test", "Teste de captura", "Prueba de captura" },
	{ "err.test_failed", "Capture test failed: %s", "Falha no teste de captura: %s", "Fallo en la prueba de captura: %s" },
	{ "cmd.test_started", "Capture test started (%d s)", "Teste de captura iniciado (%d s)", "Prueba de captura iniciada (%d s)" },
	{ "cmd.folder_opened", "Folder opened: %s", "Pasta aberta: %s", "Carpeta abierta: %s" },
	{ "cmd.folder_open_failed", "Failed to open folder", "Falha ao abrir a pasta", "No se pudo abrir la carpeta" },
	{ "cmd.unknown", "Unknown command: %s", "Comando desconhecido: %s", "Comando desconocido: %s" },
	{ "note.lua_restarted", "Lua session restarted during recording", "sessão Lua reiniciada durante a gravação", "sesión Lua reiniciada durante la grabación" },
	{ "err.internal_event", "internal error processing add-on event", "erro interno ao processar evento do add-on", "error interno al procesar el evento del add-on" },
	{ "note.max_capture_time", "maximum capture time reached", "tempo máximo de captura atingido", "tiempo máximo de captura alcanzado" },
	{ "note.heartbeat_lost", "game not responding (add-on heartbeat stopped)", "jogo sem resposta (heartbeat do add-on parou)", "el juego no responde (se detuvo el heartbeat del add-on)" },
	{ "note.recording_interrupted", "recording interrupted", "gravação interrompida", "grabación interrumpida" },
	{ "note.recording_interrupted_detail", "recording interrupted: %s", "gravação interrompida: %s", "grabación interrumpida: %s" },
	{ "note.recovered", "recovered after controller restart", "recuperado após reinício do controlador", "recuperado tras reiniciar el controlador" },
	{ "err.create_output_folder", "failed to create output folder: error %lu", "não foi possível criar a pasta de saída: erro %lu", "no se pudo crear la carpeta de salida: error %lu" },
	{ "err.create_recording_folder", "failed to create recording folder: error %lu", "não foi possível criar a pasta da gravação: erro %lu", "no se pudo crear la carpeta de grabación: error %lu" },
	{ "err.invalid_capture", "invalid capture file or no video", "arquivo de captura inválido ou sem vídeo", "archivo de captura inválido o sin video" },
	{ "err.capture_too_short", "capture too short", "captura muito curta", "captura demasiado corta" },
	{ "err.export_video", "failed to export video: %s", "falha ao exportar vídeo: %s", "fallo al exportar video: %s" },
	{ "err.unknown", "unknown error", "erro desconhecido", "error desconocido" },
	{ "err.final_file_missing", "final file was not generated", "arquivo final não foi gerado", "no se generó el archivo final" },
	{ "err.final_video_invalid", "final video is invalid", "vídeo final inválido", "el video final no es válido" },
	{ "err.move_final_video", "failed to move final video: error %lu", "falha ao mover vídeo final: erro %lu", "fallo al mover el video final: error %lu" },
	{ "note.no_audio_track", "no audio track", "sem faixa de áudio", "sin pista de audio" },
	{ "err.copy_replay_named", "failed to copy replay %s: error %lu", "falha ao copiar replay %s: erro %lu", "fallo al copiar replay %s: error %lu" },
	{ "note.no_replay_copied", "no replay was copied to the recording folder", "nenhum replay foi copiado para a pasta da gravação", "no se copió ningún replay a la carpeta de grabación" },
	{ "note.no_match_ended", "no match ended before shutdown (video only)", "nenhuma partida terminou antes do encerramento (apenas vídeo)", "ninguna partida terminó antes del cierre (solo video)" },
	{ "err.export_failed", "failed to export", "falha ao exportar", "fallo al exportar" },
	{ "err.export_failed_job", "Failed to export %s: %s", "Falha ao exportar %s: %s", "Fallo al exportar %s: %s" },
	{ "err.create_replay_folder", "failed to create replay folder: error %lu", "não foi possível criar a pasta do replay: erro %lu", "no se pudo crear la carpeta del replay: error %lu" },
	{ "note.replay_recovered", "replay recovered (controller was not active at match end)", "replay recuperado (controlador não estava ativo no fim da partida)", "replay recuperado (el controlador no estaba activo al final de la partida)" },
	{ "status.waiting", "Waiting for match", "Aguardando partida", "Esperando partida" },
	{ "status.test", "Capture test in progress", "Teste de captura em andamento", "Prueba de captura en curso" },
	{ "status.remaining", "%.1fs remaining", "%.1fs restantes", "%.1fs restantes" },
	{ "status.recording_offline", "Recording offline match", "Gravando partida offline", "Grabando partida offline" },
	{ "status.recording_online", "Recording online series", "Gravando série online", "Grabando serie online" },
	{ "status.match_replays", "Match %d - %d replay(s)", "Partida %d - %d replay(s)", "Partida %d - %d replay(s)" },
	{ "status.exporting", "Exporting recording", "Exportando gravação", "Exportando grabación" },
	{ "hostconfig.audio_wine", "hook mmdevapi (game only)", "hook mmdevapi (somente jogo)", "hook mmdevapi (solo juego)" },
	{ "hostconfig.audio_wasapi", "WASAPI process loopback (game only)", "WASAPI process loopback (somente jogo)", "WASAPI process loopback (solo juego)" },
	{ "hostconfig.audio_fallback", "default device loopback", "loopback do dispositivo padrão", "loopback del dispositivo predeterminado" },
	{ "hostconfig.encoder", "internal libx264", "libx264 interno", "libx264 interno" },
	{ "rec.audio_unavailable", "audio capture unavailable", "captura de áudio indisponível", "captura de audio no disponible" },
	{ "rec.start_thread_failed", "failed to start recording thread", "falha ao iniciar thread de gravação", "fallo al iniciar el hilo de grabación" },
	{ "rec.no_frames", "no video frame was captured", "nenhum quadro de vídeo foi capturado", "no se capturó ningún fotograma de video" },
	{ "rec.invalid_resolution", "invalid capture resolution", "resolução de captura inválida", "resolución de captura inválida" },
	{ "rec.create_file_failed", "could not create capture file: %s", "não foi possível criar o arquivo de captura: %s", "no se pudo crear el archivo de captura: %s" },
	{ "rec.libx264_missing", "libx264 encoder missing", "encoder libx264 ausente", "falta el codificador libx264" },
	{ "rec.open_encoder_failed", "failed to open video encoder: %s", "falha ao abrir encoder de vídeo: %s", "fallo al abrir el codificador de video: %s" },
	{ "rec.create_video_stream_failed", "failed to create video stream", "falha ao criar stream de vídeo", "fallo al crear el stream de video" },
	{ "rec.copy_video_params_failed", "failed to copy video parameters: %s", "falha ao copiar parâmetros do vídeo: %s", "fallo al copiar los parámetros del video: %s" },
	{ "rec.unsupported_audio_format", "unsupported audio format (%s)", "formato de áudio não suportado (%s)", "formato de audio no compatible (%s)" },
	{ "rec.configure_audio_failed", "failed to configure audio conversion: %s", "falha ao configurar conversão de áudio: %s", "fallo al configurar la conversión de audio: %s" },
	{ "rec.aac_missing", "AAC encoder missing", "encoder AAC ausente", "falta el codificador AAC" },
	{ "rec.open_aac_failed", "failed to open AAC encoder: %s", "falha ao abrir encoder AAC: %s", "fallo al abrir el codificador AAC: %s" },
	{ "rec.create_audio_stream_failed", "failed to create audio stream", "falha ao criar stream de áudio", "fallo al crear el stream de audio" },
	{ "rec.copy_audio_params_failed", "failed to copy audio parameters: %s", "falha ao copiar parâmetros do áudio: %s", "fallo al copiar los parámetros del audio: %s" },
	{ "rec.create_converter_failed", "failed to create video converter", "falha ao criar conversor de vídeo", "fallo al crear el conversor de video" },
	{ "rec.alloc_video_frame_failed", "failed to allocate video frame: %s", "falha ao alocar quadro de vídeo: %s", "fallo al asignar el fotograma de video: %s" },
	{ "rec.alloc_audio_frame_failed", "failed to allocate audio frame: %s", "falha ao alocar quadro de áudio: %s", "fallo al asignar el fotograma de audio: %s" },
	{ "rec.alloc_packet_failed", "failed to allocate packet", "falha ao alocar pacote", "fallo al asignar el paquete" },
	{ "rec.open_capture_failed", "failed to open capture file: %s", "falha ao abrir arquivo de captura: %s", "fallo al abrir el archivo de captura: %s" },
	{ "rec.write_header_failed", "failed to write capture header: %s", "falha ao escrever cabeçalho da captura: %s", "fallo al escribir el encabezado de la captura: %s" },
	{ "rec.send_video_failed", "error sending video frame: %s", "erro ao enviar quadro de vídeo: %s", "error al enviar el fotograma de video: %s" },
	{ "rec.video_encoder_error", "video encoder error: %s", "erro no encoder de vídeo: %s", "error en el codificador de video: %s" },
	{ "rec.write_video_failed", "failed to write video: %s", "falha ao gravar vídeo: %s", "fallo al escribir video: %s" },
	{ "rec.send_audio_failed", "error sending audio to encoder: %s", "erro ao enviar áudio ao encoder: %s", "error al enviar audio al codificador: %s" },
	{ "rec.audio_encoder_error", "audio encoder error: %s", "erro no encoder de áudio: %s", "error en el codificador de audio: %s" },
	{ "rec.write_audio_failed", "failed to write audio: %s", "falha ao gravar áudio: %s", "fallo al escribir audio: %s" },
	{ "rec.finalize_audio_failed", "error finalizing audio: %s", "erro ao finalizar áudio: %s", "error al finalizar el audio: %s" },
	{ "rec.finalize_video_failed", "error finalizing video: %s", "erro ao finalizar vídeo: %s", "error al finalizar el video: %s" },
	{ "rec.finalize_capture_failed", "failed to finalize capture file: %s", "falha ao finalizar arquivo de captura: %s", "fallo al finalizar el archivo de captura: %s" },
	{ "remux.open_raw_failed", "could not open raw capture: %s", "não foi possível abrir a captura bruta: %s", "no se pudo abrir la captura sin procesar: %s" },
	{ "remux.read_raw_failed", "could not read raw capture: %s", "não foi possível ler a captura bruta: %s", "no se pudo leer la captura sin procesar: %s" },
	{ "remux.no_video_track", "capture has no video track", "captura sem faixa de vídeo", "la captura no tiene pista de video" },
	{ "remux.create_final_failed", "could not create final file: %s", "não foi possível criar o arquivo final: %s", "no se pudo crear el archivo final: %s" },
	{ "remux.create_video_stream_failed", "failed to create final video stream", "falha ao criar stream de vídeo final", "fallo al crear el stream de video final" },
	{ "remux.copy_video_failed", "failed to copy video: %s", "falha ao copiar vídeo: %s", "fallo al copiar el video: %s" },
	{ "remux.video_decoder_missing", "video decoder missing", "decoder de vídeo ausente", "falta el decodificador de video" },
	{ "remux.open_decoder_failed", "failed to open video decoder: %s", "falha ao abrir decoder de vídeo: %s", "fallo al abrir el decodificador de video: %s" },
	{ "remux.open_encoder_failed", "failed to open final encoder: %s", "falha ao abrir encoder final: %s", "fallo al abrir el codificador final: %s" },
	{ "remux.copy_encoder_params_failed", "failed to copy final encoder parameters: %s", "falha ao copiar parâmetros do encoder final: %s", "fallo al copiar los parámetros del codificador final: %s" },
	{ "remux.create_audio_stream_failed", "failed to create final audio stream", "falha ao criar stream de áudio final", "fallo al crear el stream de audio final" },
	{ "remux.copy_audio_failed", "failed to copy audio: %s", "falha ao copiar áudio: %s", "fallo al copiar el audio: %s" },
	{ "remux.open_final_failed", "failed to open final file: %s", "falha ao abrir arquivo final: %s", "fallo al abrir el archivo final: %s" },
	{ "remux.write_header_failed", "failed to write final header: %s", "falha ao escrever cabeçalho final: %s", "fallo al escribir el encabezado final: %s" },
	{ "remux.write_final_failed", "failed to write final file: %s", "falha ao gravar arquivo final: %s", "fallo al escribir el archivo final: %s" },
	{ "remux.cancelled", "export cancelled", "exportação cancelada", "exportación cancelada" },
	{ "remux.alloc_frame_failed", "failed to allocate final frame: %s", "falha ao alocar quadro final: %s", "fallo al asignar el fotograma final: %s" },
	{ "remux.encoder_error", "final encoder error: %s", "erro no encoder final: %s", "error en el codificador final: %s" },
	{ "remux.decode_video_failed", "error decoding video: %s", "erro ao decodificar vídeo: %s", "error al decodificar el video: %s" },
	{ "remux.convert_video_failed", "failed to convert video during re-encode", "falha ao converter vídeo na reencodificação", "fallo al convertir el video durante la recodificación" },
	{ "remux.send_frame_failed", "error sending frame to final encoder: %s", "erro ao enviar quadro ao encoder final: %s", "error al enviar el fotograma al codificador final: %s" },
	{ "remux.finalize_failed", "failed to finalize final file: %s", "falha ao finalizar arquivo final: %s", "fallo al finalizar el archivo final: %s" },
	{ "audio.coinit_failed", "CoInitializeEx failed", "CoInitializeEx falhou", "CoInitializeEx falló" },
	{ "audio.mmdevice_enumerator_failed", "MMDeviceEnumerator failed (%s)", "MMDeviceEnumerator falhou (%s)", "MMDeviceEnumerator falló (%s)" },
	{ "audio.default_endpoint_failed", "GetDefaultAudioEndpoint failed (%s)", "GetDefaultAudioEndpoint falhou (%s)", "GetDefaultAudioEndpoint falló (%s)" },
	{ "audio.device_activate_failed", "IMMDevice::Activate failed (%s)", "IMMDevice::Activate falhou (%s)", "IMMDevice::Activate falló (%s)" },
	{ "audio.mix_format_failed", "GetMixFormat failed (%s)", "GetMixFormat falhou (%s)", "GetMixFormat falló (%s)" },
	{ "audio.init_helper_failed", "Initialize (helper client) failed (%s)", "Initialize (cliente auxiliar) falhou (%s)", "Initialize (cliente auxiliar) falló (%s)" },
	{ "audio.get_render_client_failed", "GetService(IAudioRenderClient) failed (%s)", "GetService(IAudioRenderClient) falhou (%s)", "GetService(IAudioRenderClient) falló (%s)" },
	{ "audio.vtable_protect_failed", "vtable VirtualProtect failed", "VirtualProtect da vtable falhou", "VirtualProtect de la vtable falló" },
	{ "audio.invalid_mix_format", "invalid mix format", "formato de mixagem inválido", "formato de mezcla inválido" },
	{ "audio.desc_wine", "game audio (Wine DirectSound)", "áudio do jogo (Wine DirectSound)", "audio del juego (Wine DirectSound)" },
	{ "audio.mmdevapi_load_failed", "mmdevapi.dll did not load", "mmdevapi.dll não carregou", "mmdevapi.dll no se cargó" },
	{ "audio.activate_async_unavailable", "ActivateAudioInterfaceAsync unavailable", "ActivateAudioInterfaceAsync indisponível", "ActivateAudioInterfaceAsync no disponible" },
	{ "audio.create_event_failed", "CreateEvent failed", "CreateEvent falhou", "CreateEvent falló" },
	{ "audio.activate_async_failed", "ActivateAudioInterfaceAsync failed (%s)", "ActivateAudioInterfaceAsync falhou (%s)", "ActivateAudioInterfaceAsync falló (%s)" },
	{ "audio.process_loopback_timeout", "timed out activating process loopback", "tempo esgotado ativando process loopback", "tiempo agotado al activar process loopback" },
	{ "audio.process_loopback_rejected", "process loopback rejected (%s)", "process loopback recusado (%s)", "process loopback rechazado (%s)" },
	{ "audio.process_init_failed", "Initialize(process loopback) failed (%s)", "Initialize(process loopback) falhou (%s)", "Initialize(process loopback) falló (%s)" },
	{ "audio.get_capture_client_failed", "GetService(IAudioCaptureClient) failed (%s)", "GetService(IAudioCaptureClient) falhou (%s)", "GetService(IAudioCaptureClient) falló (%s)" },
	{ "audio.set_event_failed", "SetEventHandle failed", "SetEventHandle falhou", "SetEventHandle falló" },
	{ "audio.process_start_failed", "Start(process loopback) failed (%s)", "Start(process loopback) falhou (%s)", "Start(process loopback) falló (%s)" },
	{ "audio.desc_process_loopback", "game audio (process loopback)", "áudio do jogo (process loopback)", "audio del juego (process loopback)" },
	{ "audio.device_init_failed", "Initialize(device loopback) failed (%s)", "Initialize(loopback do dispositivo) falhou (%s)", "Initialize(loopback del dispositivo) falló (%s)" },
	{ "audio.device_start_failed", "Start(device loopback) failed (%s)", "Start(loopback do dispositivo) falhou (%s)", "Start(loopback del dispositivo) falló (%s)" },
	{ "audio.desc_system", "system audio (process loopback unavailable)", "áudio do sistema (process loopback indisponível)", "audio del sistema (process loopback no disponible)" },
	{ "audio.null_sink", "null sink", "sink nulo", "sink nulo" },
	{ "audio.already_active", "audio capture already active", "captura de áudio já ativa", "captura de audio ya activa" },
	{ "audio.create_thread_failed", "capture CreateThread failed", "CreateThread da captura falhou", "CreateThread de la captura falló" },
};

const Entry* FindEntry(const char* key)
{
	for (const Entry& e : kCatalog)
	{
		if (std::strcmp(e.key, key) == 0)
			return &e;
	}
	return nullptr;
}

const char* EntryText(const Entry& e, int lang)
{
	if (lang == kLangPtBr && e.pt != nullptr)
		return e.pt;
	if (lang == kLangEs && e.es != nullptr)
		return e.es;
	return e.en;
}
}

std::string NormalizeLanguage(const std::string& raw)
{
	std::string v;
	v.reserve(raw.size());
	for (char c : raw)
		v.push_back(static_cast<char>(std::tolower(static_cast<unsigned char>(c))));
	if (v == "pt-br" || v == "pt" || v == "pt_br")
		return "pt-BR";
	if (v == "es" || v == "es-es" || v == "es_es")
		return "es";
	return "en";
}

void SetLanguage(const std::string& code)
{
	const std::string lang = NormalizeLanguage(code);
	if (lang == "pt-BR")
		g_lang.store(kLangPtBr);
	else if (lang == "es")
		g_lang.store(kLangEs);
	else
		g_lang.store(kLangEn);
}

const char* CurrentLanguageCode()
{
	const int lang = g_lang.load();
	return lang == kLangPtBr ? "pt-BR" : (lang == kLangEs ? "es" : "en");
}

const char* Tr(const char* key)
{
	if (key == nullptr)
		return "";
	const Entry* e = FindEntry(key);
	if (e == nullptr)
		return key;
	return EntryText(*e, g_lang.load());
}

std::string Trf(const char* key, ...)
{
	const char* fmt = key;
	if (key != nullptr)
	{
		const Entry* e = FindEntry(key);
		if (e != nullptr)
			fmt = EntryText(*e, g_lang.load());
		else
			fmt = key;
	}
	char buf[2048];
	va_list args;
	va_start(args, key);
	std::vsnprintf(buf, sizeof(buf), fmt != nullptr ? fmt : "", args);
	va_end(args);
	buf[sizeof(buf) - 1] = '\0';
	return std::string(buf);
}
}
