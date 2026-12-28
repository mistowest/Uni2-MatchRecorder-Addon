//! 32-bit FFmpeg/x264 FFI declarations and exact Win32 x86 struct layouts.
//!
//! The FFmpeg libraries are built for Win32 x86 with the same configuration as
//! the C++ reference build (FFmpeg 7.1.1 + x264). Every struct that Rust reads
//! or writes has compile-time size/offset assertions against the clang layout
//! dumped from the bundled headers.

#![allow(non_camel_case_types, non_snake_case, dead_code)]

use std::ffi::{c_char, c_int, c_void};
use std::mem::{offset_of, size_of};
use std::ptr;

pub const AV_CODEC_ID_AAC: c_int = 86_018;
pub const AV_CODEC_ID_H264: c_int = 27;
pub const AVERROR_EAGAIN: c_int = -11;
pub const AVERROR_EOF: c_int = -541_478_725;

pub const AV_PIX_FMT_YUV420P: c_int = 0;
pub const AV_PIX_FMT_BGRA: c_int = 28;

pub const AV_SAMPLE_FMT_U8: c_int = 0;
pub const AV_SAMPLE_FMT_S16: c_int = 1;
pub const AV_SAMPLE_FMT_S32: c_int = 2;
pub const AV_SAMPLE_FMT_FLT: c_int = 3;
pub const AV_SAMPLE_FMT_DBL: c_int = 4;
pub const AV_SAMPLE_FMT_FLTP: c_int = 8;
pub const AV_SAMPLE_FMT_NONE: c_int = -1;

pub const AVMEDIA_TYPE_VIDEO: c_int = 0;
pub const AVMEDIA_TYPE_AUDIO: c_int = 1;
pub const AV_TIME_BASE: c_int = 1_000_000;
pub const AV_NOPTS_VALUE: i64 = i64::MIN;

pub const AV_ROUND_UP: c_int = 3;
pub const AVIO_FLAG_WRITE: c_int = 2;
pub const AVFMT_NOFILE: c_int = 1;
pub const AV_CODEC_FLAG_GLOBAL_HEADER: c_int = 0x40_0000;
pub const SWS_FAST_BILINEAR: c_int = 1;
pub const SWS_BILINEAR: c_int = 2;
pub const AV_ERROR_MAX_STRING_SIZE: usize = 64;

#[repr(C)]
#[derive(Clone, Copy)]
pub struct AvRational {
    pub num: c_int,
    pub den: c_int,
}

#[repr(C, align(8))]
pub struct AvChannelLayout {
    pub order: c_int,
    pub nb_channels: c_int,
    pub u: u64,
    pub opaque: *mut c_void,
}

#[repr(C)]
pub struct AvOutputFormat {
    _pad0: [u8; 28],
    pub flags: c_int,
    _pad1: [u8; 8],
}

#[repr(C, align(8))]
pub struct AvStream {
    _pad0: [u8; 4],
    pub index: c_int,
    _pad_id: [u8; 4],
    pub codecpar: *mut AvCodecParameters,
    _pad_priv: [u8; 4],
    pub time_base: AvRational,
    _pad_start: [u8; 4],
    _pad_start_time: [u8; 8],
    pub duration: i64,
    _pad_nb_frames: [u8; 8],
    _pad_disposition: [u8; 8],
    pub sample_aspect_ratio: AvRational,
    _pad_meta: [u8; 4],
    pub avg_frame_rate: AvRational,
    _pad5: [u8; 96],
    pub r_frame_rate: AvRational,
    _pad6: [u8; 4],
}

#[repr(C, align(8))]
pub struct AvCodecParameters {
    pub codec_type: c_int,
    pub codec_id: c_int,
    pub codec_tag: u32,
    _pad0: [u8; 44],
    pub width: c_int,
    pub height: c_int,
    _pad1: [u8; 48],
    pub ch_layout: AvChannelLayout,
    pub sample_rate: c_int,
    _pad2: [u8; 20],
}

#[repr(C, align(8))]
pub struct AvCodecContext {
    _pad0: [u8; 24],
    pub priv_data: *mut c_void,
    _pad1: [u8; 12],
    pub bit_rate: i64,
    pub flags: c_int,
    _pad2: [u8; 12],
    pub time_base: AvRational,
    _pad3: [u8; 8],
    pub framerate: AvRational,
    _pad4: [u8; 8],
    pub width: c_int,
    pub height: c_int,
    _pad5: [u8; 16],
    pub pix_fmt: c_int,
    _pad6: [u8; 48],
    pub max_b_frames: c_int,
    _pad7: [u8; 116],
    pub gop_size: c_int,
    _pad8: [u8; 8],
    pub sample_rate: c_int,
    pub sample_fmt: c_int,
    pub ch_layout: AvChannelLayout,
    _pad9: [u8; 248],
    pub thread_count: c_int,
    _pad10: [u8; 156],
}

#[repr(C, align(8))]
pub struct AvFrame {
    pub data: [*mut u8; 8],
    pub linesize: [c_int; 8],
    _pad_ext: [u8; 4],
    pub width: c_int,
    pub height: c_int,
    pub nb_samples: c_int,
    pub format: c_int,
    _pad_fmt: [u8; 20],
    pub pts: i64,
    pub pkt_dts: i64,
    _pad2: [u8; 32],
    pub sample_rate: c_int,
    _pad3: [u8; 76],
    pub best_effort_timestamp: i64,
    _pad4: [u8; 48],
    pub ch_layout: AvChannelLayout,
    _pad5: [u8; 8],
}

#[repr(C, align(8))]
pub struct AvPacket {
    _pad0: [u8; 8],
    pub pts: i64,
    pub dts: i64,
    pub data: *mut u8,
    pub size: c_int,
    pub stream_index: c_int,
    _pad1: [u8; 12],
    pub duration: i64,
    pub pos: i64,
    _pad2: [u8; 8],
    pub time_base: AvRational,
}

#[repr(C, align(8))]
pub struct AvFormatContext {
    _pad0: [u8; 8],
    pub oformat: *mut AvOutputFormat,
    _pad1: [u8; 4],
    pub pb: *mut c_void,
    _pad2: [u8; 4],
    pub nb_streams: u32,
    pub streams: *mut *mut AvStream,
    _pad3: [u8; 32],
    pub duration: i64,
    _pad4: [u8; 16],
    pub flags: c_int,
    _pad5: [u8; 268],
}

#[repr(C, packed(1))]
#[derive(Clone, Copy)]
pub struct WaveFormatEx {
    pub w_format_tag: u16,
    pub n_channels: u16,
    pub n_samples_per_sec: u32,
    pub n_avg_bytes_per_sec: u32,
    pub n_block_align: u16,
    pub w_bits_per_sample: u16,
    pub cb_size: u16,
}

const _: () = {
    assert!(size_of::<AvRational>() == 8);
    assert!(size_of::<AvChannelLayout>() == 24);
    assert!(offset_of!(AvChannelLayout, order) == 0);
    assert!(offset_of!(AvChannelLayout, nb_channels) == 4);
    assert!(offset_of!(AvChannelLayout, u) == 8);
    assert!(offset_of!(AvChannelLayout, opaque) == 16);
    assert!(size_of::<AvOutputFormat>() == 40);
    assert!(offset_of!(AvOutputFormat, flags) == 28);
    assert!(size_of::<AvStream>() == 192);
    assert!(offset_of!(AvStream, index) == 4);
    assert!(offset_of!(AvStream, codecpar) == 12);
    assert!(offset_of!(AvStream, time_base) == 20);
    assert!(offset_of!(AvStream, duration) == 40);
    assert!(offset_of!(AvStream, sample_aspect_ratio) == 64);
    assert!(offset_of!(AvStream, avg_frame_rate) == 76);
    assert!(offset_of!(AvStream, r_frame_rate) == 180);
    assert!(size_of::<AvCodecParameters>() == 160);
    assert!(offset_of!(AvCodecParameters, codec_type) == 0);
    assert!(offset_of!(AvCodecParameters, codec_id) == 4);
    assert!(offset_of!(AvCodecParameters, codec_tag) == 8);
    assert!(offset_of!(AvCodecParameters, width) == 56);
    assert!(offset_of!(AvCodecParameters, height) == 60);
    assert!(offset_of!(AvCodecParameters, ch_layout) == 112);
    assert!(offset_of!(AvCodecParameters, sample_rate) == 136);
    assert!(size_of::<AvCodecContext>() == 744);
    assert!(offset_of!(AvCodecContext, priv_data) == 24);
    assert!(offset_of!(AvCodecContext, bit_rate) == 40);
    assert!(offset_of!(AvCodecContext, flags) == 48);
    assert!(offset_of!(AvCodecContext, time_base) == 64);
    assert!(offset_of!(AvCodecContext, framerate) == 80);
    assert!(offset_of!(AvCodecContext, width) == 96);
    assert!(offset_of!(AvCodecContext, height) == 100);
    assert!(offset_of!(AvCodecContext, pix_fmt) == 120);
    assert!(offset_of!(AvCodecContext, max_b_frames) == 172);
    assert!(offset_of!(AvCodecContext, gop_size) == 292);
    assert!(offset_of!(AvCodecContext, sample_rate) == 304);
    assert!(offset_of!(AvCodecContext, sample_fmt) == 308);
    assert!(offset_of!(AvCodecContext, ch_layout) == 312);
    assert!(offset_of!(AvCodecContext, thread_count) == 584);
    assert!(size_of::<AvFrame>() == 320);
    assert!(offset_of!(AvFrame, data) == 0);
    assert!(offset_of!(AvFrame, linesize) == 32);
    assert!(offset_of!(AvFrame, width) == 68);
    assert!(offset_of!(AvFrame, height) == 72);
    assert!(offset_of!(AvFrame, nb_samples) == 76);
    assert!(offset_of!(AvFrame, format) == 80);
    assert!(offset_of!(AvFrame, pts) == 104);
    assert!(offset_of!(AvFrame, pkt_dts) == 112);
    assert!(offset_of!(AvFrame, sample_rate) == 152);
    assert!(offset_of!(AvFrame, best_effort_timestamp) == 232);
    assert!(offset_of!(AvFrame, ch_layout) == 288);
    assert!(size_of::<AvPacket>() == 80);
    assert!(offset_of!(AvPacket, pts) == 8);
    assert!(offset_of!(AvPacket, dts) == 16);
    assert!(offset_of!(AvPacket, data) == 24);
    assert!(offset_of!(AvPacket, size) == 28);
    assert!(offset_of!(AvPacket, stream_index) == 32);
    assert!(offset_of!(AvPacket, duration) == 48);
    assert!(offset_of!(AvPacket, pos) == 56);
    assert!(offset_of!(AvPacket, time_base) == 72);
    assert!(size_of::<AvFormatContext>() == 360);
    assert!(offset_of!(AvFormatContext, oformat) == 8);
    assert!(offset_of!(AvFormatContext, pb) == 16);
    assert!(offset_of!(AvFormatContext, nb_streams) == 24);
    assert!(offset_of!(AvFormatContext, streams) == 28);
    assert!(offset_of!(AvFormatContext, duration) == 64);
    assert!(offset_of!(AvFormatContext, flags) == 88);
    assert!(size_of::<WaveFormatEx>() == 18);
    assert!(offset_of!(WaveFormatEx, w_format_tag) == 0);
    assert!(offset_of!(WaveFormatEx, n_channels) == 2);
    assert!(offset_of!(WaveFormatEx, n_samples_per_sec) == 4);
    assert!(offset_of!(WaveFormatEx, n_avg_bytes_per_sec) == 8);
    assert!(offset_of!(WaveFormatEx, n_block_align) == 12);
    assert!(offset_of!(WaveFormatEx, w_bits_per_sample) == 14);
    assert!(offset_of!(WaveFormatEx, cb_size) == 16);
};

pub type AvFormatContextPtr = *mut AvFormatContext;
pub type AvStreamPtr = *mut AvStream;
pub type AvCodecContextPtr = *mut AvCodecContext;
pub type AvFramePtr = *mut AvFrame;
pub type AvPacketPtr = *mut AvPacket;
pub type AVDictionary = c_void;
pub type AvIOContext = c_void;
pub type AvCodec = c_void;
pub type SwsContext = c_void;
pub type SwrContext = c_void;

extern "C" {
    pub fn avformat_alloc_output_context2(
        ctx: *mut *mut AvFormatContext,
        oformat: *const c_void,
        format_name: *const c_char,
        filename: *const c_char,
    ) -> c_int;
    pub fn avformat_free_context(ctx: *mut AvFormatContext);
    pub fn avformat_new_stream(ctx: *mut AvFormatContext, codec: *const c_void) -> *mut AvStream;
    pub fn avformat_write_header(
        ctx: *mut AvFormatContext,
        options: *mut *mut AVDictionary,
    ) -> c_int;
    pub fn avformat_open_input(
        ctx: *mut *mut AvFormatContext,
        filename: *const c_char,
        format: *const c_void,
        options: *mut *mut AVDictionary,
    ) -> c_int;
    pub fn avformat_find_stream_info(
        ctx: *mut AvFormatContext,
        options: *mut *mut AVDictionary,
    ) -> c_int;
    pub fn avformat_close_input(ctx: *mut *mut AvFormatContext);
    pub fn av_find_best_stream(
        ctx: *mut AvFormatContext,
        stream_type: c_int,
        wanted_stream_nb: c_int,
        related_stream: c_int,
        decoder_ret: *mut *const AvCodec,
        flags: c_int,
    ) -> c_int;
    pub fn av_read_frame(ctx: *mut AvFormatContext, pkt: *mut AvPacket) -> c_int;
    pub fn av_interleaved_write_frame(ctx: *mut AvFormatContext, pkt: *mut AvPacket) -> c_int;
    pub fn av_write_trailer(ctx: *mut AvFormatContext) -> c_int;
    pub fn avio_open(pb: *mut *mut AvIOContext, filename: *const c_char, flags: c_int) -> c_int;
    pub fn avio_closep(pb: *mut *mut AvIOContext) -> c_int;
    pub fn av_dict_set(
        pm: *mut *mut AVDictionary,
        key: *const c_char,
        value: *const c_char,
        flags: c_int,
    ) -> c_int;
    pub fn av_dict_free(pm: *mut *mut AVDictionary);

    pub fn avcodec_find_encoder_by_name(name: *const c_char) -> *const AvCodec;
    pub fn avcodec_find_encoder(id: c_int) -> *const AvCodec;
    pub fn avcodec_find_decoder(id: c_int) -> *const AvCodec;
    pub fn avcodec_alloc_context3(codec: *const AvCodec) -> *mut AvCodecContext;
    pub fn avcodec_free_context(ctx: *mut *mut AvCodecContext);
    pub fn avcodec_open2(
        ctx: *mut AvCodecContext,
        codec: *const AvCodec,
        options: *mut *mut AVDictionary,
    ) -> c_int;
    pub fn avcodec_parameters_from_context(
        par: *mut AvCodecParameters,
        ctx: *const AvCodecContext,
    ) -> c_int;
    pub fn avcodec_parameters_to_context(
        ctx: *mut AvCodecContext,
        par: *const AvCodecParameters,
    ) -> c_int;
    pub fn avcodec_parameters_copy(
        dst: *mut AvCodecParameters,
        src: *const AvCodecParameters,
    ) -> c_int;
    pub fn avcodec_send_frame(ctx: *mut AvCodecContext, frame: *const AvFrame) -> c_int;
    pub fn avcodec_receive_packet(ctx: *mut AvCodecContext, pkt: *mut AvPacket) -> c_int;
    pub fn avcodec_send_packet(ctx: *mut AvCodecContext, pkt: *const AvPacket) -> c_int;
    pub fn avcodec_receive_frame(ctx: *mut AvCodecContext, frame: *mut AvFrame) -> c_int;
    pub fn av_packet_alloc() -> *mut AvPacket;
    pub fn av_packet_free(pkt: *mut *mut AvPacket);
    pub fn av_packet_unref(pkt: *mut AvPacket);
    pub fn av_packet_rescale_ts(pkt: *mut AvPacket, src: AvRational, dst: AvRational);
    pub fn av_frame_alloc() -> *mut AvFrame;
    pub fn av_frame_free(frame: *mut *mut AvFrame);
    pub fn av_frame_get_buffer(frame: *mut AvFrame, align: c_int) -> c_int;
    pub fn av_frame_make_writable(frame: *mut AvFrame) -> c_int;

    pub fn av_opt_set(
        obj: *mut c_void,
        name: *const c_char,
        value: *const c_char,
        search_flags: c_int,
    ) -> c_int;
    pub fn av_strerror(errnum: c_int, errbuf: *mut c_char, errbuf_size: usize) -> c_int;
    pub fn av_rescale_q(a: i64, bq: AvRational, cq: AvRational) -> i64;
    pub fn av_rescale_rnd(a: i64, b: i64, c: i64, rnd: c_int) -> i64;
    pub fn av_channel_layout_default(ch_layout: *mut AvChannelLayout, nb_channels: c_int);
    pub fn av_channel_layout_uninit(ch_layout: *mut AvChannelLayout);

    pub fn sws_getContext(
        src_w: c_int,
        src_h: c_int,
        src_format: c_int,
        dst_w: c_int,
        dst_h: c_int,
        dst_format: c_int,
        flags: c_int,
        src_filter: *const c_void,
        dst_filter: *const c_void,
        param: *const f64,
    ) -> *mut SwsContext;
    pub fn sws_freeContext(ctx: *mut SwsContext);
    pub fn sws_scale(
        ctx: *mut SwsContext,
        src_slice: *const *const u8,
        src_stride: *const c_int,
        src_slice_y: c_int,
        src_slice_h: c_int,
        dst: *const *mut u8,
        dst_stride: *const c_int,
    ) -> c_int;

    pub fn swr_alloc_set_opts2(
        pswr: *mut *mut SwrContext,
        out_ch_layout: *const AvChannelLayout,
        out_sample_fmt: c_int,
        out_sample_rate: c_int,
        in_ch_layout: *const AvChannelLayout,
        in_sample_fmt: c_int,
        in_sample_rate: c_int,
        log_offset: c_int,
        log_ctx: *mut c_void,
    ) -> c_int;
    pub fn swr_init(ctx: *mut SwrContext) -> c_int;
    pub fn swr_free(ctx: *mut *mut SwrContext);
    pub fn swr_get_delay(ctx: *mut SwrContext, base: i64) -> i64;
    pub fn swr_convert(
        ctx: *mut SwrContext,
        out: *mut *mut u8,
        out_count: c_int,
        in_: *const *const u8,
        in_count: c_int,
    ) -> c_int;
}

pub fn av_err(err: c_int) -> String {
    let mut buffer = [0 as c_char; AV_ERROR_MAX_STRING_SIZE];
    unsafe {
        av_strerror(err, buffer.as_mut_ptr(), buffer.len());
    }
    let bytes: Vec<u8> = buffer
        .iter()
        .take_while(|&&byte| byte != 0)
        .map(|&byte| byte as u8)
        .collect();
    String::from_utf8_lossy(&bytes).into_owned()
}

pub fn zeroed_channel_layout() -> AvChannelLayout {
    AvChannelLayout {
        order: 0,
        nb_channels: 0,
        u: 0,
        opaque: ptr::null_mut(),
    }
}
