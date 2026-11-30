#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <d3d12.h>
#include <dxgi1_4.h>
#include <wrl/client.h>
#include <cstdio>
#include <cstdint>
#include <vector>
#include <chrono>
#include <stdexcept>
#include <algorithm>
#include <cstring>
using Microsoft::WRL::ComPtr;
using Clock=std::chrono::steady_clock;
static void ck(HRESULT h,const char* where){if(FAILED(h)){std::fprintf(stderr,"%s: HRESULT 0x%08lx\n",where,(unsigned long)h);throw std::runtime_error(where);}}
#define CHECK(x) ck((x),#x)
struct Event{HANDLE h=CreateEventW(nullptr,FALSE,FALSE,nullptr); Event(){if(!h)throw std::runtime_error("CreateEvent");} ~Event(){CloseHandle(h);} Event(const Event&)=delete; Event& operator=(const Event&)=delete;};
struct Queue{
 ComPtr<ID3D12CommandQueue> q;ComPtr<ID3D12CommandAllocator> a;ComPtr<ID3D12GraphicsCommandList> l;ComPtr<ID3D12Fence> f;Event event; UINT64 value=0;
 Queue(ID3D12Device* d,D3D12_COMMAND_LIST_TYPE type){
 D3D12_COMMAND_QUEUE_DESC desc{};desc.Type=type;
 CHECK(d->CreateCommandQueue(&desc,IID_PPV_ARGS(&q)));
 CHECK(d->CreateCommandAllocator(type,IID_PPV_ARGS(&a)));
 CHECK(d->CreateCommandList(0,type,a.Get(),nullptr,IID_PPV_ARGS(&l)));
 CHECK(l->Close());CHECK(d->CreateFence(0,D3D12_FENCE_FLAG_NONE,IID_PPV_ARGS(&f)));
 }
 void begin(){wait();CHECK(a->Reset());CHECK(l->Reset(a.Get(),nullptr));}
 void submit(){CHECK(l->Close());ID3D12CommandList* lists[]={l.Get()};q->ExecuteCommandLists(1,lists);CHECK(q->Signal(f.Get(),++value));}
 void wait(){if(!value)return;auto done=f->GetCompletedValue();if(done==UINT64_MAX)throw std::runtime_error("device removed");if(done<value){CHECK(f->SetEventOnCompletion(value,event.h));if(WaitForSingleObject(event.h,30000)!=WAIT_OBJECT_0)throw std::runtime_error("GPU fence timeout");}if(f->GetCompletedValue()==UINT64_MAX)throw std::runtime_error("device removed");}
 void depend(Queue& other){CHECK(q->Wait(other.f.Get(),other.value));}
};
static ComPtr<ID3D12Resource> buffer(ID3D12Device* d,UINT64 bytes,D3D12_HEAP_TYPE type,D3D12_RESOURCE_STATES state){
 D3D12_HEAP_PROPERTIES hp{};hp.Type=type;hp.CreationNodeMask=1;hp.VisibleNodeMask=1;
 D3D12_RESOURCE_DESC rd{};rd.Dimension=D3D12_RESOURCE_DIMENSION_BUFFER;rd.Width=bytes;rd.Height=1;rd.DepthOrArraySize=1;rd.MipLevels=1;rd.SampleDesc.Count=1;rd.Layout=D3D12_TEXTURE_LAYOUT_ROW_MAJOR;
 ComPtr<ID3D12Resource> r;CHECK(d->CreateCommittedResource(&hp,D3D12_HEAP_FLAG_NONE,&rd,state,nullptr,IID_PPV_ARGS(&r)));return r;
}
static void transition(ID3D12GraphicsCommandList* l,ID3D12Resource* r,D3D12_RESOURCE_STATES before,D3D12_RESOURCE_STATES after){
 D3D12_RESOURCE_BARRIER b{};b.Type=D3D12_RESOURCE_BARRIER_TYPE_TRANSITION;b.Transition.pResource=r;b.Transition.StateBefore=before;b.Transition.StateAfter=after;b.Transition.Subresource=D3D12_RESOURCE_BARRIER_ALL_SUBRESOURCES;l->ResourceBarrier(1,&b);
}
static uint8_t pattern(size_t i,unsigned round){uint64_t x=uint64_t(i)*0x9e3779b97f4a7c15ULL+uint64_t(round)*0xbf58476d1ce4e5b9ULL;x^=x>>29;return uint8_t(x^(x>>32));}
static DXGI_QUERY_VIDEO_MEMORY_INFO budget(IDXGIAdapter3* a){DXGI_QUERY_VIDEO_MEMORY_INFO m{};CHECK(a->QueryVideoMemoryInfo(0,DXGI_MEMORY_SEGMENT_GROUP_LOCAL,&m));return m;}
static void report(IDXGIAdapter3* a,const char* label){
 for(auto seg:{DXGI_MEMORY_SEGMENT_GROUP_LOCAL,DXGI_MEMORY_SEGMENT_GROUP_NON_LOCAL}){DXGI_QUERY_VIDEO_MEMORY_INFO m{};if(SUCCEEDED(a->QueryVideoMemoryInfo(0,seg,&m)))std::printf("%s %s budget=%llu MiB usage=%llu MiB\n",label,seg==DXGI_MEMORY_SEGMENT_GROUP_LOCAL?"local":"nonlocal",m.Budget>>20,m.CurrentUsage>>20);}
}
static void roundtrip(ID3D12Device* d,Queue& copy,Queue& compute,Queue& direct,size_t n,unsigned rounds,D3D12_HEAP_TYPE upload_type){
 auto up=buffer(d,n,upload_type,D3D12_RESOURCE_STATE_GENERIC_READ);
 // COMMON permits promotion/decay on the COPY queue. Subsequent queues wait
 // explicitly on the preceding hardware fence before touching the resources.
 auto a=buffer(d,n,D3D12_HEAP_TYPE_DEFAULT,D3D12_RESOURCE_STATE_COMMON);
 auto b=buffer(d,n,D3D12_HEAP_TYPE_DEFAULT,D3D12_RESOURCE_STATE_COMMON);
 auto read=buffer(d,n,D3D12_HEAP_TYPE_READBACK,D3D12_RESOURCE_STATE_COPY_DEST);
 double seconds=0;std::vector<uint8_t> expected(n);
 for(unsigned r=0;r<rounds;++r){
  for(size_t i=0;i<n;++i)expected[i]=pattern(i,r);
  void* p=nullptr;D3D12_RANGE empty{0,0},all{0,n};CHECK(up->Map(0,&empty,&p));std::memcpy(p,expected.data(),n);up->Unmap(0,&all);
  auto start=Clock::now();
  copy.begin();copy.l->CopyBufferRegion(a.Get(),0,up.Get(),0,n);copy.submit();
  compute.begin();compute.depend(copy);compute.l->CopyBufferRegion(b.Get(),0,a.Get(),0,n);compute.submit();
  direct.begin();direct.depend(compute);direct.l->CopyBufferRegion(read.Get(),0,b.Get(),0,n);direct.submit();direct.wait();
  seconds+=std::chrono::duration<double>(Clock::now()-start).count();
  CHECK(read->Map(0,&all,&p));bool same=std::memcmp(p,expected.data(),n)==0;read->Unmap(0,&empty);
  if(!same)throw std::runtime_error("byte mismatch");
 }
 std::printf("PASS %s %zu bytes x %u; three-queue fenced roundtrip %.3f ms/round, aggregate copy %.2f GiB/s\n",upload_type==D3D12_HEAP_TYPE_UPLOAD?"staged":"GPU upload",n,rounds,seconds*1000/rounds,3.0*n*rounds/(1024.0*1024*1024)/seconds);
}
int main(int argc,char** argv){
 try{
 bool stress=argc>1 && std::strcmp(argv[1],"--stress")==0;
 ComPtr<ID3D12Debug> debug;bool debug_on=SUCCEEDED(D3D12GetDebugInterface(IID_PPV_ARGS(&debug)));if(debug_on)debug->EnableDebugLayer();
 std::printf("D3D12 debug layer: %s\n",debug_on?"enabled":"unavailable");
 ComPtr<IDXGIFactory4> factory;CHECK(CreateDXGIFactory2(0,IID_PPV_ARGS(&factory)));
 ComPtr<IDXGIAdapter1> adapter;ComPtr<ID3D12Device> device;
 for(UINT i=0;factory->EnumAdapters1(i,&adapter)!=DXGI_ERROR_NOT_FOUND;++i){DXGI_ADAPTER_DESC1 desc{};CHECK(adapter->GetDesc1(&desc));if(!(desc.Flags&DXGI_ADAPTER_FLAG_SOFTWARE)&&SUCCEEDED(D3D12CreateDevice(adapter.Get(),D3D_FEATURE_LEVEL_11_0,IID_PPV_ARGS(&device)))){std::wprintf(L"Adapter: %ls\n",desc.Description);break;}adapter.Reset();}
 if(!device)throw std::runtime_error("no hardware D3D12 adapter");
 ComPtr<IDXGIAdapter3> a3;CHECK(adapter.As(&a3));
 D3D12_FEATURE_DATA_ARCHITECTURE arch{};CHECK(device->CheckFeatureSupport(D3D12_FEATURE_ARCHITECTURE,&arch,sizeof(arch)));
 std::printf("UMA=%d CacheCoherentUMA=%d\n",arch.UMA,arch.CacheCoherentUMA);
 // OPTIONS16 requires a recent Windows SDK. Build remains compatible with
 // older SDKs; numeric feature IDs are deliberately not guessed.
 bool gpu_upload=false;
#if defined(UMCL_GPU_UPLOAD)
 D3D12_FEATURE_DATA_D3D12_OPTIONS16 opt{};if(SUCCEEDED(device->CheckFeatureSupport(D3D12_FEATURE_D3D12_OPTIONS16,&opt,sizeof(opt))))gpu_upload=opt.GPUUploadHeapSupported;
#endif
 std::printf("GPU upload heap: %s\n",gpu_upload?"supported":"not detected / SDK fallback");
 Queue copy(device.Get(),D3D12_COMMAND_LIST_TYPE_COPY),compute(device.Get(),D3D12_COMMAND_LIST_TYPE_COMPUTE),direct(device.Get(),D3D12_COMMAND_LIST_TYPE_DIRECT);
 report(a3.Get(),"initial");
 for(size_t n:{size_t(65536),size_t(4)<<20,size_t(32)<<20}){
  auto m=budget(a3.Get());if(m.Budget<=m.CurrentUsage || m.Budget-m.CurrentUsage<4*n){std::puts("SKIP insufficient local budget");continue;}
  roundtrip(device.Get(),copy,compute,direct,n,stress?32:4,D3D12_HEAP_TYPE_UPLOAD);
#if defined(UMCL_GPU_UPLOAD)
  if(gpu_upload)roundtrip(device.Get(),copy,compute,direct,n,stress?32:4,D3D12_HEAP_TYPE_GPU_UPLOAD);
#endif
 }
 if(stress){
  // Hold bounded default allocations, never deliberately exhaust the device.
  auto m=budget(a3.Get());UINT64 free=m.Budget>m.CurrentUsage?m.Budget-m.CurrentUsage:0;
  UINT64 cap=std::min<UINT64>(free/4,512ULL<<20);
  std::vector<ComPtr<ID3D12Resource>> held;
  for(UINT64 i=0;i+(16ULL<<20)<=cap;i+=16ULL<<20)held.push_back(buffer(device.Get(),16ULL<<20,D3D12_HEAP_TYPE_DEFAULT,D3D12_RESOURCE_STATE_COMMON));
  std::printf("pressure allocations: %zu x 16 MiB (allocation only)\n",held.size());report(a3.Get(),"pressure");
  auto now=budget(a3.Get());if(now.Budget>now.CurrentUsage && now.Budget-now.CurrentUsage>128ULL<<20)roundtrip(device.Get(),copy,compute,direct,4ULL<<20,64,D3D12_HEAP_TYPE_UPLOAD);
  else std::puts("SKIP pressure roundtrip: insufficient budget");
  held.clear();
 }
 CHECK(device->GetDeviceRemovedReason());
 ComPtr<ID3D12InfoQueue> info;if(SUCCEEDED(device.As(&info))){UINT64 errors=0;for(UINT64 i=0;i<info->GetNumStoredMessages();++i){SIZE_T size=0;if(FAILED(info->GetMessage(i,nullptr,&size)))continue;std::vector<uint8_t> bytes(size);auto msg=reinterpret_cast<D3D12_MESSAGE*>(bytes.data());if(SUCCEEDED(info->GetMessage(i,msg,&size))&&(msg->Severity==D3D12_MESSAGE_SEVERITY_ERROR||msg->Severity==D3D12_MESSAGE_SEVERITY_CORRUPTION)){++errors;std::fprintf(stderr,"D3D12: %s\n",msg->pDescription);}}if(errors)throw std::runtime_error("debug layer errors");}
 report(a3.Get(),"final");std::puts("COMPLETED: inspect PASS/SKIP lines; no shader execution or Xbox ABI tested");return 0;
 }catch(const std::exception& e){std::fprintf(stderr,"FAIL: %s\n",e.what());return 1;}
}
