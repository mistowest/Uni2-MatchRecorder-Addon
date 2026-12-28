#define COBJMACROS
#include <windows.h>
#include <mmdeviceapi.h>
#include <audioclient.h>
#include <dsound.h>
#include <cstdio>
#include <cstring>
#include <cmath>
#include <vector>

static BYTE* g_lastBuf[8];
static IAudioRenderClient* g_clients[8];
static volatile LONG g_bytes=0;
static volatile LONG g_calls=0;
static volatile LONG g_gb=0, g_rb=0;
static float g_peak=0;
typedef HRESULT (STDMETHODCALLTYPE *GetBuffer_t)(IAudioRenderClient*, UINT32, BYTE**);
typedef HRESULT (STDMETHODCALLTYPE *ReleaseBuffer_t)(IAudioRenderClient*, UINT32, DWORD);
static GetBuffer_t orig_GetBuffer=nullptr;
static ReleaseBuffer_t orig_ReleaseBuffer=nullptr;

static HRESULT STDMETHODCALLTYPE hook_GetBuffer(IAudioRenderClient* self, UINT32 frames, BYTE** data){
  InterlockedIncrement(&g_gb);
  HRESULT hr = orig_GetBuffer(self, frames, data);
  if(SUCCEEDED(hr)){
    for(int i=0;i<8;i++) if(!g_clients[i] || g_clients[i]==self){ g_clients[i]=self; g_lastBuf[i]=*data; break; }
  }
  return hr;
}
static HRESULT STDMETHODCALLTYPE hook_ReleaseBuffer(IAudioRenderClient* self, UINT32 frames, DWORD flags){
  InterlockedIncrement(&g_rb);
  int idx=-1; for(int i=0;i<8;i++) if(g_clients[i]==self){ idx=i; break; }
  if(idx>=0 && !(flags & AUDCLNT_BUFFERFLAGS_SILENT)){
    BYTE* p=g_lastBuf[idx];
    float peak=0;
    const float* f=(const float*)p;
    for(UINT32 i=0;i<frames*2;i++){ float v=fabsf(f[i]); if(v>peak) peak=v; }
    if(peak>g_peak) g_peak=peak;
    InterlockedAdd(&g_bytes, frames*8);
    InterlockedIncrement(&g_calls);
  }
  return orig_ReleaseBuffer(self, frames, flags);
}

int main(){
  CoInitializeEx(nullptr, COINIT_MULTITHREADED);
  IMMDeviceEnumerator* en=nullptr;
  HRESULT hr=CoCreateInstance(__uuidof(MMDeviceEnumerator), nullptr, CLSCTX_ALL, __uuidof(IMMDeviceEnumerator), (void**)&en);
  printf("enum hr=0x%08lx en=%p\n", hr, (void*)en);
  if(FAILED(hr)) return 1;
  IMMDevice* dev=nullptr;
  hr=en->GetDefaultAudioEndpoint(eRender, eConsole, &dev);
  printf("endpoint hr=0x%08lx dev=%p\n", hr, (void*)dev);
  if(FAILED(hr)) return 1;
  IAudioClient* ac=nullptr;
  hr=dev->Activate(__uuidof(IAudioClient), CLSCTX_ALL, nullptr, (void**)&ac);
  printf("activate hr=0x%08lx ac=%p\n", hr, (void*)ac);
  if(FAILED(hr)) return 1;
  WAVEFORMATEX* wfx=nullptr;
  hr=ac->GetMixFormat(&wfx);
  printf("mixfmt hr=0x%08lx tag=%u ch=%u rate=%lu bits=%u block=%u\n", hr, wfx?wfx->wFormatTag:0, wfx?wfx->nChannels:0, wfx?wfx->nSamplesPerSec:0, wfx?wfx->wBitsPerSample:0, wfx?wfx->nBlockAlign:0);
  hr=ac->Initialize(AUDCLNT_SHAREMODE_SHARED, 0, 100000, 0, wfx, nullptr);
  printf("Initialize hr=0x%08lx\n", hr);
  IAudioRenderClient* rc=nullptr;
  hr=ac->GetService(__uuidof(IAudioRenderClient), (void**)&rc);
  printf("getservice hr=0x%08lx rc=%p\n", hr, (void*)rc);
  if(FAILED(hr)) return 1;
  void** vtbl=*(void***)rc;
  printf("vtbl=%p entries QI=%p AddRef=%p Release=%p GetBuffer=%p ReleaseBuffer=%p\n", (void*)vtbl, vtbl[0],vtbl[1],vtbl[2],vtbl[3],vtbl[4]);
  HMODULE mm=GetModuleHandleA("mmdevapi.dll");
  printf("mmdevapi base=%p\n", (void*)mm);
  // print protection info of vtbl page
  MEMORY_BASIC_INFORMATION mbi; VirtualQuery(vtbl,&mbi,sizeof(mbi));
  printf("vtbl protect=0x%lx\n", mbi.Protect);

  // Install hook
  DWORD oldp=0; VirtualProtect(vtbl, 5*sizeof(void*), PAGE_EXECUTE_READWRITE, &oldp);
  orig_GetBuffer=(GetBuffer_t)vtbl[3]; orig_ReleaseBuffer=(ReleaseBuffer_t)vtbl[4];
  vtbl[3]=(void*)&hook_GetBuffer; vtbl[4]=(void*)&hook_ReleaseBuffer;
  VirtualProtect(vtbl, 5*sizeof(void*), oldp, &oldp);
  rc->Release(); ac->Release(); dev->Release(); en->Release();
  printf("released dummy client; vtbl still at %p\n", (void*)vtbl);

  // Play via DirectSound8
  IDirectSound8* ds=nullptr;
  hr=DirectSoundCreate8(nullptr,&ds,nullptr);
  printf("DirectSoundCreate8 hr=0x%08lx ds=%p\n", hr, (void*)ds);
  if(SUCCEEDED(hr)){
    HWND hwnd=GetConsoleWindow();
    if(!hwnd) hwnd=CreateWindowA("STATIC","x",0,0,0,10,10,nullptr,nullptr,nullptr,nullptr);
    hr=ds->SetCooperativeLevel(hwnd, DSSCL_PRIORITY);
    printf("SetCoop hr=0x%08lx\n", hr);
    WAVEFORMATEX wf={WAVE_FORMAT_PCM,2,44100,44100*4,4,16,0};
    DSBUFFERDESC bd={}; bd.dwSize=sizeof(bd); bd.dwFlags=DSBCAPS_GLOBALFOCUS|DSBCAPS_GETCURRENTPOSITION2; bd.dwBufferBytes=44100*4; bd.lpwfxFormat=&wf;
    IDirectSoundBuffer* sb=nullptr;
    hr=ds->CreateSoundBuffer(&bd,&sb,nullptr);
    printf("CreateSoundBuffer hr=0x%08lx sb=%p\n", hr, (void*)sb);
    if(SUCCEEDED(hr)){
      void* p1=nullptr; DWORD b1=0; void* p2=nullptr; DWORD b2=0;
      hr=sb->Lock(0,bd.dwBufferBytes,&p1,&b1,&p2,&b2,0);
      if(SUCCEEDED(hr)){
        short* s=(short*)p1; for(DWORD i=0;i<b1/2;i++) s[i]=(short)(12000*sin(i*2*3.14159265*440/44100.0));
        sb->Unlock(p1,b1,p2,b2);
      }
      hr=sb->Play(0,0,DSBPLAY_LOOPING);
      printf("Play hr=0x%08lx\n", hr);
      Sleep(500);
      sb->Stop();
      sb->Release();
    }
    ds->Release();
  }
  Sleep(100);
  printf("RESULT gb=%ld rb=%ld bytes=%ld calls=%ld peak=%.4f\n", g_gb, g_rb, g_bytes, g_calls, g_peak);
  return 0;
}
