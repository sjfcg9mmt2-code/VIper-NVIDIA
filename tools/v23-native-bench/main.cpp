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
#ifdef V23_D3D12MA
#include "D3D12MemAlloc.h"
#endif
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
static void enhanced_copy_barrier(ID3D12GraphicsCommandList7* l,ID3D12Resource* r){
    D3D12_BUFFER_BARRIER b{};
    b.SyncBefore=D3D12_BARRIER_SYNC_COPY;b.SyncAfter=D3D12_BARRIER_SYNC_COPY;
    b.AccessBefore=D3D12_BARRIER_ACCESS_COPY_DEST;b.AccessAfter=D3D12_BARRIER_ACCESS_COPY_SOURCE;
    b.pResource=r;b.Offset=0;b.Size=UINT64_MAX;
    D3D12_BARRIER_GROUP group{};group.Type=D3D12_BARRIER_TYPE_BUFFER;group.NumBarriers=1;group.pBufferBarriers=&b;
    l->Barrier(1,&group);
}
#ifdef V23_D3D12MA
// Allocation references must outlive the resources they back.
struct AllocationRef {
    D3D12MA::Allocation* p=nullptr;
    AllocationRef()=default;
    AllocationRef(const AllocationRef&)=delete;
    AllocationRef& operator=(const AllocationRef&)=delete;
    ~AllocationRef(){if(p)p->Release();}
};
struct AllocatorRef {
    D3D12MA::Allocator* p=nullptr;
    ~AllocatorRef(){if(p)p->Release();}
};
#endif
static void allocation_bench(ID3D12Device* d, IDXGIAdapter* adapter){
    constexpr UINT count=128;
    constexpr UINT64 size=256ull*1024;
    D3D12_RESOURCE_DESC rd{};rd.Dimension=D3D12_RESOURCE_DIMENSION_BUFFER;rd.Width=size;rd.Height=1;rd.DepthOrArraySize=1;rd.MipLevels=1;rd.SampleDesc.Count=1;rd.Layout=D3D12_TEXTURE_LAYOUT_ROW_MAJOR;
    auto info=d->GetResourceAllocationInfo(0,1,&rd);
    if(info.SizeInBytes==UINT64_MAX || info.SizeInBytes==0 || info.Alignment==0 || info.SizeInBytes%info.Alignment!=0 || info.SizeInBytes>UINT64_MAX/count)throw std::runtime_error("invalid allocation info");
    D3D12_HEAP_DESC hd{};hd.SizeInBytes=info.SizeInBytes*count;hd.Properties.Type=D3D12_HEAP_TYPE_DEFAULT;hd.Properties.CreationNodeMask=1;hd.Properties.VisibleNodeMask=1;hd.Flags=D3D12_HEAP_FLAG_ALLOW_ONLY_BUFFERS;
    int modes=2;
#ifdef V23_D3D12MA
    modes=3;
    AllocatorRef allocator;
    D3D12MA::ALLOCATOR_DESC desc{};desc.pDevice=d;desc.pAdapter=adapter;
    auto init=Clock::now();
    check(D3D12MA::CreateAllocator(&desc,&allocator.p),"D3D12MA allocator initialization");
    std::printf("d3d12ma_init_ms=%.3f\n",ms(init));
#else
    (void)adapter;
#endif
    const char* names[]={"committed","placed","d3d12ma"};
    std::vector<double> times[3];
    for(int i=0;i<7;++i)for(int turn=0;turn<modes;++turn){
        int mode=(turn+i)%modes;
        ComPtr<ID3D12Heap> heap;
#ifdef V23_D3D12MA
        std::vector<AllocationRef> backing(mode==2?count:0);
#endif
        std::vector<ComPtr<ID3D12Resource>> resources(count);
        auto start=Clock::now();
        if(mode==1)check(d->CreateHeap(&hd,IID_PPV_ARGS(&heap)),"placed backing heap");
        for(UINT j=0;j<count;++j){
#ifdef V23_D3D12MA
            if(mode==2){
                D3D12MA::ALLOCATION_DESC ad{};ad.HeapType=D3D12_HEAP_TYPE_DEFAULT;
                check(allocator.p->CreateResource(&ad,&rd,D3D12_RESOURCE_STATE_COMMON,nullptr,&backing[j].p,IID_PPV_ARGS(&resources[j])),"D3D12MA resource");
            }else
#endif
            if(mode==1)check(d->CreatePlacedResource(heap.Get(),info.SizeInBytes*j,&rd,D3D12_RESOURCE_STATE_COMMON,nullptr,IID_PPV_ARGS(&resources[j])),"placed resource");
            else check(d->CreateCommittedResource(&hd.Properties,D3D12_HEAP_FLAG_NONE,&rd,D3D12_RESOURCE_STATE_COMMON,nullptr,IID_PPV_ARGS(&resources[j])),"committed resource");
        }
        double create=ms(start);
        auto release=Clock::now();resources.clear();
#ifdef V23_D3D12MA
        backing.clear();
#endif
        heap.Reset();double destroy=ms(release);
        std::printf("allocation mode=%s count=%u logical_bytes=%llu iteration=%d warmup=%d create_ms=%.3f release_ms=%.3f\n",names[mode],count,(unsigned long long)(size*count),i,i<2,create,destroy);
        if(i>=2)times[mode].push_back(create);
    }
    for(int mode=0;mode<modes;++mode){auto& v=times[mode];std::sort(v.begin(),v.end());std::printf("allocation_summary mode=%s median_create_ms=%.3f min_ms=%.3f max_ms=%.3f\n",names[mode],v[v.size()/2],v.front(),v.back());}
}
int main(int argc,char** argv){
 try {
    bool transfers=true,allocations=true;
    if(argc>2)throw std::runtime_error("usage: native-bench [--transfer|--allocation]");
    if(argc==2){
        if(std::strcmp(argv[1],"--transfer")==0)allocations=false;
        else if(std::strcmp(argv[1],"--allocation")==0)transfers=false;
        else throw std::runtime_error("usage: native-bench [--transfer|--allocation]");
    }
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
    if(allocations)allocation_bench(d.Get(),a.Get());
    if(!transfers)return 0;
    D3D12_COMMAND_QUEUE_DESC qd{};qd.Type=D3D12_COMMAND_LIST_TYPE_DIRECT;
    ComPtr<ID3D12CommandQueue> q;check(d->CreateCommandQueue(&qd,IID_PPV_ARGS(&q)),"queue");
    ComPtr<ID3D12CommandAllocator> al;check(d->CreateCommandAllocator(qd.Type,IID_PPV_ARGS(&al)),"allocator");
    ComPtr<ID3D12GraphicsCommandList> l;check(d->CreateCommandList(0,qd.Type,al.Get(),nullptr,IID_PPV_ARGS(&l)),"list");check(l->Close(),"close initial");
    ComPtr<ID3D12Fence> fence;check(d->CreateFence(0,D3D12_FENCE_FLAG_NONE,IID_PPV_ARGS(&fence)),"fence");
    ComPtr<ID3D12GraphicsCommandList7> l7;
    bool enhanced=SUCCEEDED(h12)&&o12.EnhancedBarriersSupported&&SUCCEEDED(l.As(&l7));
    std::printf("enhanced_execution_available=%d\n",enhanced);
    D3D12_QUERY_HEAP_DESC qh{};qh.Type=D3D12_QUERY_HEAP_TYPE_TIMESTAMP;qh.Count=2;
    ComPtr<ID3D12QueryHeap> timestamps;check(d->CreateQueryHeap(&qh,IID_PPV_ARGS(&timestamps)),"timestamp heap");
    UINT64 frequency=0;check(q->GetTimestampFrequency(&frequency),"timestamp frequency");
    if(!frequency)throw std::runtime_error("zero timestamp frequency");
    auto query_read=buffer(d.Get(),D3D12_HEAP_TYPE_READBACK,16,D3D12_RESOURCE_STATE_COPY_DEST);
    UINT64 serial=0;
    for(UINT64 n:{UINT64(1)<<20,UINT64(16)<<20,UINT64(64)<<20}){
      std::vector<unsigned char> data(size_t(n),0);
      for(size_t j=0;j<data.size();++j)data[j]=static_cast<unsigned char>((j*31)^(j>>9));
      auto staging=buffer(d.Get(),D3D12_HEAP_TYPE_UPLOAD,n,D3D12_RESOURCE_STATE_GENERIC_READ);
      auto target=buffer(d.Get(),D3D12_HEAP_TYPE_DEFAULT,n,D3D12_RESOURCE_STATE_COMMON);
      ComPtr<ID3D12Resource> enhanced_target;
      if(enhanced)enhanced_target=buffer(d.Get(),D3D12_HEAP_TYPE_DEFAULT,n,D3D12_RESOURCE_STATE_COMMON);
      auto read=buffer(d.Get(),D3D12_HEAP_TYPE_READBACK,n,D3D12_RESOURCE_STATE_COPY_DEST);
      ComPtr<ID3D12Resource> direct;
      if(gpu)direct=buffer(d.Get(),D3D12_HEAP_TYPE_GPU_UPLOAD,n,D3D12_RESOURCE_STATE_GENERIC_READ);
      std::vector<double> samples[3],gpu_samples[3];
      std::vector<int> modes{0};if(gpu)modes.push_back(1);if(enhanced)modes.push_back(2);
      const char* names[]={"staging_legacy","gpu_upload","staging_enhanced"};
      for(int iteration=0;iteration<7;++iteration){
       for(size_t turn=0;turn<modes.size();++turn){
        int mode=modes[(turn+iteration)%modes.size()];
        auto src=mode==1?direct.Get():staging.Get();
        data[0]=static_cast<unsigned char>(iteration*2+mode);
        void* p=nullptr;D3D12_RANGE empty{0,0};
        auto begin=Clock::now();
        check(src->Map(0,&empty,&p),"upload map");std::memcpy(p,data.data(),size_t(n));D3D12_RANGE written{0,SIZE_T(n)};src->Unmap(0,&written);
        double write_ms=ms(begin);
        check(al->Reset(),"allocator reset");check(l->Reset(al.Get(),nullptr),"list reset");
        l->EndQuery(timestamps.Get(),D3D12_QUERY_TYPE_TIMESTAMP,0);
        if(mode==1){l->CopyBufferRegion(read.Get(),0,src,0,n);}
        else{
          auto dest=mode==2?enhanced_target.Get():target.Get();
          l->CopyBufferRegion(dest,0,src,0,n);
          if(mode==2)enhanced_copy_barrier(l7.Get(),dest);
          else transition(l.Get(),dest,D3D12_RESOURCE_STATE_COPY_DEST,D3D12_RESOURCE_STATE_COPY_SOURCE);
          l->CopyBufferRegion(read.Get(),0,dest,0,n);
          // Legacy buffers decay to COMMON after execution; enhanced buffers
          // have no layout transition. Fence completion precedes next reuse.
        }
        l->EndQuery(timestamps.Get(),D3D12_QUERY_TYPE_TIMESTAMP,1);
        l->ResolveQueryData(timestamps.Get(),D3D12_QUERY_TYPE_TIMESTAMP,0,2,query_read.Get(),0);
        check(l->Close(),"close");ID3D12CommandList* lists[]={l.Get()};q->ExecuteCommandLists(1,lists);
        check(q->Signal(fence.Get(),++serial),"signal");
        // Null event is the documented blocking wait. Each iteration retires before reuse.
        check(fence->SetEventOnCompletion(serial,nullptr),"wait");
        check(d->GetDeviceRemovedReason(),"device status");
        double total=ms(begin);
        D3D12_RANGE range{0,SIZE_T(n)};check(read->Map(0,&range,&p),"validation map");
        bool ok=std::memcmp(p,data.data(),size_t(n))==0;read->Unmap(0,&empty);
        D3D12_RANGE qr{0,16};check(query_read->Map(0,&qr,&p),"timestamp map");
        UINT64 ticks[2];std::memcpy(ticks,p,sizeof(ticks));query_read->Unmap(0,&empty);
        if(ticks[1]<ticks[0])throw std::runtime_error("nonmonotonic timestamps");
        double gpu_ms=1000.0*double(ticks[1]-ticks[0])/double(frequency);
        std::printf("bytes=%llu mode=%s iteration=%d warmup=%d write_ms=%.3f transfer_and_wait_ms=%.3f gpu_ms=%.3f validated=%d\n",(unsigned long long)n,names[mode],iteration,iteration<2,write_ms,total,gpu_ms,ok);
        if(!ok)throw std::runtime_error("byte validation failed");
        if(iteration>=2){samples[mode].push_back(total);gpu_samples[mode].push_back(gpu_ms);}
       }
      }
      for(int m:modes){auto& s=samples[m];auto& g=gpu_samples[m];std::sort(s.begin(),s.end());std::sort(g.begin(),g.end());std::printf("summary bytes=%llu mode=%s median_ms=%.3f min_ms=%.3f max_ms=%.3f gpu_median_ms=%.3f\n",(unsigned long long)n,names[m],s[s.size()/2],s.front(),s.back(),g[g.size()/2]);}
    }
    return 0;
 } catch(const std::exception& e){std::fprintf(stderr,"FAILED: %s\n",e.what());return 1;}
}
