//! Localized native controller messages, ported from the legacy C++ catalog.
//!
//! The catalog mirrors native/src/i18n.cpp: en (default), pt-BR and es. Keys are
//! internal and kept stable so Lua-visible host/status strings match the DLL.

use std::sync::atomic::{AtomicU8, Ordering};

const LANG_EN: u8 = 0;
const LANG_PT_BR: u8 = 1;
const LANG_ES: u8 = 2;

static CURRENT_LANGUAGE: AtomicU8 = AtomicU8::new(LANG_EN);

struct CatalogEntry {
    key: &'static str,
    en: &'static str,
    pt_br: &'static str,
    es: &'static str,
}

const CATALOG: &[CatalogEntry] = &[
    CatalogEntry {
        key: "start.failed_capture",
        en: "failed to start capture",
        pt_br: "falha ao iniciar captura",
        es: "fallo al iniciar la captura",
    },
    CatalogEntry {
        key: "start.failed_capture_msg",
        en: "Failed to start capture: %s",
        pt_br: "Falha ao iniciar captura: %s",
        es: "Fallo al iniciar la captura: %s",
    },
    CatalogEntry {
        key: "note.no_audio",
        en: "no audio: %s",
        pt_br: "sem áudio: %s",
        es: "sin audio: %s",
    },
    CatalogEntry {
        key: "note.audio_default_device",
        en: "audio from default device (not isolated per process)",
        pt_br: "áudio do dispositivo padrão (não isolado por processo)",
        es: "audio del dispositivo predeterminado (no aislado por proceso)",
    },
    CatalogEntry {
        key: "note.audio_desktop",
        en: "audio from desktop (failed to isolate game audio)",
        pt_br: "áudio da área de trabalho (falha ao isolar o áudio do jogo)",
        es: "audio del escritorio (no se pudo aislar el audio del juego)",
    },
    CatalogEntry {
        key: "note.replay_attached_later",
        en: "replay attached later",
        pt_br: "replay anexado posteriormente",
        es: "replay adjuntado posteriormente",
    },
    CatalogEntry {
        key: "note.replay_only_saved",
        en: "saved without video (controller offline or add-on loaded mid-match)",
        pt_br: "salvo sem vídeo (controlador offline ou add-on carregado no meio da partida)",
        es: "guardado sin video (controlador offline o add-on cargado a mitad de partida)",
    },
    CatalogEntry {
        key: "err.copy_replay_code",
        en: "failed to copy replay: error %lu",
        pt_br: "falha ao copiar replay: erro %lu",
        es: "fallo al copiar replay: error %lu",
    },
    CatalogEntry {
        key: "err.replay_not_found",
        en: "replay not found in UNI2-IM/Replays",
        pt_br: "replay não encontrado em UNI2-IM/Replays",
        es: "replay no encontrado en UNI2-IM/Replays",
    },
    CatalogEntry {
        key: "err.replay_not_found_detail",
        en: "replay not found in UNI2-IM/Replays (%s)",
        pt_br: "replay não encontrado em UNI2-IM/Replays (%s)",
        es: "replay no encontrado en UNI2-IM/Replays (%s)",
    },
    CatalogEntry {
        key: "err.replay_not_saved",
        en: "replay was not saved by the add-on",
        pt_br: "replay não foi salvo pelo add-on",
        es: "el add-on no guardó el replay",
    },
    CatalogEntry {
        key: "err.replay_not_saved_detail",
        en: "replay was not saved by the add-on: %s",
        pt_br: "replay não foi salvo pelo add-on: %s",
        es: "el add-on no guardó el replay: %s",
    },
    CatalogEntry {
        key: "note.save_replay_failed",
        en: "failed to save replay: %s",
        pt_br: "falha ao salvar replay: %s",
        es: "fallo al guardar el replay: %s",
    },
    CatalogEntry {
        key: "cmd.recording_busy",
        en: "A recording is already in progress",
        pt_br: "Já existe uma gravação em andamento",
        es: "Ya hay una grabación en curso",
    },
    CatalogEntry {
        key: "test.title",
        en: "Capture test",
        pt_br: "Teste de captura",
        es: "Prueba de captura",
    },
    CatalogEntry {
        key: "err.test_failed",
        en: "Capture test failed: %s",
        pt_br: "Falha no teste de captura: %s",
        es: "Fallo en la prueba de captura: %s",
    },
    CatalogEntry {
        key: "cmd.test_started",
        en: "Capture test started (%d s)",
        pt_br: "Teste de captura iniciado (%d s)",
        es: "Prueba de captura iniciada (%d s)",
    },
    CatalogEntry {
        key: "cmd.folder_opened",
        en: "Folder opened: %s",
        pt_br: "Pasta aberta: %s",
        es: "Carpeta abierta: %s",
    },
    CatalogEntry {
        key: "cmd.folder_open_failed",
        en: "Failed to open folder",
        pt_br: "Falha ao abrir a pasta",
        es: "No se pudo abrir la carpeta",
    },
    CatalogEntry {
        key: "cmd.unknown",
        en: "Unknown command: %s",
        pt_br: "Comando desconhecido: %s",
        es: "Comando desconocido: %s",
    },
    CatalogEntry {
        key: "note.lua_restarted",
        en: "Lua session restarted during recording",
        pt_br: "sessão Lua reiniciada durante a gravação",
        es: "sesión Lua reiniciada durante la grabación",
    },
    CatalogEntry {
        key: "err.internal_event",
        en: "internal error processing add-on event",
        pt_br: "erro interno ao processar evento do add-on",
        es: "error interno al procesar el evento del add-on",
    },
    CatalogEntry {
        key: "note.max_capture_time",
        en: "maximum capture time reached",
        pt_br: "tempo máximo de captura atingido",
        es: "tiempo máximo de captura alcanzado",
    },
    CatalogEntry {
        key: "note.heartbeat_lost",
        en: "game not responding (add-on heartbeat stopped)",
        pt_br: "jogo sem resposta (heartbeat do add-on parou)",
        es: "el juego no responde (se detuvo el heartbeat del add-on)",
    },
    CatalogEntry {
        key: "note.recording_interrupted",
        en: "recording interrupted",
        pt_br: "gravação interrompida",
        es: "grabación interrumpida",
    },
    CatalogEntry {
        key: "note.recording_interrupted_detail",
        en: "recording interrupted: %s",
        pt_br: "gravação interrompida: %s",
        es: "grabación interrumpida: %s",
    },
    CatalogEntry {
        key: "note.recovered",
        en: "recovered after controller restart",
        pt_br: "recuperado após reinício do controlador",
        es: "recuperado tras reiniciar el controlador",
    },
    CatalogEntry {
        key: "err.create_output_folder",
        en: "failed to create output folder: error %lu",
        pt_br: "não foi possível criar a pasta de saída: erro %lu",
        es: "no se pudo crear la carpeta de salida: error %lu",
    },
    CatalogEntry {
        key: "err.create_recording_folder",
        en: "failed to create recording folder: error %lu",
        pt_br: "não foi possível criar a pasta da gravação: erro %lu",
        es: "no se pudo crear la carpeta de grabación: error %lu",
    },
    CatalogEntry {
        key: "err.invalid_capture",
        en: "invalid capture file or no video",
        pt_br: "arquivo de captura inválido ou sem vídeo",
        es: "archivo de captura inválido o sin video",
    },
    CatalogEntry {
        key: "err.capture_too_short",
        en: "capture too short",
        pt_br: "captura muito curta",
        es: "captura demasiado corta",
    },
    CatalogEntry {
        key: "err.export_video",
        en: "failed to export video: %s",
        pt_br: "falha ao exportar vídeo: %s",
        es: "fallo al exportar video: %s",
    },
    CatalogEntry {
        key: "err.unknown",
        en: "unknown error",
        pt_br: "erro desconhecido",
        es: "error desconocido",
    },
    CatalogEntry {
        key: "err.final_file_missing",
        en: "final file was not generated",
        pt_br: "arquivo final não foi gerado",
        es: "no se generó el archivo final",
    },
    CatalogEntry {
        key: "err.final_video_invalid",
        en: "final video is invalid",
        pt_br: "vídeo final inválido",
        es: "el video final no es válido",
    },
    CatalogEntry {
        key: "err.move_final_video",
        en: "failed to move final video: error %lu",
        pt_br: "falha ao mover vídeo final: erro %lu",
        es: "fallo al mover el video final: error %lu",
    },
    CatalogEntry {
        key: "note.no_audio_track",
        en: "no audio track",
        pt_br: "sem faixa de áudio",
        es: "sin pista de audio",
    },
    CatalogEntry {
        key: "err.copy_replay_named",
        en: "failed to copy replay %s: error %lu",
        pt_br: "falha ao copiar replay %s: erro %lu",
        es: "fallo al copiar replay %s: error %lu",
    },
    CatalogEntry {
        key: "note.no_replay_copied",
        en: "no replay was copied to the recording folder",
        pt_br: "nenhum replay foi copiado para a pasta da gravação",
        es: "no se copió ningún replay a la carpeta de grabación",
    },
    CatalogEntry {
        key: "note.no_match_ended",
        en: "no match ended before shutdown (video only)",
        pt_br: "nenhuma partida terminou antes do encerramento (apenas vídeo)",
        es: "ninguna partida terminó antes del cierre (solo video)",
    },
    CatalogEntry {
        key: "err.export_failed",
        en: "failed to export",
        pt_br: "falha ao exportar",
        es: "fallo al exportar",
    },
    CatalogEntry {
        key: "err.export_failed_job",
        en: "Failed to export %s: %s",
        pt_br: "Falha ao exportar %s: %s",
        es: "Fallo al exportar %s: %s",
    },
    CatalogEntry {
        key: "err.create_replay_folder",
        en: "failed to create replay folder: error %lu",
        pt_br: "não foi possível criar a pasta do replay: erro %lu",
        es: "no se pudo crear la carpeta del replay: error %lu",
    },
    CatalogEntry {
        key: "note.replay_recovered",
        en: "replay recovered (controller was not active at match end)",
        pt_br: "replay recuperado (controlador não estava ativo no fim da partida)",
        es: "replay recuperado (el controlador no estaba activo al final de la partida)",
    },
    CatalogEntry {
        key: "status.waiting",
        en: "Waiting for match",
        pt_br: "Aguardando partida",
        es: "Esperando partida",
    },
    CatalogEntry {
        key: "status.test",
        en: "Capture test in progress",
        pt_br: "Teste de captura em andamento",
        es: "Prueba de captura en curso",
    },
    CatalogEntry {
        key: "status.remaining",
        en: "%.1fs remaining",
        pt_br: "%.1fs restantes",
        es: "%.1fs restantes",
    },
    CatalogEntry {
        key: "status.recording_offline",
        en: "Recording offline match",
        pt_br: "Gravando partida offline",
        es: "Grabando partida offline",
    },
    CatalogEntry {
        key: "status.recording_online",
        en: "Recording online series",
        pt_br: "Gravando série online",
        es: "Grabando serie online",
    },
    CatalogEntry {
        key: "status.match_replays",
        en: "Match %d - %d replay(s)",
        pt_br: "Partida %d - %d replay(s)",
        es: "Partida %d - %d replay(s)",
    },
    CatalogEntry {
        key: "status.exporting",
        en: "Exporting recording",
        pt_br: "Exportando gravação",
        es: "Exportando grabación",
    },
    CatalogEntry {
        key: "hostconfig.audio_wine",
        en: "hook mmdevapi (game only)",
        pt_br: "hook mmdevapi (somente jogo)",
        es: "hook mmdevapi (solo juego)",
    },
    CatalogEntry {
        key: "hostconfig.audio_wasapi",
        en: "WASAPI process loopback (game only)",
        pt_br: "WASAPI process loopback (somente jogo)",
        es: "WASAPI process loopback (solo juego)",
    },
    CatalogEntry {
        key: "hostconfig.audio_fallback",
        en: "default device loopback",
        pt_br: "loopback do dispositivo padrão",
        es: "loopback del dispositivo predeterminado",
    },
    CatalogEntry {
        key: "hostconfig.encoder",
        en: "internal libx264",
        pt_br: "libx264 interno",
        es: "libx264 interno",
    },
    CatalogEntry {
        key: "rec.audio_unavailable",
        en: "audio capture unavailable",
        pt_br: "captura de áudio indisponível",
        es: "captura de audio no disponible",
    },
    CatalogEntry {
        key: "rec.start_thread_failed",
        en: "failed to start recording thread",
        pt_br: "falha ao iniciar thread de gravação",
        es: "fallo al iniciar el hilo de grabación",
    },
    CatalogEntry {
        key: "rec.no_frames",
        en: "no video frame was captured",
        pt_br: "nenhum quadro de vídeo foi capturado",
        es: "no se capturó ningún fotograma de video",
    },
    CatalogEntry {
        key: "rec.invalid_resolution",
        en: "invalid capture resolution",
        pt_br: "resolução de captura inválida",
        es: "resolución de captura inválida",
    },
    CatalogEntry {
        key: "rec.create_file_failed",
        en: "could not create capture file: %s",
        pt_br: "não foi possível criar o arquivo de captura: %s",
        es: "no se pudo crear el archivo de captura: %s",
    },
    CatalogEntry {
        key: "rec.libx264_missing",
        en: "libx264 encoder missing",
        pt_br: "encoder libx264 ausente",
        es: "falta el codificador libx264",
    },
    CatalogEntry {
        key: "rec.open_encoder_failed",
        en: "failed to open video encoder: %s",
        pt_br: "falha ao abrir encoder de vídeo: %s",
        es: "fallo al abrir el codificador de video: %s",
    },
    CatalogEntry {
        key: "rec.create_video_stream_failed",
        en: "failed to create video stream",
        pt_br: "falha ao criar stream de vídeo",
        es: "fallo al crear el stream de video",
    },
    CatalogEntry {
        key: "rec.copy_video_params_failed",
        en: "failed to copy video parameters: %s",
        pt_br: "falha ao copiar parâmetros do vídeo: %s",
        es: "fallo al copiar los parámetros del video: %s",
    },
    CatalogEntry {
        key: "rec.unsupported_audio_format",
        en: "unsupported audio format (%s)",
        pt_br: "formato de áudio não suportado (%s)",
        es: "formato de audio no compatible (%s)",
    },
    CatalogEntry {
        key: "rec.configure_audio_failed",
        en: "failed to configure audio conversion: %s",
        pt_br: "falha ao configurar conversão de áudio: %s",
        es: "fallo al configurar la conversión de audio: %s",
    },
    CatalogEntry {
        key: "rec.aac_missing",
        en: "AAC encoder missing",
        pt_br: "encoder AAC ausente",
        es: "falta el codificador AAC",
    },
    CatalogEntry {
        key: "rec.open_aac_failed",
        en: "failed to open AAC encoder: %s",
        pt_br: "falha ao abrir encoder AAC: %s",
        es: "fallo al abrir el codificador AAC: %s",
    },
    CatalogEntry {
        key: "rec.create_audio_stream_failed",
        en: "failed to create audio stream",
        pt_br: "falha ao criar stream de áudio",
        es: "fallo al crear el stream de audio",
    },
    CatalogEntry {
        key: "rec.copy_audio_params_failed",
        en: "failed to copy audio parameters: %s",
        pt_br: "falha ao copiar parâmetros do áudio: %s",
        es: "fallo al copiar los parámetros del audio: %s",
    },
    CatalogEntry {
        key: "rec.create_converter_failed",
        en: "failed to create video converter",
        pt_br: "falha ao criar conversor de vídeo",
        es: "fallo al crear el conversor de video",
    },
    CatalogEntry {
        key: "rec.alloc_video_frame_failed",
        en: "failed to allocate video frame: %s",
        pt_br: "falha ao alocar quadro de vídeo: %s",
        es: "fallo al asignar el fotograma de video: %s",
    },
    CatalogEntry {
        key: "rec.alloc_audio_frame_failed",
        en: "failed to allocate audio frame: %s",
        pt_br: "falha ao alocar quadro de áudio: %s",
        es: "fallo al asignar el fotograma de audio: %s",
    },
    CatalogEntry {
        key: "rec.alloc_packet_failed",
        en: "failed to allocate packet",
        pt_br: "falha ao alocar pacote",
        es: "fallo al asignar el paquete",
    },
    CatalogEntry {
        key: "rec.open_capture_failed",
        en: "failed to open capture file: %s",
        pt_br: "falha ao abrir arquivo de captura: %s",
        es: "fallo al abrir el archivo de captura: %s",
    },
    CatalogEntry {
        key: "rec.write_header_failed",
        en: "failed to write capture header: %s",
        pt_br: "falha ao escrever cabeçalho da captura: %s",
        es: "fallo al escribir el encabezado de la captura: %s",
    },
    CatalogEntry {
        key: "rec.send_video_failed",
        en: "error sending video frame: %s",
        pt_br: "erro ao enviar quadro de vídeo: %s",
        es: "error al enviar el fotograma de video: %s",
    },
    CatalogEntry {
        key: "rec.video_encoder_error",
        en: "video encoder error: %s",
        pt_br: "erro no encoder de vídeo: %s",
        es: "error en el codificador de video: %s",
    },
    CatalogEntry {
        key: "rec.write_video_failed",
        en: "failed to write video: %s",
        pt_br: "falha ao gravar vídeo: %s",
        es: "fallo al escribir video: %s",
    },
    CatalogEntry {
        key: "rec.send_audio_failed",
        en: "error sending audio to encoder: %s",
        pt_br: "erro ao enviar áudio ao encoder: %s",
        es: "error al enviar audio al codificador: %s",
    },
    CatalogEntry {
        key: "rec.audio_encoder_error",
        en: "audio encoder error: %s",
        pt_br: "erro no encoder de áudio: %s",
        es: "error en el codificador de audio: %s",
    },
    CatalogEntry {
        key: "rec.write_audio_failed",
        en: "failed to write audio: %s",
        pt_br: "falha ao gravar áudio: %s",
        es: "fallo al escribir audio: %s",
    },
    CatalogEntry {
        key: "rec.finalize_audio_failed",
        en: "error finalizing audio: %s",
        pt_br: "erro ao finalizar áudio: %s",
        es: "error al finalizar el audio: %s",
    },
    CatalogEntry {
        key: "rec.finalize_video_failed",
        en: "error finalizing video: %s",
        pt_br: "erro ao finalizar vídeo: %s",
        es: "error al finalizar el video: %s",
    },
    CatalogEntry {
        key: "rec.finalize_capture_failed",
        en: "failed to finalize capture file: %s",
        pt_br: "falha ao finalizar arquivo de captura: %s",
        es: "fallo al finalizar el archivo de captura: %s",
    },
    CatalogEntry {
        key: "remux.open_raw_failed",
        en: "could not open raw capture: %s",
        pt_br: "não foi possível abrir a captura bruta: %s",
        es: "no se pudo abrir la captura sin procesar: %s",
    },
    CatalogEntry {
        key: "remux.read_raw_failed",
        en: "could not read raw capture: %s",
        pt_br: "não foi possível ler a captura bruta: %s",
        es: "no se pudo leer la captura sin procesar: %s",
    },
    CatalogEntry {
        key: "remux.no_video_track",
        en: "capture has no video track",
        pt_br: "captura sem faixa de vídeo",
        es: "la captura no tiene pista de video",
    },
    CatalogEntry {
        key: "remux.create_final_failed",
        en: "could not create final file: %s",
        pt_br: "não foi possível criar o arquivo final: %s",
        es: "no se pudo crear el archivo final: %s",
    },
    CatalogEntry {
        key: "remux.create_video_stream_failed",
        en: "failed to create final video stream",
        pt_br: "falha ao criar stream de vídeo final",
        es: "fallo al crear el stream de video final",
    },
    CatalogEntry {
        key: "remux.copy_video_failed",
        en: "failed to copy video: %s",
        pt_br: "falha ao copiar vídeo: %s",
        es: "fallo al copiar el video: %s",
    },
    CatalogEntry {
        key: "remux.video_decoder_missing",
        en: "video decoder missing",
        pt_br: "decoder de vídeo ausente",
        es: "falta el decodificador de video",
    },
    CatalogEntry {
        key: "remux.open_decoder_failed",
        en: "failed to open video decoder: %s",
        pt_br: "falha ao abrir decoder de vídeo: %s",
        es: "fallo al abrir el decodificador de video: %s",
    },
    CatalogEntry {
        key: "remux.open_encoder_failed",
        en: "failed to open final encoder: %s",
        pt_br: "falha ao abrir encoder final: %s",
        es: "fallo al abrir el codificador final: %s",
    },
    CatalogEntry {
        key: "remux.copy_encoder_params_failed",
        en: "failed to copy final encoder parameters: %s",
        pt_br: "falha ao copiar parâmetros do encoder final: %s",
        es: "fallo al copiar los parámetros del codificador final: %s",
    },
    CatalogEntry {
        key: "remux.create_audio_stream_failed",
        en: "failed to create final audio stream",
        pt_br: "falha ao criar stream de áudio final",
        es: "fallo al crear el stream de audio final",
    },
    CatalogEntry {
        key: "remux.copy_audio_failed",
        en: "failed to copy audio: %s",
        pt_br: "falha ao copiar áudio: %s",
        es: "fallo al copiar el audio: %s",
    },
    CatalogEntry {
        key: "remux.open_final_failed",
        en: "failed to open final file: %s",
        pt_br: "falha ao abrir arquivo final: %s",
        es: "fallo al abrir el archivo final: %s",
    },
    CatalogEntry {
        key: "remux.write_header_failed",
        en: "failed to write final header: %s",
        pt_br: "falha ao escrever cabeçalho final: %s",
        es: "fallo al escribir el encabezado final: %s",
    },
    CatalogEntry {
        key: "remux.write_final_failed",
        en: "failed to write final file: %s",
        pt_br: "falha ao gravar arquivo final: %s",
        es: "fallo al escribir el archivo final: %s",
    },
    CatalogEntry {
        key: "remux.cancelled",
        en: "export cancelled",
        pt_br: "exportação cancelada",
        es: "exportación cancelada",
    },
    CatalogEntry {
        key: "remux.alloc_frame_failed",
        en: "failed to allocate final frame: %s",
        pt_br: "falha ao alocar quadro final: %s",
        es: "fallo al asignar el fotograma final: %s",
    },
    CatalogEntry {
        key: "remux.encoder_error",
        en: "final encoder error: %s",
        pt_br: "erro no encoder final: %s",
        es: "error en el codificador final: %s",
    },
    CatalogEntry {
        key: "remux.decode_video_failed",
        en: "error decoding video: %s",
        pt_br: "erro ao decodificar vídeo: %s",
        es: "error al decodificar el video: %s",
    },
    CatalogEntry {
        key: "remux.convert_video_failed",
        en: "failed to convert video during re-encode",
        pt_br: "falha ao converter vídeo na reencodificação",
        es: "fallo al convertir el video durante la recodificación",
    },
    CatalogEntry {
        key: "remux.send_frame_failed",
        en: "error sending frame to final encoder: %s",
        pt_br: "erro ao enviar quadro ao encoder final: %s",
        es: "error al enviar el fotograma al codificador final: %s",
    },
    CatalogEntry {
        key: "remux.finalize_failed",
        en: "failed to finalize final file: %s",
        pt_br: "falha ao finalizar arquivo final: %s",
        es: "fallo al finalizar el archivo final: %s",
    },
    CatalogEntry {
        key: "audio.coinit_failed",
        en: "CoInitializeEx failed",
        pt_br: "CoInitializeEx falhou",
        es: "CoInitializeEx falló",
    },
    CatalogEntry {
        key: "audio.mmdevice_enumerator_failed",
        en: "MMDeviceEnumerator failed (%s)",
        pt_br: "MMDeviceEnumerator falhou (%s)",
        es: "MMDeviceEnumerator falló (%s)",
    },
    CatalogEntry {
        key: "audio.default_endpoint_failed",
        en: "GetDefaultAudioEndpoint failed (%s)",
        pt_br: "GetDefaultAudioEndpoint falhou (%s)",
        es: "GetDefaultAudioEndpoint falló (%s)",
    },
    CatalogEntry {
        key: "audio.device_activate_failed",
        en: "IMMDevice::Activate failed (%s)",
        pt_br: "IMMDevice::Activate falhou (%s)",
        es: "IMMDevice::Activate falló (%s)",
    },
    CatalogEntry {
        key: "audio.mix_format_failed",
        en: "GetMixFormat failed (%s)",
        pt_br: "GetMixFormat falhou (%s)",
        es: "GetMixFormat falló (%s)",
    },
    CatalogEntry {
        key: "audio.init_helper_failed",
        en: "Initialize (helper client) failed (%s)",
        pt_br: "Initialize (cliente auxiliar) falhou (%s)",
        es: "Initialize (cliente auxiliar) falló (%s)",
    },
    CatalogEntry {
        key: "audio.get_render_client_failed",
        en: "GetService(IAudioRenderClient) failed (%s)",
        pt_br: "GetService(IAudioRenderClient) falhou (%s)",
        es: "GetService(IAudioRenderClient) falló (%s)",
    },
    CatalogEntry {
        key: "audio.vtable_protect_failed",
        en: "vtable VirtualProtect failed",
        pt_br: "VirtualProtect da vtable falhou",
        es: "VirtualProtect de la vtable falló",
    },
    CatalogEntry {
        key: "audio.invalid_mix_format",
        en: "invalid mix format",
        pt_br: "formato de mixagem inválido",
        es: "formato de mezcla inválido",
    },
    CatalogEntry {
        key: "audio.desc_wine",
        en: "game audio (Wine DirectSound)",
        pt_br: "áudio do jogo (Wine DirectSound)",
        es: "audio del juego (Wine DirectSound)",
    },
    CatalogEntry {
        key: "audio.mmdevapi_load_failed",
        en: "mmdevapi.dll did not load",
        pt_br: "mmdevapi.dll não carregou",
        es: "mmdevapi.dll no se cargó",
    },
    CatalogEntry {
        key: "audio.activate_async_unavailable",
        en: "ActivateAudioInterfaceAsync unavailable",
        pt_br: "ActivateAudioInterfaceAsync indisponível",
        es: "ActivateAudioInterfaceAsync no disponible",
    },
    CatalogEntry {
        key: "audio.create_event_failed",
        en: "CreateEvent failed",
        pt_br: "CreateEvent falhou",
        es: "CreateEvent falló",
    },
    CatalogEntry {
        key: "audio.activate_async_failed",
        en: "ActivateAudioInterfaceAsync failed (%s)",
        pt_br: "ActivateAudioInterfaceAsync falhou (%s)",
        es: "ActivateAudioInterfaceAsync falló (%s)",
    },
    CatalogEntry {
        key: "audio.process_loopback_timeout",
        en: "timed out activating process loopback",
        pt_br: "tempo esgotado ativando process loopback",
        es: "tiempo agotado al activar process loopback",
    },
    CatalogEntry {
        key: "audio.process_loopback_rejected",
        en: "process loopback rejected (%s)",
        pt_br: "process loopback recusado (%s)",
        es: "process loopback rechazado (%s)",
    },
    CatalogEntry {
        key: "audio.process_init_failed",
        en: "Initialize(process loopback) failed (%s)",
        pt_br: "Initialize(process loopback) falhou (%s)",
        es: "Initialize(process loopback) falló (%s)",
    },
    CatalogEntry {
        key: "audio.get_capture_client_failed",
        en: "GetService(IAudioCaptureClient) failed (%s)",
        pt_br: "GetService(IAudioCaptureClient) falhou (%s)",
        es: "GetService(IAudioCaptureClient) falló (%s)",
    },
    CatalogEntry {
        key: "audio.set_event_failed",
        en: "SetEventHandle failed",
        pt_br: "SetEventHandle falhou",
        es: "SetEventHandle falló",
    },
    CatalogEntry {
        key: "audio.process_start_failed",
        en: "Start(process loopback) failed (%s)",
        pt_br: "Start(process loopback) falhou (%s)",
        es: "Start(process loopback) falló (%s)",
    },
    CatalogEntry {
        key: "audio.desc_process_loopback",
        en: "game audio (process loopback)",
        pt_br: "áudio do jogo (process loopback)",
        es: "audio del juego (process loopback)",
    },
    CatalogEntry {
        key: "audio.device_init_failed",
        en: "Initialize(device loopback) failed (%s)",
        pt_br: "Initialize(loopback do dispositivo) falhou (%s)",
        es: "Initialize(loopback del dispositivo) falló (%s)",
    },
    CatalogEntry {
        key: "audio.device_start_failed",
        en: "Start(device loopback) failed (%s)",
        pt_br: "Start(loopback do dispositivo) falhou (%s)",
        es: "Start(loopback del dispositivo) falló (%s)",
    },
    CatalogEntry {
        key: "audio.desc_system",
        en: "system audio (process loopback unavailable)",
        pt_br: "áudio do sistema (process loopback indisponível)",
        es: "audio del sistema (process loopback no disponible)",
    },
    CatalogEntry {
        key: "audio.null_sink",
        en: "null sink",
        pt_br: "sink nulo",
        es: "sink nulo",
    },
    CatalogEntry {
        key: "audio.already_active",
        en: "audio capture already active",
        pt_br: "captura de áudio já ativa",
        es: "captura de audio ya activa",
    },
    CatalogEntry {
        key: "audio.create_thread_failed",
        en: "capture CreateThread failed",
        pt_br: "CreateThread da captura falhou",
        es: "CreateThread de la captura falló",
    },
];

fn language_index(code: &str) -> u8 {
    match normalize_language(code) {
        "pt-BR" => LANG_PT_BR,
        "es" => LANG_ES,
        _ => LANG_EN,
    }
}

/// Select the process-wide language used by legacy-compatible translation helpers.
pub fn set_language(code: &str) {
    CURRENT_LANGUAGE.store(language_index(code), Ordering::Relaxed);
}

pub fn current_language() -> &'static str {
    match CURRENT_LANGUAGE.load(Ordering::Relaxed) {
        LANG_PT_BR => "pt-BR",
        LANG_ES => "es",
        _ => "en",
    }
}

fn find_entry(key: &str) -> Option<&'static CatalogEntry> {
    CATALOG.iter().find(|entry| entry.key == key)
}

fn entry_text(entry: &CatalogEntry, language: u8) -> &'static str {
    match language {
        LANG_PT_BR => entry.pt_br,
        LANG_ES => entry.es,
        _ => entry.en,
    }
}

/// Translate a catalog key for an explicit language code (falling back to en/key).
pub fn translate_for(language: &str, key: &str) -> &'static str {
    let Some(entry) = find_entry(key) else {
        // Keys are compile-time string literals at call sites; leak only unknown
        // fallback keys through a small static cache to keep the API string-slice
        // based without unsafe lifetime tricks.
        return fallback_key(key);
    };
    entry_text(entry, language_index(language))
}

fn fallback_key(key: &str) -> &'static str {
    use std::collections::HashSet;
    use std::sync::OnceLock;
    // Unknown keys are expected only for malformed inputs; preserve the exact key
    // text like Tr() does. All production keys exist in CATALOG.
    static KEYS: OnceLock<std::sync::Mutex<HashSet<&'static str>>> = OnceLock::new();
    let set = KEYS.get_or_init(|| std::sync::Mutex::new(HashSet::new()));
    let mut guard = set.lock().unwrap_or_else(|poison| poison.into_inner());
    if let Some(existing) = guard.get(key) {
        return existing;
    }
    let leaked: &'static str = Box::leak(key.to_owned().into_boxed_str());
    guard.insert(leaked);
    leaked
}

/// Translate using the process-wide language selected by set_language.
pub fn translate(key: &str) -> &'static str {
    translate_for(current_language(), key)
}

/// Compact argument representation for printf-style legacy templates.
#[derive(Debug, Clone, Copy)]
pub enum TextArg<'a> {
    Str(&'a str),
    Int(i64),
    UInt(u64),
    Float1(f64),
}

/// Format a translated template with %s/%d/%lu/%.1f placeholders.
pub fn format_template(template: &str, args: &[TextArg<'_>]) -> String {
    let mut out = String::with_capacity(template.len() + 16);
    let mut chars = template.char_indices().peekable();
    let mut next_arg = 0usize;
    while let Some((index, ch)) = chars.next() {
        if ch != '%' {
            out.push(ch);
            continue;
        }
        let rest = &template[index + 1..];
        let (consumed, replacement) = if rest.starts_with("s") {
            (1, Some("s"))
        } else if rest.starts_with("lu") {
            (2, Some("lu"))
        } else if rest.starts_with("d") {
            (1, Some("d"))
        } else if rest.starts_with(".1f") {
            (3, Some(".1f"))
        } else if rest.starts_with('%') {
            (1, Some("%"))
        } else {
            (0, None)
        };
        let Some(kind) = replacement else {
            out.push('%');
            continue;
        };
        for _ in 0..consumed {
            chars.next();
        }
        if kind == "%" {
            out.push('%');
            continue;
        }
        if let Some(arg) = args.get(next_arg) {
            next_arg += 1;
            match (kind, *arg) {
                ("s", TextArg::Str(value)) => out.push_str(value),
                ("s", TextArg::Int(value)) => out.push_str(&value.to_string()),
                ("s", TextArg::UInt(value)) => out.push_str(&value.to_string()),
                ("s", TextArg::Float1(value)) => out.push_str(&format!("{value:.1}")),
                ("d", TextArg::Int(value)) => out.push_str(&value.to_string()),
                ("d", TextArg::UInt(value)) => out.push_str(&value.to_string()),
                ("lu", TextArg::UInt(value)) => out.push_str(&value.to_string()),
                ("lu", TextArg::Int(value)) => out.push_str(&value.to_string()),
                (".1f", TextArg::Float1(value)) => out.push_str(&format!("{value:.1}")),
                (".1f", TextArg::Int(value)) => out.push_str(&format!("{:.1}", value as f64)),
                (".1f", TextArg::UInt(value)) => out.push_str(&format!("{:.1}", value as f64)),
                (_, other) => out.push_str(&fallback_format(kind, other)),
            }
        }
    }
    out
}

fn fallback_format(kind: &str, arg: TextArg<'_>) -> String {
    match arg {
        TextArg::Str(value) => format!("%{kind}{value}"),
        TextArg::Int(value) => format!("%{kind}{value}"),
        TextArg::UInt(value) => format!("%{kind}{value}"),
        TextArg::Float1(value) => format!("%{kind}{value:.1}"),
    }
}

/// Translate and format for an explicit language.
pub fn format_for(language: &str, key: &str, args: &[TextArg<'_>]) -> String {
    format_template(translate_for(language, key), args)
}

/// Translate and format using the process-wide language.
pub fn format(key: &str, args: &[TextArg<'_>]) -> String {
    format_template(translate(key), args)
}

/// Legacy-compatible language normalization shared with the core settings model.
pub fn normalize_language(raw: &str) -> &'static str {
    match raw.to_ascii_lowercase().as_str() {
        "pt" | "pt-br" | "pt_br" => "pt-BR",
        "es" | "es-es" | "es_es" => "es",
        _ => "en",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_covers_key_status_translations() {
        assert_eq!(translate_for("en", "status.waiting"), "Waiting for match");
        assert_eq!(
            translate_for("pt-BR", "status.waiting"),
            "Aguardando partida"
        );
        assert_eq!(translate_for("es", "status.waiting"), "Esperando partida");
        assert_eq!(translate_for("en", "missing.key"), "missing.key");
    }

    #[test]
    fn formats_printf_placeholders_in_order() {
        let text = format_for(
            "pt-BR",
            "status.match_replays",
            &[TextArg::Int(2), TextArg::Int(1)],
        );
        assert_eq!(text, "Partida 2 - 1 replay(s)");
        let text = format_for("es", "status.remaining", &[TextArg::Float1(4.25)]);
        assert_eq!(text, "4.2s restantes");
        assert_eq!(
            format_for("en", "note.no_audio", &[TextArg::Str("no device")]),
            "no audio: no device"
        );
    }
}
