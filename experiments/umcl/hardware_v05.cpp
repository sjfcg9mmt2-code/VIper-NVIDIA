// Standalone UMCL hardware-backed prototype. Reuse validated V0.3 helpers.
#pragma push_macro("main")
#undef main
#define main umcl_v03_main
#include "hardware_v03.cpp"
#undef main
#pragma pop_macro("main")
#include <d3dcompiler.h>
#include <map>
#include <memory>
#include <limits>
#include <string>
#include <numeric>

static constexpr UINT64 MiB=1ULL<<20, Page=65536, AddressLimit=1ULL<<40;
static ComPtr<ID3D12Resource> make_buffer(ID3D12Device* d,UINT64 n,D3D12_HEAP_TYPE type,D3D12_RESOURCE_STATES state,bool uav=false){
 D3D12_HEAP_PROPERTIES hp{};hp.Type=type;hp.CreationNodeMask=hp.VisibleNodeMask=1;
 D3D12_RESOURCE_DESC rd{};rd.Dimension=D3D12_RESOURCE_DIMENSION_BUFFER;rd.Width=n;rd.Height=1;rd.DepthOrArraySize=1;rd.MipLevels=1;rd.SampleDesc.Count=1;rd.Layout=D3D12_TEXTURE_LAYOUT_ROW_MAJOR;rd.Flags=uav?D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS:D3D12_RESOURCE_FLAG_NONE;
 ComPtr<ID3D12Resource> r;CHECK(d->CreateCommittedResource(&hp,D3D12_HEAP_FLAG_NONE,&rd,state,nullptr,IID_PPV_ARGS(&r)));return r;
}
struct Mapped {
 ComPtr<ID3D12Resource> r;void* p=nullptr;bool cpu_writes;
 Mapped(ID3D12Device* d,UINT64 n,D3D12_HEAP_TYPE type,D3D12_RESOURCE_STATES state,bool writes):r(make_buffer(d,n,type,state)),cpu_writes(writes){D3D12_RANGE empty{0,0};CHECK(r->Map(0,writes?&empty:nullptr,&p));}
 ~Mapped(){if(p){D3D12_RANGE empty{0,0};r->Unmap(0,cpu_writes?nullptr:&empty);}}
 Mapped(const Mapped&)=delete;Mapped& operator=(const Mapped&)=delete;
};
struct Shader {
 ComPtr<ID3D12RootSignature> root;ComPtr<ID3D12PipelineState> pipeline;
 Shader(ID3D12Device* d){
  D3D12_ROOT_PARAMETER params[2]{};
  params[0].ParameterType=D3D12_ROOT_PARAMETER_TYPE_UAV;params[0].Descriptor.ShaderRegister=0;params[0].ShaderVisibility=D3D12_SHADER_VISIBILITY_ALL;
  params[1].ParameterType=D3D12_ROOT_PARAMETER_TYPE_32BIT_CONSTANTS;params[1].Constants.ShaderRegister=0;params[1].Constants.Num32BitValues=2;params[1].ShaderVisibility=D3D12_SHADER_VISIBILITY_ALL;
  D3D12_ROOT_SIGNATURE_DESC sig{};sig.NumParameters=2;sig.pParameters=params;
  ComPtr<ID3DBlob> blob,err;CHECK(D3D12SerializeRootSignature(&sig,D3D_ROOT_SIGNATURE_VERSION_1,&blob,&err));
  CHECK(d->CreateRootSignature(0,blob->GetBufferPointer(),blob->GetBufferSize(),IID_PPV_ARGS(&root)));
  static const char hlsl[]="RWByteAddressBuffer target:register(u0); cbuffer Args:register(b0){uint count;uint salt;} [numthreads(256,1,1)] void main(uint3 id:SV_DispatchThreadID){if(id.x<count){uint a=id.x*4;target.Store(a,target.Load(a)^salt^(id.x*2654435761u));}}";
  blob.Reset();err.Reset();
  HRESULT hr=D3DCompile(hlsl,sizeof(hlsl)-1,nullptr,nullptr,nullptr,"main","cs_5_0",D3DCOMPILE_OPTIMIZATION_LEVEL3,0,&blob,&err);
  if(FAILED(hr)&&err)std::fprintf(stderr,"%s\n",static_cast<const char*>(err->GetBufferPointer()));CHECK(hr);
  D3D12_COMPUTE_PIPELINE_STATE_DESC ps{};ps.pRootSignature=root.Get();ps.CS={blob->GetBufferPointer(),blob->GetBufferSize()};CHECK(d->CreateComputePipelineState(&ps,IID_PPV_ARGS(&pipeline)));
 }
 void run(Queue& q,ID3D12Resource* r,UINT64 n,uint32_t salt){
  UINT words=static_cast<UINT>(n/4);UINT args[2]={words,salt};
  q.l->SetPipelineState(pipeline.Get());q.l->SetComputeRootSignature(root.Get());
  q.l->SetComputeRootUnorderedAccessView(0,r->GetGPUVirtualAddress());q.l->SetComputeRoot32BitConstants(1,2,args,0);
  q.l->Dispatch((words+255)/256,1,1);
 }
};
static uint32_t seed_word(UINT64 id,size_t i){return uint32_t(id*0x9e3779b9ULL+i*0x85ebca6bULL);}
struct Block{
 UINT64 id,bytes;size_t refs=0;UINT64 age=0;bool gpu_authoritative=false;
 std::vector<uint32_t> cpu;std::vector<uint32_t> oracle;
 ComPtr<ID3D12Resource> gpu;
 Block(UINT64 i,UINT64 n):id(i),bytes(n),cpu(size_t(n/4)),oracle(size_t(n/4)){
  for(size_t k=0;k<cpu.size();++k)cpu[k]=oracle[k]=seed_word(i,k);
 }
};
struct Counters{UINT64 uploads=0,readbacks=0,migrations=0,evictions=0,dispatches=0,peak=0,checks=0;double write_ms=0,upload_ms=0,read_ms=0;};
struct Manager{
 ID3D12Device* d;IDXGIAdapter3* adapter;Queue copy,compute,direct;Shader shader;
 std::map<UINT64,std::shared_ptr<Block>> pages;std::map<UINT64,std::shared_ptr<Block>> physical;
 std::unique_ptr<Mapped> upload,readback;UINT64 chunk,cap,resident=0,clock=0;Counters stats;
 bool fast;
 Manager(ID3D12Device* dev,IDXGIAdapter3* a,UINT64 n,UINT64 budget_cap,bool f):d(dev),adapter(a),copy(d,D3D12_COMMAND_LIST_TYPE_COPY),compute(d,D3D12_COMMAND_LIST_TYPE_COMPUTE),direct(d,D3D12_COMMAND_LIST_TYPE_DIRECT),shader(d),chunk(n),cap(budget_cap),fast(f){
  D3D12_HEAP_TYPE type=D3D12_HEAP_TYPE_UPLOAD;
#if defined(UMCL_GPU_UPLOAD)
  if(fast)type=D3D12_HEAP_TYPE_GPU_UPLOAD;
#else
  fast=false;
#endif
  upload=std::make_unique<Mapped>(d,chunk,type,D3D12_RESOURCE_STATE_GENERIC_READ,true);
  readback=std::make_unique<Mapped>(d,chunk,D3D12_HEAP_TYPE_READBACK,D3D12_RESOURCE_STATE_COPY_DEST,false);
 }
 void add(UINT64 id,UINT64 va){
  if(physical.count(id)||va%Page||va>=AddressLimit||chunk>AddressLimit-va)throw std::runtime_error("bad allocation");
  for(UINT64 offset=0;offset<chunk;offset+=Page)if(pages.count(va+offset))throw std::runtime_error("mapping overlap");
  auto b=std::make_shared<Block>(id,chunk);physical.emplace(id,b);
  alias(id,va);
 }
 void alias(UINT64 id,UINT64 va){
  auto b=physical.at(id);if(va%Page||va>=AddressLimit||b->bytes>AddressLimit-va)throw std::runtime_error("bad alias");
  for(UINT64 off=0;off<b->bytes;off+=Page)if(pages.count(va+off))throw std::runtime_error("alias overlap");
  for(UINT64 off=0;off<b->bytes;off+=Page)pages.emplace(va+off,b);
  ++b->refs;
 }
 Block& resolve(UINT64 va){if(va>=AddressLimit)throw std::runtime_error("address bounds");auto it=pages.find(va/Page*Page);if(it==pages.end())throw std::runtime_error("unmapped guest page");return *it->second;}
 void check(Block& b){if(b.cpu!=b.oracle)throw std::runtime_error("canonical byte mismatch");++stats.checks;}
 void pull(Block& b){
  if(!b.gpu_authoritative){check(b);return;}
  auto start=Clock::now();
  // All prior work has completed. Buffers decay to COMMON at execution
  // boundaries; readback is permanently COPY_DEST.
  copy.begin();copy.l->CopyBufferRegion(readback->r.Get(),0,b.gpu.Get(),0,b.bytes);copy.submit();copy.wait();
  std::memcpy(b.cpu.data(),readback->p,size_t(b.bytes));b.gpu_authoritative=false;
  stats.readbacks+=b.bytes;stats.read_ms+=std::chrono::duration<double,std::milli>(Clock::now()-start).count();check(b);
 }
 void evict(Block& b){
  if(!b.gpu)return;
  pull(b);b.gpu.Reset();resident-=b.bytes;++stats.evictions;
 }
 UINT64 effective_cap(){
  auto m=budget(adapter);
  // Preserve at least 256 MiB of reported headroom, accounting for our
  // resident allocations already included in DXGI CurrentUsage.
  UINT64 free=m.Budget>m.CurrentUsage?m.Budget-m.CurrentUsage:0;
  UINT64 allowance=free>256*MiB?free-256*MiB:0;
  return std::min(cap,resident+allowance);
 }
 void room(UINT64 n,Block* protect){
  for(;;){
   UINT64 limit=effective_cap();
   if(n<=limit&&resident<=limit-n)return;
   Block* victim=nullptr;
   for(auto& kv:physical){auto& b=*kv.second;if(&b!=protect&&b.gpu&&(!victim||b.age<victim->age))victim=&b;}
   if(!victim)throw std::runtime_error("insufficient budget after eviction");
   evict(*victim);
  }
 }
 void push(Block& b){
  auto start=Clock::now();std::memcpy(upload->p,b.cpu.data(),size_t(b.bytes));auto written=Clock::now();
  copy.begin();copy.l->CopyBufferRegion(b.gpu.Get(),0,upload->r.Get(),0,b.bytes);copy.submit();copy.wait();
  auto finish=Clock::now();stats.write_ms+=std::chrono::duration<double,std::milli>(written-start).count();stats.upload_ms+=std::chrono::duration<double,std::milli>(finish-start).count();stats.uploads+=b.bytes;
 }
 void ensure(Block& b){
  b.age=++clock;if(b.gpu)return;
  room(b.bytes,&b);b.gpu=make_buffer(d,b.bytes,D3D12_HEAP_TYPE_DEFAULT,D3D12_RESOURCE_STATE_COMMON,true);resident+=b.bytes;stats.peak=std::max(stats.peak,resident);push(b);++stats.migrations;
 }
 void cpu_edit(UINT64 va,uint32_t value){
  auto& b=resolve(va);pull(b);b.cpu[0]=value;b.oracle[0]=value;
  if(b.gpu)push(b);b.age=++clock;
 }
 void gpu_edit(UINT64 va,uint32_t salt){
  auto& b=resolve(va);ensure(b);
  compute.begin();
  transition(compute.l.Get(),b.gpu.Get(),D3D12_RESOURCE_STATE_COMMON,D3D12_RESOURCE_STATE_UNORDERED_ACCESS);
  shader.run(compute,b.gpu.Get(),b.bytes,salt);
  transition(compute.l.Get(),b.gpu.Get(),D3D12_RESOURCE_STATE_UNORDERED_ACCESS,D3D12_RESOURCE_STATE_COMMON);
  compute.submit();compute.wait();
  b.gpu_authoritative=true;
  for(size_t i=0;i<b.oracle.size();++i)b.oracle[i]^=salt^(uint32_t(i)*2654435761u);
  ++stats.dispatches;
 }
 void verify(UINT64 va){pull(resolve(va));}
 void flush(){for(auto& kv:physical)evict(*kv.second);if(resident)throw std::runtime_error("resident leak");}
};
static uint64_t random_next(uint64_t& s){s^=s<<13;s^=s>>7;s^=s<<17;return s;}
static void run_case(ID3D12Device* d,IDXGIAdapter3* a,bool fast,bool stress){
 UINT64 n=4*MiB;unsigned blocks=stress?96:12,rounds=stress?768:72;UINT64 cap=(stress?256:32)*MiB;
 // Logical demand 1.5x resident cache. Physical process allocation remains
 // bounded; pressure is controlled by our explicit cache cap.
 Manager m(d,a,n,cap,fast);
 constexpr UINT64 Base=1ULL<<36,Alias=1ULL<<39;
 for(unsigned i=0;i<blocks;++i){m.add(i+1,Base+i*n);m.alias(i+1,Alias+i*n);}
 for(unsigned i=0;i<blocks;++i){if(&m.resolve(Base+i*n)!=&m.resolve(Alias+i*n))throw std::runtime_error("alias identity");}
 bool rejected=false;try{m.alias(1,Base);}catch(const std::runtime_error&){rejected=true;}if(!rejected)throw std::runtime_error("overlap accepted");
 rejected=false;try{m.resolve(0);}catch(const std::runtime_error&){rejected=true;}if(!rejected)throw std::runtime_error("missing page accepted");
 auto start=Clock::now();uint64_t seed=0x123456789abcdefULL;
 for(unsigned i=0;i<rounds;++i){
  unsigned j=i<blocks?i:unsigned(random_next(seed)%blocks);UINT64 va=Base+j*n,alias=Alias+j*n;
  if(i%5==0)m.cpu_edit(alias,uint32_t(random_next(seed)));
  m.gpu_edit(va,uint32_t(random_next(seed)));
  if(i%3==0)m.verify(alias);
 }
 m.flush();for(auto& kv:m.physical)m.check(*kv.second);
 auto seconds=std::chrono::duration<double>(Clock::now()-start).count();
 auto& s=m.stats;
 if(!s.evictions||!s.migrations||!s.dispatches||s.peak>cap)throw std::runtime_error("coverage gate");
 std::printf("PASS %s: logical=%llu MiB cap=%llu MiB peak=%llu MiB, dispatches=%llu checks=%llu migrations=%llu evictions=%llu\n",fast?"GPU upload":"staged",UINT64(blocks)*n/MiB,cap/MiB,s.peak/MiB,s.dispatches,s.checks,s.migrations,s.evictions);
 std::printf("bytes uploaded=%llu MiB readback=%llu MiB; CPU memcpy=%.3f ms incl. upload=%.3f ms readback=%.3f ms total=%.3f s\n",s.uploads/MiB,s.readbacks/MiB,s.write_ms,s.upload_ms,s.read_ms,seconds);
}
static void debug_errors(ID3D12Device* d){
 ComPtr<ID3D12InfoQueue> info;if(FAILED(d->QueryInterface(IID_PPV_ARGS(&info)))){std::puts("SKIP debug-message inspection");return;}
 UINT64 errors=0;for(UINT64 i=0;i<info->GetNumStoredMessages();++i){SIZE_T n=0;if(FAILED(info->GetMessage(i,nullptr,&n)))continue;std::vector<uint8_t> bytes(n);auto msg=reinterpret_cast<D3D12_MESSAGE*>(bytes.data());if(SUCCEEDED(info->GetMessage(i,msg,&n))&&(msg->Severity==D3D12_MESSAGE_SEVERITY_ERROR||msg->Severity==D3D12_MESSAGE_SEVERITY_CORRUPTION)){++errors;std::fprintf(stderr,"D3D12: %s\n",msg->pDescription);}}
 if(errors)throw std::runtime_error("debug validation errors");std::puts("PASS zero stored debug errors");
}
int main(int argc,char** argv){
 try{
 bool stress=argc>1&&std::strcmp(argv[1],"--stress")==0;
 ComPtr<ID3D12Debug> dbg;if(SUCCEEDED(D3D12GetDebugInterface(IID_PPV_ARGS(&dbg)))){dbg->EnableDebugLayer();std::puts("D3D12 debug enabled");}else std::puts("SKIP debug layer unavailable");
 ComPtr<IDXGIFactory4> factory;CHECK(CreateDXGIFactory2(0,IID_PPV_ARGS(&factory)));
 ComPtr<IDXGIAdapter1> adapter;ComPtr<ID3D12Device> d;
 for(UINT i=0;;++i){auto hr=factory->EnumAdapters1(i,&adapter);if(hr==DXGI_ERROR_NOT_FOUND)break;CHECK(hr);DXGI_ADAPTER_DESC1 desc{};CHECK(adapter->GetDesc1(&desc));if(!(desc.Flags&DXGI_ADAPTER_FLAG_SOFTWARE)&&SUCCEEDED(D3D12CreateDevice(adapter.Get(),D3D_FEATURE_LEVEL_11_0,IID_PPV_ARGS(&d)))){std::wprintf(L"Adapter: %ls\n",desc.Description);break;}adapter.Reset();}
 if(!d)throw std::runtime_error("no hardware adapter");ComPtr<IDXGIAdapter3> a;CHECK(adapter.As(&a));
 bool fast=false;
#if defined(UMCL_GPU_UPLOAD)
 D3D12_FEATURE_DATA_D3D12_OPTIONS16 opt{};if(SUCCEEDED(d->CheckFeatureSupport(D3D12_FEATURE_D3D12_OPTIONS16,&opt,sizeof(opt))))fast=opt.GPUUploadHeapSupported;
#endif
 report(a.Get(),"initial");run_case(d.Get(),a.Get(),false,stress);
 if(fast)run_case(d.Get(),a.Get(),true,stress);else std::puts("SKIP GPU upload path: capability or SDK unavailable");
 CHECK(d->GetDeviceRemovedReason());debug_errors(d.Get());report(a.Get(),"final");
 std::puts("COMPLETED V0.5 prototype; inspect PASS/SKIP; no live title integration");return 0;
 }catch(const std::exception& e){std::fprintf(stderr,"FAIL: %s\n",e.what());return 1;}
}
