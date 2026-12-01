// V27 stage 2 hardware validation: persistent pooled D3D12 buffers,
// subrange uploads, compute-written backing and exact readback verification.
// This is a hardware harness, not a live title backend.
#define main umcl_v05_main
#include "hardware_v05.cpp"
#undef main

struct PoolFlight {
    Queue upload_q, compute_q, download_q;
    Mapped upload, download;
    ComPtr<ID3D12Resource> backing;
    std::vector<uint32_t> expected;
    UINT64 uploaded=0, downloaded=0, patches=0, completed=0;
    bool pending=false;
    PoolFlight(ID3D12Device* d, UINT64 bytes, D3D12_HEAP_TYPE upload_type):
        upload_q(d,D3D12_COMMAND_LIST_TYPE_COPY),
        compute_q(d,D3D12_COMMAND_LIST_TYPE_COMPUTE),
        download_q(d,D3D12_COMMAND_LIST_TYPE_COPY),
        upload(d,bytes,upload_type,D3D12_RESOURCE_STATE_GENERIC_READ,true),
        download(d,bytes,D3D12_HEAP_TYPE_READBACK,D3D12_RESOURCE_STATE_COPY_DEST,false),
        backing(make_buffer(d,bytes,D3D12_HEAP_TYPE_DEFAULT,D3D12_RESOURCE_STATE_COMMON,true)),
        expected(size_t(bytes/4)) {}
    void submit(Shader& shader, unsigned round, unsigned lane, uint64_t& seed) {
        if(pending)throw std::runtime_error("pool staging reuse before retirement");
        const UINT64 bytes=UINT64(expected.size())*4;
        upload_q.begin();
        if(round==0){
            for(size_t i=0;i<expected.size();++i)expected[i]=seed_word(lane+1,i);
            std::memcpy(upload.p,expected.data(),size_t(bytes));
            upload_q.l->CopyBufferRegion(backing.Get(),0,upload.r.Get(),0,bytes);
            uploaded+=bytes;
        }else{
            // Disjoint page slots, with gaps and guard bytes between dirty runs.
            // No staging bytes outside the copied ranges are required to be valid.
            unsigned pages=unsigned(bytes/Page);
            unsigned first=unsigned(random_next(seed)%pages);
            for(unsigned k=0;k<4;++k){
                unsigned page=(first+k*(pages/4))%pages;
                unsigned offset=unsigned(random_next(seed)%(Page/4-1024));
                unsigned words=1+unsigned(random_next(seed)%1024);
                size_t word=size_t(page)*(Page/4)+offset;
                for(unsigned j=0;j<words;++j)expected[word+j]=uint32_t(random_next(seed));
                auto* dst=static_cast<uint8_t*>(upload.p)+word*4;
                std::memcpy(dst,expected.data()+word,size_t(words)*4);
                upload_q.l->CopyBufferRegion(backing.Get(),UINT64(word)*4,
                    upload.r.Get(),UINT64(word)*4,UINT64(words)*4);
                uploaded+=UINT64(words)*4;++patches;
            }
        }
        upload_q.submit();
        // The compute shader actually changes every word in the device backing.
        // Next round's partial writes must preserve the GPU-written bytes elsewhere.
        compute_q.begin();compute_q.depend(upload_q);
        transition(compute_q.l.Get(),backing.Get(),D3D12_RESOURCE_STATE_COMMON,D3D12_RESOURCE_STATE_UNORDERED_ACCESS);
        uint32_t salt=uint32_t(random_next(seed));
        shader.run(compute_q,backing.Get(),bytes,salt);
        transition(compute_q.l.Get(),backing.Get(),D3D12_RESOURCE_STATE_UNORDERED_ACCESS,D3D12_RESOURCE_STATE_COMMON);
        compute_q.submit();
        download_q.begin();download_q.depend(compute_q);
        download_q.l->CopyBufferRegion(download.r.Get(),0,backing.Get(),0,bytes);
        download_q.submit();
        for(size_t i=0;i<expected.size();++i)expected[i]^=salt^(uint32_t(i)*2654435761u);
        downloaded+=bytes;pending=true;
    }
    void collect(){
        if(!pending)throw std::runtime_error("no submitted pool flight");
        download_q.wait();
        if(std::memcmp(download.p,expected.data(),expected.size()*4)!=0){
            const auto* actual=static_cast<const uint32_t*>(download.p);
            for(size_t i=0;i<expected.size();++i)if(actual[i]!=expected[i]){
                std::fprintf(stderr,"mismatch at byte %zu expected %08x got %08x\n",i*4,
                    unsigned(expected[i]),unsigned(actual[i]));break;
            }
            throw std::runtime_error("V27 pooled partial-write byte integrity");
        }
        pending=false;++completed;
    }
};
static void require_budget(IDXGIAdapter3* a,UINT64 local_extra,UINT64 nonlocal_extra){
    for(auto seg:{DXGI_MEMORY_SEGMENT_GROUP_LOCAL,DXGI_MEMORY_SEGMENT_GROUP_NON_LOCAL}){
        DXGI_QUERY_VIDEO_MEMORY_INFO m{};CHECK(a->QueryVideoMemoryInfo(0,seg,&m));
        UINT64 extra=seg==DXGI_MEMORY_SEGMENT_GROUP_LOCAL?local_extra:nonlocal_extra;
        if(m.Budget<m.CurrentUsage || m.Budget-m.CurrentUsage<extra+128*MiB)
            throw std::runtime_error("V27 insufficient safe memory budget");
    }
}
static void pool_case(ID3D12Device* d,IDXGIAdapter3* a,D3D12_HEAP_TYPE type,bool stress){
    constexpr unsigned lanes=4;
    unsigned rounds=stress?256:64;
    const UINT64 bytes=stress?16*MiB:4*MiB;
    // Conservatively account for every backing, upload, readback and driver overhead.
    // On discrete devices local and nonlocal budget samples are independent.
    require_budget(a,3*lanes*bytes,3*lanes*bytes);
    Shader shader(d);
    std::vector<std::unique_ptr<PoolFlight>> pools;
    for(unsigned i=0;i<lanes;++i)pools.push_back(std::make_unique<PoolFlight>(d,bytes,type));
    uint64_t seed=0x123456789abcdefULL;
    auto start=Clock::now();
    for(unsigned r=0;r<rounds;++r){
        if(r%16==0)require_budget(a,0,0);
        for(unsigned i=0;i<lanes;++i)pools[i]->submit(shader,r,i,seed);
        // Independent lanes are submitted without a CPU wait between them.
        // Verify in varying order to exercise fence identity and slot retirement.
        unsigned first=unsigned(random_next(seed)%lanes);
        for(unsigned i=0;i<lanes;++i)pools[(first+i)%lanes]->collect();
    }
    UINT64 up=0,down=0,patch=0,done=0;
    for(auto& p:pools){up+=p->uploaded;down+=p->downloaded;patch+=p->patches;done+=p->completed;}
    if(done!=UINT64(lanes)*rounds || patch!=UINT64(lanes)*(rounds-1)*4 || up>=down)
        throw std::runtime_error("V27 coverage gate");
    CHECK(d->GetDeviceRemovedReason());
    double seconds=std::chrono::duration<double>(Clock::now()-start).count();
    std::printf("PASS V27 %s pooled backing: %llu flights, %llu partial spans, %llu bytes uploaded, %llu bytes verified, %.3f s\n",
      type==D3D12_HEAP_TYPE_UPLOAD?"staged":"GPU upload",done,patch,up,down,seconds);
}
// Compare fresh committed GPU backing against fixed reusable slots.
// Same copy/compute/copy workload, payload, fences, and verification in
// both arms. The pool retains whole resources, not overlapping placed
// resources; no aliasing barriers or title descriptor lifetime are implied.
static void allocation_case(ID3D12Device* d,IDXGIAdapter3* a,bool reuse){
    constexpr unsigned lanes=4, rounds=64;
    const UINT64 bytes=256*1024;
    require_budget(a,3*lanes*bytes,3*lanes*bytes);
    Shader shader(d);
    std::vector<std::unique_ptr<PoolFlight>> slots;
    for(unsigned i=0;i<lanes;++i)slots.push_back(std::make_unique<PoolFlight>(d,bytes,D3D12_HEAP_TYPE_UPLOAD));
    uint64_t seed=0x8728fc791ULL;
    double allocation_ms=0;
    UINT64 allocations=lanes;
    auto start=Clock::now();
    for(unsigned r=0;r<rounds;++r){
        for(unsigned i=0;i<lanes;++i){
            auto& p=*slots[i];
            if(p.pending)throw std::runtime_error("reuse before completed readback");
            if(!reuse&&r!=0){
                auto began=Clock::now();
                // All three queue operations have retired via collect.
                // Release only this slot's old default resource.
                p.backing.Reset();
                p.backing=make_buffer(d,bytes,D3D12_HEAP_TYPE_DEFAULT,D3D12_RESOURCE_STATE_COMMON,true);
                allocation_ms+=std::chrono::duration<double,std::milli>(Clock::now()-began).count();
                ++allocations;
            }
            // Full identical payload each time, not a partial update of
            // a freshly allocated buffer. V27 stage 2 covers partial writes.
            p.submit(shader,0,i,seed);
        }
        for(auto& p:slots)p->collect();
    }
    CHECK(d->GetDeviceRemovedReason());
    auto elapsed=std::chrono::duration<double,std::milli>(Clock::now()-start).count();
    std::printf("BENCH 4I %s total_ms=%.3f replacement_alloc_ms=%.3f backing_allocations=%llu verified_bytes=%llu flights=%u\n",
        reuse?"fence_retired_slots":"fresh_committed",elapsed,allocation_ms,allocations,
        UINT64(rounds)*lanes*bytes,rounds*lanes);
}
int main(int argc,char** argv){
 try{
    bool stress=argc>1&&std::strcmp(argv[1],"--stress")==0;
    bool compare=argc>1&&std::strcmp(argv[1],"--compare")==0;
    ComPtr<ID3D12Debug> debug;
    bool debug_on=SUCCEEDED(D3D12GetDebugInterface(IID_PPV_ARGS(&debug)));
    if(debug_on)debug->EnableDebugLayer();
    std::printf("D3D12 debug layer: %s\n",debug_on?"enabled":"unavailable");
    ComPtr<IDXGIFactory4> factory;CHECK(CreateDXGIFactory2(0,IID_PPV_ARGS(&factory)));
    ComPtr<IDXGIAdapter1> adapter;ComPtr<ID3D12Device> d;
    // Explicitly select NVIDIA, not the integrated or software adapter.
    for(UINT i=0;;++i){
      HRESULT hr=factory->EnumAdapters1(i,&adapter);
      if(hr==DXGI_ERROR_NOT_FOUND)break;
      CHECK(hr);DXGI_ADAPTER_DESC1 desc{};CHECK(adapter->GetDesc1(&desc));
      if(desc.VendorId==0x10de && !(desc.Flags&DXGI_ADAPTER_FLAG_SOFTWARE)
          && SUCCEEDED(D3D12CreateDevice(adapter.Get(),D3D_FEATURE_LEVEL_11_0,IID_PPV_ARGS(&d)))){
          std::printf("NVIDIA adapter selected, dedicated memory=%llu MiB\n",UINT64(desc.DedicatedVideoMemory)/MiB);break;
      }
      adapter.Reset();
    }
    if(!d)throw std::runtime_error("no NVIDIA hardware D3D12 adapter");
    ComPtr<IDXGIAdapter3> a;CHECK(adapter.As(&a));report(a.Get(),"initial");
    if(compare){
        allocation_case(d.Get(),a.Get(),false);
        allocation_case(d.Get(),a.Get(),true);
        CHECK(d->GetDeviceRemovedReason());debug_errors(d.Get());report(a.Get(),"final");
        std::puts("PASS V27 4I isolated GPU allocation benchmark");return 0;
    }
    pool_case(d.Get(),a.Get(),D3D12_HEAP_TYPE_UPLOAD,stress);
#if defined(UMCL_GPU_UPLOAD)
    D3D12_FEATURE_DATA_D3D12_OPTIONS16 opt{};
    if(SUCCEEDED(d->CheckFeatureSupport(D3D12_FEATURE_D3D12_OPTIONS16,&opt,sizeof(opt)))&&opt.GPUUploadHeapSupported)
        pool_case(d.Get(),a.Get(),D3D12_HEAP_TYPE_GPU_UPLOAD,stress);
    else std::puts("SKIP GPU upload heap not supported");
#else
    std::puts("SKIP GPU upload heap not compiled; use /DUMCL_GPU_UPLOAD with recent SDK");
#endif
    CHECK(d->GetDeviceRemovedReason());debug_errors(d.Get());report(a.Get(),"final");
    std::puts("PASS V27 physical backing harness; not live runtime integration");return 0;
 }catch(const std::exception& e){std::fprintf(stderr,"FAIL V27: %s\n",e.what());return 1;}
}
