// Hardware test: multiple independent canonical blocks in flight.
// Reuse the previously validated allocation, compute and fence helpers.
#define main umcl_v05_main
#include "hardware_v05.cpp"
#undef main

struct Flight {
    Queue copy, compute, download;
    Mapped upload, readback;
    ComPtr<ID3D12Resource> canonical;
    std::vector<uint32_t> expected;
    UINT64 version=0;
    bool pending=false;
    Flight(ID3D12Device* d, UINT64 n):
        copy(d,D3D12_COMMAND_LIST_TYPE_COPY),
        compute(d,D3D12_COMMAND_LIST_TYPE_COMPUTE),
        download(d,D3D12_COMMAND_LIST_TYPE_COPY),
        upload(d,n,D3D12_HEAP_TYPE_UPLOAD,D3D12_RESOURCE_STATE_GENERIC_READ,true),
        readback(d,n,D3D12_HEAP_TYPE_READBACK,D3D12_RESOURCE_STATE_COPY_DEST,false),
        canonical(make_buffer(d,n,D3D12_HEAP_TYPE_DEFAULT,D3D12_RESOURCE_STATE_COMMON,true)),
        expected(size_t(n/4)) {}
    void collect() {
        if(!pending)return;
        download.wait();
        if(std::memcmp(readback.p,expected.data(),expected.size()*4)!=0)
            throw std::runtime_error("V07 canonical byte mismatch");
        pending=false;
    }
    void submit(Shader& shader,UINT64 id) {
        if(pending)throw std::runtime_error("V07 in-flight reuse");
        ++version;
        UINT64 n=expected.size()*4;
        uint32_t salt=uint32_t(version*0x9e3779b9ULL+id);
        for(size_t i=0;i<expected.size();++i) expected[i]=seed_word(id+version,i);
        std::memcpy(upload.p,expected.data(),size_t(n));
        copy.begin();
        copy.l->CopyBufferRegion(canonical.Get(),0,upload.r.Get(),0,n);
        copy.submit();
        compute.begin();compute.depend(copy);
        transition(compute.l.Get(),canonical.Get(),D3D12_RESOURCE_STATE_COMMON,D3D12_RESOURCE_STATE_UNORDERED_ACCESS);
        shader.run(compute,canonical.Get(),n,salt);
        transition(compute.l.Get(),canonical.Get(),D3D12_RESOURCE_STATE_UNORDERED_ACCESS,D3D12_RESOURCE_STATE_COMMON);
        compute.submit();
        download.begin();download.depend(compute);
        download.l->CopyBufferRegion(readback.r.Get(),0,canonical.Get(),0,n);
        download.submit();
        for(size_t i=0;i<expected.size();++i) expected[i]^=salt^(uint32_t(i)*2654435761u);
        pending=true;
    }
};
int main(){
 try {
    ComPtr<ID3D12Debug> debug;
    bool debug_on=SUCCEEDED(D3D12GetDebugInterface(IID_PPV_ARGS(&debug)));
    if(debug_on)debug->EnableDebugLayer();
    ComPtr<IDXGIFactory4> factory;CHECK(CreateDXGIFactory2(0,IID_PPV_ARGS(&factory)));
    ComPtr<IDXGIAdapter1> adapter;ComPtr<ID3D12Device> device;
    for(UINT i=0;factory->EnumAdapters1(i,&adapter)!=DXGI_ERROR_NOT_FOUND;++i){
      DXGI_ADAPTER_DESC1 desc{};CHECK(adapter->GetDesc1(&desc));
      if(!(desc.Flags&DXGI_ADAPTER_FLAG_SOFTWARE)&&SUCCEEDED(D3D12CreateDevice(adapter.Get(),D3D_FEATURE_LEVEL_11_0,IID_PPV_ARGS(&device))))break;
      adapter.Reset();
    }
    if(!device)throw std::runtime_error("no hardware D3D12 adapter");
    ComPtr<IDXGIAdapter3> a3;CHECK(adapter.As(&a3));
    auto m=budget(a3.Get());
    if(m.Budget<=m.CurrentUsage || m.Budget-m.CurrentUsage<(256ULL<<20))throw std::runtime_error("insufficient VRAM headroom");
    Shader shader(device.Get());
    constexpr unsigned count=4, rounds=256;
    constexpr UINT64 bytes=4ULL<<20;
    std::vector<std::unique_ptr<Flight>> blocks;
    std::map<UINT64,Flight*> aliases;
    for(unsigned i=0;i<count;++i){
      blocks.push_back(std::make_unique<Flight>(device.Get(),bytes));
      aliases.emplace(i,blocks.back().get());aliases.emplace(i+count,blocks.back().get());
    }
    auto began=Clock::now();
    for(unsigned r=0;r<rounds;++r){
      for(unsigned i=0;i<count;++i)aliases.at(i)->submit(shader,i);
      // No CPU fence waits between independent block submissions.
      for(unsigned i=0;i<count;++i)aliases.at(i+count)->collect();
    }
    CHECK(device->GetDeviceRemovedReason());
    ComPtr<ID3D12InfoQueue> info;
    if(SUCCEEDED(device.As(&info))){
      for(UINT64 i=0;i<info->GetNumStoredMessages();++i){
        SIZE_T n=0;CHECK(info->GetMessage(i,nullptr,&n));
        std::vector<uint8_t> storage(n);auto msg=reinterpret_cast<D3D12_MESSAGE*>(storage.data());
        CHECK(info->GetMessage(i,msg,&n));
        if(msg->Severity==D3D12_MESSAGE_SEVERITY_ERROR||msg->Severity==D3D12_MESSAGE_SEVERITY_CORRUPTION)
          throw std::runtime_error(msg->pDescription);
      }
    }
    std::printf("PASS %u asynchronous block round trips; %u aliases; %.3f seconds; debug layer %s\n",count*rounds,count*2,std::chrono::duration<double>(Clock::now()-began).count(),debug_on?"enabled":"unavailable");
    return 0;
 }catch(const std::exception& e){std::fprintf(stderr,"FAIL %s\n",e.what());return 1;}
}
