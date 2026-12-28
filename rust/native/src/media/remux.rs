//! FFmpeg probing and remux/transcode implementation matching native/src/recorder.cpp.

use std::ffi::c_int;
use std::path::Path;
use std::ptr;
use std::sync::atomic::{AtomicBool, Ordering};

use match_recorder_core::i18n::{format as trf_raw, translate as tr, TextArg};
use match_recorder_core::platform::{
    delete_file_quiet, dir_name, ensure_dir, file_exists, file_size,
};
use match_recorder_core::MediaInfo;

use super::cstring;
use super::ffi::*;

fn trf(key: &str, detail: &str) -> String {
    trf_raw(key, &[TextArg::Str(detail)])
}

fn av_err_string(ret: c_int) -> String {
    av_err(ret)
}

pub fn probe_media(path: &Path) -> MediaInfo {
    let mut info = MediaInfo::default();
    if !file_exists(path) || file_size(path) == 0 {
        return info;
    }
    let url = cstring(&path.to_string_lossy());
    let mut input: *mut AvFormatContext = ptr::null_mut();
    let ret =
        unsafe { avformat_open_input(&mut input, url.as_ptr(), ptr::null(), ptr::null_mut()) };
    if ret < 0 || input.is_null() {
        return info;
    }
    let ret = unsafe { avformat_find_stream_info(input, ptr::null_mut()) };
    if ret < 0 {
        unsafe {
            avformat_close_input(&mut input);
        }
        return info;
    }
    info.valid = true;
    unsafe {
        for index in 0..(*input).nb_streams {
            let stream = *(*input).streams.add(index as usize);
            if stream.is_null() {
                continue;
            }
            let codecpar = (*stream).codecpar;
            if codecpar.is_null() {
                continue;
            }
            if (*codecpar).codec_type == AVMEDIA_TYPE_VIDEO && !info.has_video {
                info.has_video = true;
                info.width = (*codecpar).width;
                info.height = (*codecpar).height;
            } else if (*codecpar).codec_type == AVMEDIA_TYPE_AUDIO {
                info.has_audio = true;
            }
        }
        if (*input).duration != AV_NOPTS_VALUE && (*input).duration > 0 {
            info.duration = (*input).duration as f64 / AV_TIME_BASE as f64;
            info.has_duration = true;
        } else {
            let mut best = 0i64;
            for index in 0..(*input).nb_streams {
                let stream = *(*input).streams.add(index as usize);
                if stream.is_null() {
                    continue;
                }
                if (*stream).duration != AV_NOPTS_VALUE && (*stream).duration > 0 {
                    let us = av_rescale_q(
                        (*stream).duration,
                        (*stream).time_base,
                        AvRational {
                            num: 1,
                            den: AV_TIME_BASE,
                        },
                    );
                    if us > best {
                        best = us;
                    }
                }
            }
            if best > 0 {
                info.duration = best as f64 / AV_TIME_BASE as f64;
                info.has_duration = true;
            }
        }
        avformat_close_input(&mut input);
    }
    info
}

#[derive(Default)]
struct RemuxCtx {
    input: *mut AvFormatContext,
    output: *mut AvFormatContext,
    decoder: *mut AvCodecContext,
    encoder: *mut AvCodecContext,
    sws: *mut SwsContext,
    decode_frame: *mut AvFrame,
    encode_frame: *mut AvFrame,
    ipkt: *mut AvPacket,
    opkt: *mut AvPacket,
}

impl Drop for RemuxCtx {
    fn drop(&mut self) {
        unsafe {
            if !self.ipkt.is_null() {
                av_packet_free(&mut self.ipkt);
            }
            if !self.opkt.is_null() {
                av_packet_free(&mut self.opkt);
            }
            if !self.decode_frame.is_null() {
                av_frame_free(&mut self.decode_frame);
            }
            if !self.encode_frame.is_null() {
                av_frame_free(&mut self.encode_frame);
            }
            if !self.sws.is_null() {
                sws_freeContext(self.sws);
            }
            if !self.encoder.is_null() {
                avcodec_free_context(&mut self.encoder);
            }
            if !self.decoder.is_null() {
                avcodec_free_context(&mut self.decoder);
            }
            if !self.output.is_null() {
                if !(*self.output).pb.is_null() {
                    avio_closep(ptr::addr_of_mut!((*self.output).pb));
                }
                avformat_free_context(self.output);
            }
            if !self.input.is_null() {
                avformat_close_input(&mut self.input);
            }
        }
    }
}

fn write_packet(
    output: *mut AvFormatContext,
    pkt: *mut AvPacket,
    stream: *mut AvStream,
    src_tb: AvRational,
) -> Result<(), String> {
    unsafe {
        av_packet_rescale_ts(pkt, src_tb, (*stream).time_base);
        (*pkt).stream_index = (*stream).index;
        (*pkt).pos = -1;
        let wr = av_interleaved_write_frame(output, pkt);
        av_packet_unref(pkt);
        if wr < 0 {
            return Err(trf("remux.write_final_failed", &av_err_string(wr)));
        }
    }
    Ok(())
}

fn drain_encoder(
    encoder: *mut AvCodecContext,
    opkt: *mut AvPacket,
    output: *mut AvFormatContext,
    stream: *mut AvStream,
    cancel: &AtomicBool,
    out_error: &mut String,
) -> bool {
    loop {
        if cancel.load(Ordering::Relaxed) {
            *out_error = tr("remux.cancelled").to_owned();
            return false;
        }
        let r = unsafe { avcodec_receive_packet(encoder, opkt) };
        if r == AVERROR_EAGAIN || r == AVERROR_EOF {
            return true;
        }
        if r < 0 {
            *out_error = trf("remux.encoder_error", &av_err_string(r));
            return false;
        }
        let src_tb = unsafe { (*encoder).time_base };
        if let Err(error) = write_packet(output, opkt, stream, src_tb) {
            *out_error = error;
            return false;
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn drain_decoder(
    decoder: *mut AvCodecContext,
    decode_frame: *mut AvFrame,
    encode_frame: *mut AvFrame,
    encoder: *mut AvCodecContext,
    sws_slot: &mut *mut SwsContext,
    cancel: &AtomicBool,
    out_error: &mut String,
    last_pts: &mut i64,
    have_last_pts: &mut bool,
    opkt: *mut AvPacket,
    output: *mut AvFormatContext,
    stream: *mut AvStream,
) -> bool {
    loop {
        if cancel.load(Ordering::Relaxed) {
            *out_error = tr("remux.cancelled").to_owned();
            return false;
        }
        let r = unsafe { avcodec_receive_frame(decoder, decode_frame) };
        if r == AVERROR_EAGAIN || r == AVERROR_EOF {
            return true;
        }
        if r < 0 {
            *out_error = trf("remux.decode_video_failed", &av_err_string(r));
            return false;
        }
        unsafe {
            let in_pix = (*decode_frame).format;
            let enc_w = (*encoder).width;
            let enc_h = (*encoder).height;
            if in_pix != AV_PIX_FMT_YUV420P
                || (*decode_frame).width != enc_w
                || (*decode_frame).height != enc_h
            {
                if (*sws_slot).is_null() {
                    *sws_slot = sws_getContext(
                        (*decode_frame).width,
                        (*decode_frame).height,
                        in_pix,
                        enc_w,
                        enc_h,
                        AV_PIX_FMT_YUV420P,
                        SWS_BILINEAR,
                        ptr::null(),
                        ptr::null(),
                        ptr::null(),
                    );
                }
                if (*sws_slot).is_null() {
                    *out_error = tr("remux.convert_video_failed").to_owned();
                    return false;
                }
                av_frame_make_writable(encode_frame);
                sws_scale(
                    *sws_slot,
                    (*decode_frame).data.as_ptr().cast::<*const u8>(),
                    (*decode_frame).linesize.as_ptr(),
                    0,
                    (*decode_frame).height,
                    (*encode_frame).data.as_mut_ptr().cast::<*mut u8>(),
                    (*encode_frame).linesize.as_ptr(),
                );
            } else {
                av_frame_make_writable(encode_frame);
                for plane in 0..3usize {
                    let height = if plane == 0 {
                        (*decode_frame).height
                    } else {
                        ((*decode_frame).height + 1) / 2
                    };
                    let src_stride = (*decode_frame).linesize[plane];
                    let dst_stride = (*encode_frame).linesize[plane];
                    let src_data = (*decode_frame).data[plane];
                    let dst_data = (*encode_frame).data[plane];
                    if src_stride == dst_stride {
                        ptr::copy_nonoverlapping(
                            src_data,
                            dst_data,
                            src_stride as usize * height as usize,
                        );
                    } else {
                        let row_bytes = if plane == 0 {
                            (*decode_frame).width
                        } else {
                            ((*decode_frame).width + 1) / 2
                        };
                        for y in 0..height {
                            ptr::copy_nonoverlapping(
                                src_data.offset((y * src_stride) as isize),
                                dst_data.offset((y * dst_stride) as isize),
                                row_bytes as usize,
                            );
                        }
                    }
                }
            }
            let mut ts = if (*decode_frame).best_effort_timestamp != AV_NOPTS_VALUE {
                (*decode_frame).best_effort_timestamp
            } else {
                (*decode_frame).pts
            };
            if ts == AV_NOPTS_VALUE {
                ts = if *have_last_pts { *last_pts + 1 } else { 0 };
            }
            if *have_last_pts && ts <= *last_pts {
                ts = *last_pts + 1;
            }
            *last_pts = ts;
            *have_last_pts = true;
            (*encode_frame).pts = ts;
            let sr = avcodec_send_frame(encoder, encode_frame);
            if sr < 0 {
                *out_error = trf("remux.send_frame_failed", &av_err_string(sr));
                return false;
            }
        }
        if !drain_encoder(encoder, opkt, output, stream, cancel, out_error) {
            return false;
        }
    }
}

pub fn remux_media(
    src: &Path,
    dst: &Path,
    format: &str,
    encode: &str,
    crf: i32,
    cancel: &AtomicBool,
) -> Result<(), String> {
    let dir = dir_name(dst);
    if !dir.as_os_str().is_empty() {
        ensure_dir(&dir);
    }
    delete_file_quiet(dst);

    let mut ctx = RemuxCtx::default();
    let src_url = cstring(&src.to_string_lossy());
    let dst_url = cstring(&dst.to_string_lossy());

    let ret = unsafe {
        avformat_open_input(
            &mut ctx.input,
            src_url.as_ptr(),
            ptr::null(),
            ptr::null_mut(),
        )
    };
    if ret < 0 || ctx.input.is_null() {
        return Err(trf("remux.open_raw_failed", &av_err_string(ret)));
    }
    let ret = unsafe { avformat_find_stream_info(ctx.input, ptr::null_mut()) };
    if ret < 0 {
        return Err(trf("remux.read_raw_failed", &av_err_string(ret)));
    }

    let v_in =
        unsafe { av_find_best_stream(ctx.input, AVMEDIA_TYPE_VIDEO, -1, -1, ptr::null_mut(), 0) };
    let a_in =
        unsafe { av_find_best_stream(ctx.input, AVMEDIA_TYPE_AUDIO, -1, -1, ptr::null_mut(), 0) };
    if v_in < 0 {
        return Err(tr("remux.no_video_track").to_owned());
    }
    let encode_video = encode == "encode";

    let format_name = if format == "mkv" { "matroska" } else { "mp4" };
    let format_name_c = cstring(format_name);
    let ret = unsafe {
        avformat_alloc_output_context2(
            &mut ctx.output,
            ptr::null(),
            format_name_c.as_ptr(),
            dst_url.as_ptr(),
        )
    };
    if ret < 0 || ctx.output.is_null() {
        return Err(trf("remux.create_final_failed", &av_err_string(ret)));
    }

    let v_in_stream = unsafe { *(*ctx.input).streams.add(v_in as usize) };
    let a_in_stream = if a_in >= 0 {
        unsafe { Some(*(*ctx.input).streams.add(a_in as usize)) }
    } else {
        None
    };
    let v_out: *mut AvStream;
    let mut a_out: *mut AvStream = ptr::null_mut();

    if !encode_video {
        v_out = unsafe { avformat_new_stream(ctx.output, ptr::null()) };
        if v_out.is_null() {
            return Err(tr("remux.create_video_stream_failed").to_owned());
        }
        let ret = unsafe { avcodec_parameters_copy((*v_out).codecpar, (*v_in_stream).codecpar) };
        if ret < 0 {
            return Err(trf("remux.copy_video_failed", &av_err_string(ret)));
        }
        unsafe {
            (*(*v_out).codecpar).codec_tag = 0;
            (*v_out).time_base = (*v_in_stream).time_base;
            (*v_out).avg_frame_rate = (*v_in_stream).avg_frame_rate;
            (*v_out).r_frame_rate = (*v_in_stream).r_frame_rate;
            (*v_out).sample_aspect_ratio = (*v_in_stream).sample_aspect_ratio;
        }
    } else {
        let codec_id = unsafe { (*(*v_in_stream).codecpar).codec_id };
        let dcodec = unsafe { avcodec_find_decoder(codec_id) };
        if dcodec.is_null() {
            return Err(tr("remux.video_decoder_missing").to_owned());
        }
        ctx.decoder = unsafe { avcodec_alloc_context3(dcodec) };
        if ctx.decoder.is_null() {
            return Err(trf("remux.open_decoder_failed", "-22"));
        }
        let mut ret =
            unsafe { avcodec_parameters_to_context(ctx.decoder, (*v_in_stream).codecpar) };
        if ret >= 0 {
            ret = unsafe { avcodec_open2(ctx.decoder, dcodec, ptr::null_mut()) };
        }
        if ret < 0 {
            return Err(trf("remux.open_decoder_failed", &av_err_string(ret)));
        }

        let ecodec = unsafe { avcodec_find_encoder_by_name(cstring("libx264").as_ptr()) };
        if ecodec.is_null() {
            return Err(tr("rec.libx264_missing").to_owned());
        }
        ctx.encoder = unsafe { avcodec_alloc_context3(ecodec) };
        if ctx.encoder.is_null() {
            return Err(trf("remux.open_encoder_failed", "-22"));
        }
        let mut fr = unsafe { (*v_in_stream).avg_frame_rate };
        if fr.num <= 0 || fr.den <= 0 {
            fr = AvRational { num: 60, den: 1 };
        }
        unsafe {
            let par = (*v_in_stream).codecpar;
            (*ctx.encoder).width = (*par).width;
            (*ctx.encoder).height = (*par).height;
            (*ctx.encoder).pix_fmt = AV_PIX_FMT_YUV420P;
            (*ctx.encoder).time_base = (*v_in_stream).time_base;
            (*ctx.encoder).framerate = fr;
            let gop = (2.0 * fr.num as f64 / fr.den as f64) as i32;
            (*ctx.encoder).gop_size = gop.clamp(30, 600);
            (*ctx.encoder).max_b_frames = 0;
            (*ctx.encoder).flags |= AV_CODEC_FLAG_GLOBAL_HEADER;
            let preset = cstring("fast");
            let crf_text = cstring(&crf.clamp(14, 32).to_string());
            av_opt_set(
                (*ctx.encoder).priv_data,
                cstring("preset").as_ptr(),
                preset.as_ptr(),
                0,
            );
            av_opt_set(
                (*ctx.encoder).priv_data,
                cstring("crf").as_ptr(),
                crf_text.as_ptr(),
                0,
            );
        }
        let ret = unsafe { avcodec_open2(ctx.encoder, ecodec, ptr::null_mut()) };
        if ret < 0 {
            return Err(trf("remux.open_encoder_failed", &av_err_string(ret)));
        }
        v_out = unsafe { avformat_new_stream(ctx.output, ptr::null()) };
        if v_out.is_null() {
            return Err(tr("remux.create_video_stream_failed").to_owned());
        }
        let ret = unsafe { avcodec_parameters_from_context((*v_out).codecpar, ctx.encoder) };
        if ret < 0 {
            return Err(trf("remux.copy_encoder_params_failed", &av_err_string(ret)));
        }
        unsafe {
            (*(*v_out).codecpar).codec_tag = 0;
            (*v_out).time_base = (*ctx.encoder).time_base;
            (*v_out).avg_frame_rate = fr;
            (*v_out).r_frame_rate = fr;
        }
    }

    if let Some(a_in_stream) = a_in_stream {
        a_out = unsafe { avformat_new_stream(ctx.output, ptr::null()) };
        if a_out.is_null() {
            return Err(tr("remux.create_audio_stream_failed").to_owned());
        }
        let ret = unsafe { avcodec_parameters_copy((*a_out).codecpar, (*a_in_stream).codecpar) };
        if ret < 0 {
            return Err(trf("remux.copy_audio_failed", &av_err_string(ret)));
        }
        unsafe {
            (*(*a_out).codecpar).codec_tag = 0;
            (*a_out).time_base = (*a_in_stream).time_base;
        }
    }

    unsafe {
        if ((*(*ctx.output).oformat).flags & AVFMT_NOFILE) == 0 {
            let ret = avio_open(
                ptr::addr_of_mut!((*ctx.output).pb),
                dst_url.as_ptr(),
                AVIO_FLAG_WRITE,
            );
            if ret < 0 {
                return Err(trf("remux.open_final_failed", &av_err_string(ret)));
            }
        }
    }
    let mut mux_options: *mut AVDictionary = ptr::null_mut();
    unsafe {
        if format == "mp4" {
            av_dict_set(
                &mut mux_options,
                cstring("movflags").as_ptr(),
                cstring("+faststart").as_ptr(),
                0,
            );
        }
        let ret = avformat_write_header(ctx.output, &mut mux_options);
        av_dict_free(&mut mux_options);
        if ret < 0 {
            return Err(trf("remux.write_header_failed", &av_err_string(ret)));
        }
    }

    ctx.ipkt = unsafe { av_packet_alloc() };
    ctx.opkt = unsafe { av_packet_alloc() };

    if !encode_video {
        let mut ok = true;
        let mut out_error = String::new();
        while ok && !cancel.load(Ordering::Relaxed) {
            let r = unsafe { av_read_frame(ctx.input, ctx.ipkt) };
            if r < 0 {
                break;
            }
            let stream_index = unsafe { (*ctx.ipkt).stream_index };
            if stream_index == v_in {
                let src_tb = unsafe { (*v_in_stream).time_base };
                if let Err(error) = write_packet(ctx.output, ctx.ipkt, v_out, src_tb) {
                    out_error = error;
                    ok = false;
                }
            } else if a_in >= 0 && stream_index == a_in {
                let src_tb = unsafe { (*a_in_stream.unwrap()).time_base };
                if let Err(error) = write_packet(ctx.output, ctx.ipkt, a_out, src_tb) {
                    out_error = error;
                    ok = false;
                }
            } else {
                unsafe {
                    av_packet_unref(ctx.ipkt);
                }
            }
        }
        if cancel.load(Ordering::Relaxed) {
            out_error = tr("remux.cancelled").to_owned();
            ok = false;
        }
        if !ok {
            return Err(out_error);
        }
    } else {
        ctx.decode_frame = unsafe { av_frame_alloc() };
        ctx.encode_frame = unsafe { av_frame_alloc() };
        if ctx.decode_frame.is_null() || ctx.encode_frame.is_null() {
            return Err(trf("remux.alloc_frame_failed", "-22"));
        }
        unsafe {
            (*ctx.encode_frame).format = AV_PIX_FMT_YUV420P;
            (*ctx.encode_frame).width = (*ctx.encoder).width;
            (*ctx.encode_frame).height = (*ctx.encoder).height;
        }
        let ret = unsafe { av_frame_get_buffer(ctx.encode_frame, 0) };
        if ret < 0 {
            return Err(trf("remux.alloc_frame_failed", &av_err_string(ret)));
        }
        let mut last_pts = 0i64;
        let mut have_last_pts = false;
        let mut ok = true;
        let mut out_error = String::new();

        while ok && !cancel.load(Ordering::Relaxed) {
            let r = unsafe { av_read_frame(ctx.input, ctx.ipkt) };
            if r < 0 {
                break;
            }
            let stream_index = unsafe { (*ctx.ipkt).stream_index };
            if stream_index == v_in {
                let sr = unsafe { avcodec_send_packet(ctx.decoder, ctx.ipkt) };
                unsafe {
                    av_packet_unref(ctx.ipkt);
                }
                if sr < 0 && sr != AVERROR_EAGAIN {
                    out_error = trf("remux.decode_video_failed", &av_err_string(sr));
                    ok = false;
                    break;
                }
                if !drain_decoder(
                    ctx.decoder,
                    ctx.decode_frame,
                    ctx.encode_frame,
                    ctx.encoder,
                    &mut ctx.sws,
                    cancel,
                    &mut out_error,
                    &mut last_pts,
                    &mut have_last_pts,
                    ctx.opkt,
                    ctx.output,
                    v_out,
                ) {
                    ok = false;
                    break;
                }
            } else if a_in >= 0 && stream_index == a_in {
                let src_tb = unsafe { (*a_in_stream.unwrap()).time_base };
                if let Err(error) = write_packet(ctx.output, ctx.ipkt, a_out, src_tb) {
                    out_error = error;
                    ok = false;
                }
            } else {
                unsafe {
                    av_packet_unref(ctx.ipkt);
                }
            }
        }
        if ok && cancel.load(Ordering::Relaxed) {
            out_error = tr("remux.cancelled").to_owned();
            ok = false;
        }
        if ok {
            unsafe {
                avcodec_send_packet(ctx.decoder, ptr::null());
            }
            if !drain_decoder(
                ctx.decoder,
                ctx.decode_frame,
                ctx.encode_frame,
                ctx.encoder,
                &mut ctx.sws,
                cancel,
                &mut out_error,
                &mut last_pts,
                &mut have_last_pts,
                ctx.opkt,
                ctx.output,
                v_out,
            ) {
                ok = false;
            }
        }
        if ok {
            unsafe {
                avcodec_send_frame(ctx.encoder, ptr::null());
            }
            if !drain_encoder(
                ctx.encoder,
                ctx.opkt,
                ctx.output,
                v_out,
                cancel,
                &mut out_error,
            ) {
                ok = false;
            }
        }
        if !ok {
            return Err(out_error);
        }
    }

    let ret = unsafe { av_write_trailer(ctx.output) };
    if ret < 0 {
        return Err(trf("remux.finalize_failed", &av_err_string(ret)));
    }
    Ok(())
}
