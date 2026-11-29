// Standalone standard DXIL/PSO library benchmark; no title input.
#include <windows.h>
#include <d3d12.h>
#include <dxgi1_6.h>
#include <wrl/client.h>
#include <chrono>
#include <cstdio>
#include <cstdint>
#include <fstream>
#include <filesystem>
#include <vector>
#include <algorithm>
#include <stdexcept>
using Microsoft::WRL::ComPtr;
using Clock=std::chrono::steady_clock;
static double ms(Clock::time_point t){return std::chrono::duration<double,std::milli>(Clock::now()-t).count();}
static void check(HRESULT hr,const char* what){
    if(FAILED(hr)){std::fprintf(stderr,"%s: HRESULT 0x%08lx\n",what,(unsigned long)hr);throw std::runtime_error(what);}
}
static ComPtr<ID3D12Resource> buffer(ID3D12Device* d,UINT64 bytes,D3D12_HEAP_TYPE type,D3D12_RESOURCE_STATES state,D3D12_RESOURCE_FLAGS flags){
    D3D12_HEAP_PROPERTIES hp{};hp.Type=type;hp.CreationNodeMask=1;hp.VisibleNodeMask=1;
    D3D12_RESOURCE_DESC rd{};rd.Dimension=D3D12_RESOURCE_DIMENSION_BUFFER;rd.Width=bytes;rd.Height=1;rd.DepthOrArraySize=1;rd.MipLevels=1;rd.SampleDesc.Count=1;rd.Layout=D3D12_TEXTURE_LAYOUT_ROW_MAJOR;rd.Flags=flags;
    ComPtr<ID3D12Resource> r;check(d->CreateCommittedResource(&hp,D3D12_HEAP_FLAG_NONE,&rd,state,nullptr,IID_PPV_ARGS(&r)),"buffer");return r;
}
static void validate(ID3D12Device* d,ID3D12CommandQueue* q,ID3D12RootSignature* root,ID3D12PipelineState* pso){
    constexpr UINT count=4096;constexpr UINT64 bytes=UINT64(count)*4;
    auto out=buffer(d,bytes,D3D12_HEAP_TYPE_DEFAULT,D3D12_RESOURCE_STATE_UNORDERED_ACCESS,D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS);
    auto read=buffer(d,bytes,D3D12_HEAP_TYPE_READBACK,D3D12_RESOURCE_STATE_COPY_DEST,D3D12_RESOURCE_FLAG_NONE);
    ComPtr<ID3D12CommandAllocator> a;check(d->CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT,IID_PPV_ARGS(&a)),"validation allocator");
    ComPtr<ID3D12GraphicsCommandList> l;check(d->CreateCommandList(0,D3D12_COMMAND_LIST_TYPE_DIRECT,a.Get(),pso,IID_PPV_ARGS(&l)),"validation list");
    l->SetComputeRootSignature(root);l->SetComputeRootUnorderedAccessView(0,out->GetGPUVirtualAddress());l->Dispatch(count/64,1,1);
    D3D12_RESOURCE_BARRIER b{};b.Type=D3D12_RESOURCE_BARRIER_TYPE_TRANSITION;b.Transition.pResource=out.Get();b.Transition.Subresource=D3D12_RESOURCE_BARRIER_ALL_SUBRESOURCES;b.Transition.StateBefore=D3D12_RESOURCE_STATE_UNORDERED_ACCESS;b.Transition.StateAfter=D3D12_RESOURCE_STATE_COPY_SOURCE;
    l->ResourceBarrier(1,&b);l->CopyBufferRegion(read.Get(),0,out.Get(),0,bytes);check(l->Close(),"validation close");
    ComPtr<ID3D12Fence> fence;check(d->CreateFence(0,D3D12_FENCE_FLAG_NONE,IID_PPV_ARGS(&fence)),"validation fence");
    ID3D12CommandList* lists[]={l.Get()};q->ExecuteCommandLists(1,lists);check(q->Signal(fence.Get(),1),"validation signal");check(fence->SetEventOnCompletion(1,nullptr),"validation wait");check(d->GetDeviceRemovedReason(),"device status");
    void* p=nullptr;D3D12_RANGE range{0,SIZE_T(bytes)},empty{0,0};check(read->Map(0,&range,&p),"validation map");
    auto v=static_cast<const uint32_t*>(p);bool valid=true;
    for(UINT i=0;i<count;++i)if(v[i]!=((i*1664525u+1013904223u)^0xa5a5a5a5u)){valid=false;break;}
    read->Unmap(0,&empty);if(!valid)throw std::runtime_error("shader output mismatch");
}
static void summary(const char* mode,std::vector<double> values){
    std::sort(values.begin(),values.end());
    std::printf("summary mode=%s median_ms=%.4f min_ms=%.4f max_ms=%.4f samples=%zu\n",mode,values[values.size()/2],values.front(),values.back(),values.size());
}
int wmain(int argc,wchar_t** argv){
try{
    if(argc!=2)throw std::runtime_error("usage: shader-bench generated.dxil");
    std::ifstream file(std::filesystem::path(argv[1]),std::ios::binary|std::ios::ate);
    auto end=file.tellg();if(end<=0||end>16*1024*1024)throw std::runtime_error("invalid shader file size");
    std::vector<char> shader(static_cast<size_t>(end));file.seekg(0);if(!file.read(shader.data(),static_cast<std::streamsize>(shader.size())))throw std::runtime_error("shader file read failed");
    ComPtr<IDXGIFactory6> f;check(CreateDXGIFactory2(0,IID_PPV_ARGS(&f)),"factory");
    ComPtr<IDXGIAdapter1> a;ComPtr<ID3D12Device> d;
    for(UINT i=0;;++i){
        auto hr=f->EnumAdapterByGpuPreference(i,DXGI_GPU_PREFERENCE_HIGH_PERFORMANCE,IID_PPV_ARGS(&a));
        if(hr==DXGI_ERROR_NOT_FOUND)break;check(hr,"adapter");
        DXGI_ADAPTER_DESC1 desc{};check(a->GetDesc1(&desc),"adapter description");
        if(desc.Flags&DXGI_ADAPTER_FLAG_SOFTWARE)continue;
        if(SUCCEEDED(D3D12CreateDevice(a.Get(),D3D_FEATURE_LEVEL_12_0,IID_PPV_ARGS(&d)))){
            std::printf("vendor=0x%x device=0x%x\n",desc.VendorId,desc.DeviceId);break;
        }
    }
    if(!d)throw std::runtime_error("no hardware D3D12 device");
    D3D12_FEATURE_DATA_SHADER_CACHE cache{};
    auto hr=d->CheckFeatureSupport(D3D12_FEATURE_SHADER_CACHE,&cache,sizeof(cache));
    ComPtr<ID3D12Device1> d1;
    bool library=SUCCEEDED(hr)&&(cache.SupportFlags&D3D12_SHADER_CACHE_SUPPORT_LIBRARY)!=0&&SUCCEEDED(d.As(&d1));
    std::printf("pipeline_library_available=%d query_hr=0x%08lx\n",library,(unsigned long)hr);
    D3D12_ROOT_PARAMETER rp{};rp.ParameterType=D3D12_ROOT_PARAMETER_TYPE_UAV;rp.Descriptor.ShaderRegister=0;rp.ShaderVisibility=D3D12_SHADER_VISIBILITY_ALL;
    D3D12_ROOT_SIGNATURE_DESC rs{};rs.NumParameters=1;rs.pParameters=&rp;
    ComPtr<ID3DBlob> signature,errors;check(D3D12SerializeRootSignature(&rs,D3D_ROOT_SIGNATURE_VERSION_1,&signature,&errors),"root signature serialization");
    ComPtr<ID3D12RootSignature> root;check(d->CreateRootSignature(0,signature->GetBufferPointer(),signature->GetBufferSize(),IID_PPV_ARGS(&root)),"root signature");
    D3D12_COMPUTE_PIPELINE_STATE_DESC pd{};pd.pRootSignature=root.Get();pd.CS={shader.data(),shader.size()};
    D3D12_COMMAND_QUEUE_DESC qd{};qd.Type=D3D12_COMMAND_LIST_TYPE_DIRECT;
    ComPtr<ID3D12CommandQueue> q;check(d->CreateCommandQueue(&qd,IID_PPV_ARGS(&q)),"queue");
    std::vector<unsigned char> blob;
    {
        auto t=Clock::now();ComPtr<ID3D12PipelineState> initial;
        check(d->CreateComputePipelineState(&pd,IID_PPV_ARGS(&initial)),"initial PSO");double create=ms(t);
        validate(d.Get(),q.Get(),root.Get(),initial.Get());
        std::printf("initial_create_ms=%.4f validated=1\n",create);
        if(library){
            ComPtr<ID3D12PipelineLibrary> lib;check(d1->CreatePipelineLibrary(nullptr,0,IID_PPV_ARGS(&lib)),"empty library");
            t=Clock::now();check(lib->StorePipeline(L"synthetic",initial.Get()),"store pipeline");double store=ms(t);
            blob.resize(lib->GetSerializedSize());if(blob.empty())throw std::runtime_error("empty library serialization");
            t=Clock::now();check(lib->Serialize(blob.data(),blob.size()),"serialize library");double serialize=ms(t);
            std::printf("library_bytes=%zu store_ms=%.4f serialize_ms=%.4f\n",blob.size(),store,serialize);
        }
    }
    std::vector<double> fresh,restore,load,total;
    for(int i=0;i<7;++i){
        for(int turn=0;turn<(library?2:1);++turn){
            int mode=library?(turn+i)%2:0;
            ComPtr<ID3D12PipelineLibrary> restored;
            ComPtr<ID3D12PipelineState> pso;
            auto t=Clock::now();double restore_ms=0,load_ms=0;
            if(mode){
                check(d1->CreatePipelineLibrary(blob.data(),blob.size(),IID_PPV_ARGS(&restored)),"restore library");
                restore_ms=ms(t);auto lt=Clock::now();
                check(restored->LoadComputePipeline(L"synthetic",&pd,IID_PPV_ARGS(&pso)),"load compute pipeline");load_ms=ms(lt);
            }else check(d->CreateComputePipelineState(&pd,IID_PPV_ARGS(&pso)),"repeated create PSO");
            double elapsed=ms(t);
            validate(d.Get(),q.Get(),root.Get(),pso.Get());
            std::printf("mode=%s iteration=%d warmup=%d elapsed_ms=%.4f restore_ms=%.4f load_ms=%.4f validated=1\n",mode?"library":"create",i,i<2,elapsed,restore_ms,load_ms);
            if(i>=2){if(mode){restore.push_back(restore_ms);load.push_back(load_ms);total.push_back(elapsed);}else fresh.push_back(elapsed);}
        }
    }
    summary("repeated_create",fresh);
    if(library){summary("library_restore",restore);summary("library_load",load);summary("library_total",total);}
    return 0;
}catch(const std::exception& e){std::fprintf(stderr,"FAILED: %s\n",e.what());return 1;}
}
