#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <cmath>
#include <vector>
#include <chrono>
extern "C" {
#include <libavformat/avformat.h>
#include <libavcodec/avcodec.h>
#include <libavutil/opt.h>
#include <libavutil/imgutils.h>
#include <libavutil/channel_layout.h>
#include <libswscale/swscale.h>
#include <libswresample/swresample.h>
}
static double now_s(){ using namespace std::chrono; return duration<double>(steady_clock::now().time_since_epoch()).count(); }
int main(int argc, char** argv){
  const char* preset = argc>1?argv[1]:"veryfast";
  int W = argc>2?atoi(argv[2]):1920;
  int H = argc>3?atoi(argv[3]):1080;
  int N = argc>4?atoi(argv[4]):120;
  int threads = argc>5?atoi(argv[5]):0;
  const char* out = argc>6?argv[6]:"out.mkv";
  av_log_set_level(AV_LOG_ERROR);
  avformat_network_init();
  AVFormatContext* fmt=nullptr; avformat_alloc_output_context2(&fmt,nullptr,nullptr,out);
  if(!fmt){printf("alloc out fail\n");return 1;}
  const AVCodec* venc = avcodec_find_encoder_by_name("libx264");
  const AVCodec* aenc = avcodec_find_encoder(AV_CODEC_ID_AAC);
  printf("venc=%p aenc=%p\n",(void*)venc,(void*)aenc);
  if(!venc||!aenc) return 1;
  AVStream* vs = avformat_new_stream(fmt,nullptr);
  AVStream* as = avformat_new_stream(fmt,nullptr);
  AVCodecContext* vc = avcodec_alloc_context3(venc);
  vc->width=W; vc->height=H; vc->pix_fmt=AV_PIX_FMT_YUV420P; vc->time_base={1,60}; vc->framerate={60,1}; vc->gop_size=120; vc->max_b_frames=0;
  vc->flags |= AV_CODEC_FLAG_GLOBAL_HEADER;
  if(threads>0) vc->thread_count=threads;
  av_opt_set(vc->priv_data,"preset",preset,0);
  av_opt_set(vc->priv_data,"crf","20",0);
  av_opt_set(vc->priv_data,"tune","zerolatency",0);
  int r=avcodec_open2(vc,venc,nullptr); printf("vopen=%d\n",r); if(r<0)return 1;
  avcodec_parameters_from_context(vs->codecpar,vc); vs->time_base=vc->time_base;
  AVCodecContext* ac = avcodec_alloc_context3(aenc);
  ac->sample_rate=48000; av_channel_layout_default(&ac->ch_layout,2); ac->sample_fmt=AV_SAMPLE_FMT_FLTP; ac->bit_rate=192000; ac->time_base={1,48000};
  r=avcodec_open2(ac,aenc,nullptr); printf("aopen=%d\n",r); if(r<0)return 1;
  avcodec_parameters_from_context(as->codecpar,ac); as->time_base=ac->time_base;
  if(!(fmt->oformat->flags & AVFMT_NOFILE)){ r=avio_open(&fmt->pb,out,AVIO_FLAG_WRITE); printf("avio_open=%d\n",r); if(r<0)return 1; }
  AVDictionary* mopts=nullptr; if(strstr(out,".mp4")) av_dict_set(&mopts,"movflags","+faststart",0);
  r=avformat_write_header(fmt,&mopts); printf("write_header=%d\n",r); if(r<0)return 1;
  SwsContext* sws=sws_getContext(W,H,AV_PIX_FMT_BGRA,W,H,AV_PIX_FMT_YUV420P,SWS_BILINEAR,nullptr,nullptr,nullptr);
  std::vector<uint8_t> bgra((size_t)W*H*4);
  for(size_t i=0;i<(size_t)W*H;i++){ bgra[i*4]= (uint8_t)(i%W); bgra[i*4+1]=(uint8_t)(i/W); bgra[i*4+2]=(uint8_t)((i*7)&255); bgra[i*4+3]=255; }
  AVFrame* vf=av_frame_alloc(); vf->format=AV_PIX_FMT_YUV420P; vf->width=W; vf->height=H; av_frame_get_buffer(vf,0);
  AVFrame* af=av_frame_alloc(); af->format=AV_SAMPLE_FMT_FLTP; af->sample_rate=48000; av_channel_layout_default(&af->ch_layout,2); af->nb_samples=1024; av_frame_get_buffer(af,0);
  const uint8_t* src[1]={bgra.data()}; int srcs[1]={W*4};
  AVPacket* pkt=av_packet_alloc();
  double t0=now_s(); int npkt=0; double firstpkt=0;
  auto enc_video=[&](AVFrame* f){ int rr=avcodec_send_frame(vc,f); if(rr<0) printf("send_frame %d\n",rr); while(avcodec_receive_packet(vc,pkt)==0){ av_packet_rescale_ts(pkt,vc->time_base,vs->time_base); pkt->stream_index=vs->index; av_interleaved_write_frame(fmt,pkt); npkt++; if(firstpkt==0) firstpkt=now_s(); av_packet_unref(pkt);} };
  for(int i=0;i<N;i++){
    av_frame_make_writable(vf); sws_scale(sws,src,srcs,0,H,vf->data,vf->linesize); vf->pts=i;
    enc_video(vf);
  }
  double t1=now_s();
  for(int i=0;i<N*48000/60/1024;i++){ av_frame_make_writable(af); for(int c=0;c<2;c++){ float* p=(float*)af->data[c]; for(int j=0;j<1024;j++) p[j]=0.2f*sinf((float)(i*1024+j)*2*3.14159f*440/48000);} af->pts=i*1024; int rr=avcodec_send_frame(ac,af); while(avcodec_receive_packet(ac,pkt)==0){ av_packet_rescale_ts(pkt,ac->time_base,as->time_base); pkt->stream_index=as->index; av_interleaved_write_frame(fmt,pkt); av_packet_unref(pkt);} }
  enc_video(nullptr); avcodec_send_frame(ac,nullptr); while(avcodec_receive_packet(ac,pkt)==0){ av_packet_rescale_ts(pkt,ac->time_base,as->time_base); pkt->stream_index=as->index; av_interleaved_write_frame(fmt,pkt); av_packet_unref(pkt); }
  double t2=now_s();
  av_write_trailer(fmt); if(fmt->pb) avio_closep(&fmt->pb); avformat_free_context(fmt);
  printf("done preset=%s %dx%d frames=%d threads=%d video_time=%.2fs fps=%.1f total=%.2fs npkt=%d out=%s\n",preset,W,H,N,threads,t1-t0,N/(t1-t0),t2-t0,npkt,out);
  return 0;
}
