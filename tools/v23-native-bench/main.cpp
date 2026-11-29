// Standalone public D3D12 synthetic benchmark; no title or SDK assets.
#include <windows.h>
#include <d3d12.h>
#include <dxgi1_6.h>
#include <wrl/client.h>
#include <chrono>
#include <cstdio>
#include <cstring>
#include <vector>
#include <stdexcept>
#include <algorithm>
using Microsoft::WRL::ComPtr;
using Clock=std::chrono::steady_clock;
static void check(HRESULT hr,const char* what) {
    if(FAILED(hr)){std::fprintf(stderr,"%s: HRESULT 0x%08lx\n",what,(unsigned long)hr);throw std::runtime_error(what);}
}
static double ms(Clock::time_point t){return std::chrono::duration<double,std::milli>(Clock::now()-t).count();}
static ComPtr<ID3D12Resource> buffer(ID3D12Device* d, D3D12_HEAP_TYPE type, UINT64 size,D3D12_RESOURCE_STATES state){
    D3D12_HEAP_PROPERTIES hp{};hp.Type=type;hp.CreationNodeMask=1;hp.VisibleNodeMask=1;
    D3D12_RESOURCE_DESC rd{};rd.Dimension=D3D12_RESOURCE_DIMENSION_BUFFER;rd.Width=size;rd.Height=1;rd.DepthOrArraySize=1;rd.MipLevels=1;rd.SampleDesc.Count=1;rd.Layout=D3D12_TEXTURE_LAYOUT_ROW_MAJOR;
    ComPtr<ID3D12Resource> r;
    check(d->CreateCommittedResource(&hp,D3D12_HEAP_FLAG_NONE,&rd,state,nullptr,IID_PPV_ARGS(&r)),"buffer allocation");return r;
}
static void transition(ID3D12GraphicsCommandList* l,ID3D12Resource* r,D3D12_RESOURCE_STATES a,D3D12_RESOURCE_STATES b){
    D3D12_RESOURCE_BARRIER x{};x.Type=D3D12_RESOURCE_BARRIER_TYPE_TRANSITION;x.Transition.pResource=r;x.Transition.Subresource=D3D12_RESOURCE_BARRIER_ALL_SUBRESOURCES;x.Transition.StateBefore=a;x.Transition.StateAfter=b;l->ResourceBarrier(1,&x);
}
int main(){
 try {
    ComPtr<IDXGIFactory6> f;check(CreateDXGIFactory2(0,IID_PPV_ARGS(&f)),"factory");
    ComPtr<IDXGIAdapter1> a;ComPtr<ID3D12Device> d;
    for(UINT i=0;;++i){
        auto hr=f->EnumAdapterByGpuPreference(i,DXGI_GPU_PREFERENCE_HIGH_PERFORMANCE,IID_PPV_ARGS(&a));
        if(hr==DXGI_ERROR_NOT_FOUND)break;check(hr,"adapter enumeration");
        DXGI_ADAPTER_DESC1 desc{};check(a->GetDesc1(&desc),"adapter description");
        if(desc.Flags&DXGI_ADAPTER_FLAG_SOFTWARE)continue;
        if(SUCCEEDED(D3D12CreateDevice(a.Get(),D3D_FEATURE_LEVEL_12_0,IID_PPV_ARGS(&d)))){std::printf("adapter_vendor=0x%x device=0x%x dedicated_bytes=%llu\n",desc.VendorId,desc.DeviceId,(unsigned long long)desc.DedicatedVideoMemory);break;}
    }
    if(!d)throw std::runtime_error("no hardware D3D12 device");
    D3D12_FEATURE_DATA_D3D12_OPTIONS12 o12{};
    HRESULT h12=d->CheckFeatureSupport(D3D12_FEATURE_D3D12_OPTIONS12,&o12,sizeof(o12));
    D3D12_FEATURE_DATA_D3D12_OPTIONS16 o16{};
    HRESULT h16=d->CheckFeatureSupport(D3D12_FEATURE_D3D12_OPTIONS16,&o16,sizeof(o16));
    bool gpu=SUCCEEDED(h16)&&o16.GPUUploadHeapSupported;
    std::printf("enhanced_barriers=%d query_hr=0x%08lx\n",SUCCEEDED(h12)&&o12.EnhancedBarriersSupported,(unsigned long)h12);
    std::printf("gpu_upload=%d query_hr=0x%08lx\n",gpu,(unsigned long)h16);
    D3D12_COMMAND_QUEUE_DESC qd{};qd.Type=D3D12_COMMAND_LIST_TYPE_DIRECT;
    ComPtr<ID3D12CommandQueue> q;check(d->CreateCommandQueue(&qd,IID_PPV_ARGS(&q)),"queue");
    ComPtr<ID3D12CommandAllocator> al;check(d->CreateCommandAllocator(qd.Type,IID_PPV_ARGS(&al)),"allocator");
    ComPtr<ID3D12GraphicsCommandList> l;check(d->CreateCommandList(0,qd.Type,al.Get(),nullptr,IID_PPV_ARGS(&l)),"list");check(l->Close(),"close initial");
    ComPtr<ID3D12Fence> fence;check(d->CreateFence(0,D3D12_FENCE_FLAG_NONE,IID_PPV_ARGS(&fence)),"fence");
    UINT64 serial=0;
    for(UINT64 n:{UINT64(1)<<20,UINT64(16)<<20,UINT64(64)<<20}){
      std::vector<unsigned char> data(size_t(n),0);
      for(size_t j=0;j<data.size();++j)data[j]=static_cast<unsigned char>((j*31)^(j>>9));
      auto staging=buffer(d.Get(),D3D12_HEAP_TYPE_UPLOAD,n,D3D12_RESOURCE_STATE_GENERIC_READ);
      auto target=buffer(d.Get(),D3D12_HEAP_TYPE_DEFAULT,n,D3D12_RESOURCE_STATE_COPY_DEST);
      auto read=buffer(d.Get(),D3D12_HEAP_TYPE_READBACK,n,D3D12_RESOURCE_STATE_COPY_DEST);
      ComPtr<ID3D12Resource> direct;
      if(gpu)direct=buffer(d.Get(),D3D12_HEAP_TYPE_GPU_UPLOAD,n,D3D12_RESOURCE_STATE_GENERIC_READ);
      std::vector<double> samples[2];
      for(int iteration=0;iteration<7;++iteration){
       for(int turn=0;turn<(gpu?2:1);++turn){
        int mode=gpu?(turn+iteration)%2:0;
        auto src=mode?direct.Get():staging.Get();
        data[0]=static_cast<unsigned char>(iteration*2+mode);
        void* p=nullptr;D3D12_RANGE empty{0,0};
        auto begin=Clock::now();
        check(src->Map(0,&empty,&p),"upload map");std::memcpy(p,data.data(),size_t(n));D3D12_RANGE written{0,SIZE_T(n)};src->Unmap(0,&written);
        double write_ms=ms(begin);
        check(al->Reset(),"allocator reset");check(l->Reset(al.Get(),nullptr),"list reset");
        if(mode){l->CopyBufferRegion(read.Get(),0,src,0,n);}
        else{
          l->CopyBufferRegion(target.Get(),0,src,0,n);
          transition(l.Get(),target.Get(),D3D12_RESOURCE_STATE_COPY_DEST,D3D12_RESOURCE_STATE_COPY_SOURCE);
          l->CopyBufferRegion(read.Get(),0,target.Get(),0,n);
          transition(l.Get(),target.Get(),D3D12_RESOURCE_STATE_COPY_SOURCE,D3D12_RESOURCE_STATE_COPY_DEST);
        }
        check(l->Close(),"close");ID3D12CommandList* lists[]={l.Get()};q->ExecuteCommandLists(1,lists);
        check(q->Signal(fence.Get(),++serial),"signal");
        // Null event is the documented blocking wait. Each iteration retires before reuse.
        check(fence->SetEventOnCompletion(serial,nullptr),"wait");
        check(d->GetDeviceRemovedReason(),"device status");
        double total=ms(begin);
        D3D12_RANGE range{0,SIZE_T(n)};check(read->Map(0,&range,&p),"validation map");
        bool ok=std::memcmp(p,data.data(),size_t(n))==0;read->Unmap(0,&empty);
        std::printf("bytes=%llu mode=%s iteration=%d warmup=%d write_ms=%.3f transfer_and_wait_ms=%.3f validated=%d\n",(unsigned long long)n,mode?"gpu_upload":"staging",iteration,iteration<2,write_ms,total,ok);
        if(!ok)throw std::runtime_error("byte validation failed");
        if(iteration>=2)samples[mode].push_back(total);
       }
      }
      for(int m=0;m<(gpu?2:1);++m){auto& s=samples[m];std::sort(s.begin(),s.end());std::printf("summary bytes=%llu mode=%s median_ms=%.3f min_ms=%.3f max_ms=%.3f\n",(unsigned long long)n,m?"gpu_upload":"staging",s[s.size()/2],s.front(),s.back());}
    }
    return 0;
 } catch(const std::exception& e){std::fprintf(stderr,"FAILED: %s\n",e.what());return 1;}
}
