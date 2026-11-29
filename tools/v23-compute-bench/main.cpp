// Synthetic, standard D3D12 compute benchmark. No title assets or SDK extensions.
#include <windows.h>
#include <d3d12.h>
#include <dxgi1_6.h>
#include <d3dcompiler.h>
#include <wrl/client.h>
#include <algorithm>
#include <chrono>
#include <cstdint>
#include <cstdio>
#include <cstring>
#include <stdexcept>
#include <vector>
using Microsoft::WRL::ComPtr;
using Clock=std::chrono::steady_clock;
static double ms(Clock::time_point t){return std::chrono::duration<double,std::milli>(Clock::now()-t).count();}
static void check(HRESULT hr,const char* what){
    if(FAILED(hr)){std::fprintf(stderr,"%s: 0x%08lx\n",what,(unsigned long)hr);throw std::runtime_error(what);}
}
static ComPtr<ID3D12Resource> buffer(ID3D12Device* d,UINT64 bytes,D3D12_HEAP_TYPE type,D3D12_RESOURCE_STATES state,D3D12_RESOURCE_FLAGS flags=D3D12_RESOURCE_FLAG_NONE){
    D3D12_HEAP_PROPERTIES hp{};hp.Type=type;hp.CreationNodeMask=1;hp.VisibleNodeMask=1;
    D3D12_RESOURCE_DESC rd{};rd.Dimension=D3D12_RESOURCE_DIMENSION_BUFFER;rd.Width=bytes;rd.Height=1;rd.DepthOrArraySize=1;rd.MipLevels=1;rd.SampleDesc.Count=1;rd.Layout=D3D12_TEXTURE_LAYOUT_ROW_MAJOR;rd.Flags=flags;
    ComPtr<ID3D12Resource> r;check(d->CreateCommittedResource(&hp,D3D12_HEAP_FLAG_NONE,&rd,state,nullptr,IID_PPV_ARGS(&r)),"buffer");return r;
}
static void transition(ID3D12GraphicsCommandList* l,ID3D12Resource* r,D3D12_RESOURCE_STATES a,D3D12_RESOURCE_STATES b){
    D3D12_RESOURCE_BARRIER x{};x.Type=D3D12_RESOURCE_BARRIER_TYPE_TRANSITION;x.Transition.pResource=r;x.Transition.Subresource=D3D12_RESOURCE_BARRIER_ALL_SUBRESOURCES;x.Transition.StateBefore=a;x.Transition.StateAfter=b;l->ResourceBarrier(1,&x);
}
static void uav_barrier(ID3D12GraphicsCommandList* l,ID3D12Resource* r){
    D3D12_RESOURCE_BARRIER x{};x.Type=D3D12_RESOURCE_BARRIER_TYPE_UAV;x.UAV.pResource=r;l->ResourceBarrier(1,&x);
}
static constexpr char shader[]=R"(
RWStructuredBuffer<uint> values : register(u0);
[numthreads(256,1,1)]
void main(uint3 id : SV_DispatchThreadID) {
    values[id.x] = (values[id.x] * 1664525u + 1013904223u) ^ 0xa5a5a5a5u;
}
)";
int main(){
try{
    ComPtr<IDXGIFactory6> f;check(CreateDXGIFactory2(0,IID_PPV_ARGS(&f)),"factory");
    ComPtr<IDXGIAdapter1> a;ComPtr<ID3D12Device> d;
    for(UINT i=0;;++i){
        auto hr=f->EnumAdapterByGpuPreference(i,DXGI_GPU_PREFERENCE_HIGH_PERFORMANCE,IID_PPV_ARGS(&a));
        if(hr==DXGI_ERROR_NOT_FOUND)break;check(hr,"adapter");
        DXGI_ADAPTER_DESC1 desc{};check(a->GetDesc1(&desc),"description");
        if(desc.Flags&DXGI_ADAPTER_FLAG_SOFTWARE)continue;
        if(SUCCEEDED(D3D12CreateDevice(a.Get(),D3D_FEATURE_LEVEL_12_0,IID_PPV_ARGS(&d)))){
            std::printf("vendor=0x%x device=0x%x\n",desc.VendorId,desc.DeviceId);break;
        }
    }
    if(!d)throw std::runtime_error("no hardware adapter");
    D3D12_ROOT_PARAMETER rp{};rp.ParameterType=D3D12_ROOT_PARAMETER_TYPE_UAV;rp.Descriptor.ShaderRegister=0;rp.ShaderVisibility=D3D12_SHADER_VISIBILITY_ALL;
    D3D12_ROOT_SIGNATURE_DESC rs{};rs.NumParameters=1;rs.pParameters=&rp;
    ComPtr<ID3DBlob> signature,errors,code;
    check(D3D12SerializeRootSignature(&rs,D3D_ROOT_SIGNATURE_VERSION_1,&signature,&errors),"root signature serialization");
    ComPtr<ID3D12RootSignature> root;check(d->CreateRootSignature(0,signature->GetBufferPointer(),signature->GetBufferSize(),IID_PPV_ARGS(&root)),"root signature");
    errors.Reset();auto hr=D3DCompile(shader,sizeof(shader)-1,"synthetic",nullptr,nullptr,"main","cs_5_0",D3DCOMPILE_OPTIMIZATION_LEVEL3,0,&code,&errors);
    if(FAILED(hr)&&errors)std::fprintf(stderr,"%.*s\n",(int)errors->GetBufferSize(),(const char*)errors->GetBufferPointer());
    check(hr,"shader compile");
    D3D12_COMPUTE_PIPELINE_STATE_DESC pd{};pd.pRootSignature=root.Get();pd.CS={code->GetBufferPointer(),code->GetBufferSize()};
    ComPtr<ID3D12PipelineState> pso;check(d->CreateComputePipelineState(&pd,IID_PPV_ARGS(&pso)),"compute PSO");
    D3D12_COMMAND_QUEUE_DESC qd{};qd.Type=D3D12_COMMAND_LIST_TYPE_DIRECT;
    ComPtr<ID3D12CommandQueue> q;check(d->CreateCommandQueue(&qd,IID_PPV_ARGS(&q)),"queue");
    ComPtr<ID3D12CommandAllocator> al;check(d->CreateCommandAllocator(qd.Type,IID_PPV_ARGS(&al)),"allocator");
    ComPtr<ID3D12GraphicsCommandList> l;check(d->CreateCommandList(0,qd.Type,al.Get(),nullptr,IID_PPV_ARGS(&l)),"list");check(l->Close(),"initial close");
    ComPtr<ID3D12Fence> fence;check(d->CreateFence(0,D3D12_FENCE_FLAG_NONE,IID_PPV_ARGS(&fence)),"fence");
    UINT64 serial=0;
    auto begin_list=[&](){check(al->Reset(),"allocator reset");check(l->Reset(al.Get(),pso.Get()),"list reset");};
    auto submit=[&](){
        check(l->Close(),"close");ID3D12CommandList* lists[]={l.Get()};q->ExecuteCommandLists(1,lists);
        check(q->Signal(fence.Get(),++serial),"signal");
        check(fence->SetEventOnCompletion(serial,nullptr),"fence wait");check(d->GetDeviceRemovedReason(),"device status");
    };
    constexpr int passes=8;
    for(UINT64 bytes:{1ull<<20,16ull<<20}){
        const size_t count=size_t(bytes/4);
        std::vector<uint32_t> input(count),expected(count);
        for(size_t j=0;j<count;++j)input[j]=uint32_t(j)^0x12345678u;
        expected=input;
        for(int k=0;k<passes;++k)for(auto& x:expected)x=(x*1664525u+1013904223u)^0xa5a5a5a5u;
        auto upload=buffer(d.Get(),bytes,D3D12_HEAP_TYPE_UPLOAD,D3D12_RESOURCE_STATE_GENERIC_READ);
        auto read=buffer(d.Get(),bytes,D3D12_HEAP_TYPE_READBACK,D3D12_RESOURCE_STATE_COPY_DEST);
        auto work=buffer(d.Get(),bytes,D3D12_HEAP_TYPE_DEFAULT,D3D12_RESOURCE_STATE_COPY_DEST,D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS);
        // Buffers decay to COMMON after each ExecuteCommandLists; explicitly
        // transition from COMMON at the start of each subsequent submission.
        bool first=true;
        D3D12_RANGE empty{0,0},full{0,SIZE_T(bytes)};
        auto fill=[&](const void* source){
            void* p=nullptr;check(upload->Map(0,&empty,&p),"upload map");
            std::memcpy(p,source,size_t(bytes));upload->Unmap(0,&full);
        };
        auto dispatch=[&](){
            l->SetComputeRootSignature(root.Get());l->SetComputeRootUnorderedAccessView(0,work->GetGPUVirtualAddress());
            l->Dispatch(UINT(count/256),1,1);
        };
        auto upload_work=[&](){
            if(!first)transition(l.Get(),work.Get(),D3D12_RESOURCE_STATE_COMMON,D3D12_RESOURCE_STATE_COPY_DEST);
            first=false;l->CopyBufferRegion(work.Get(),0,upload.Get(),0,bytes);
            transition(l.Get(),work.Get(),D3D12_RESOURCE_STATE_COPY_DEST,D3D12_RESOURCE_STATE_UNORDERED_ACCESS);
        };
        auto read_work=[&](){
            transition(l.Get(),work.Get(),D3D12_RESOURCE_STATE_UNORDERED_ACCESS,D3D12_RESOURCE_STATE_COPY_SOURCE);
            l->CopyBufferRegion(read.Get(),0,work.Get(),0,bytes);
        };
        std::vector<double> samples[2];
        for(int i=0;i<7;++i)for(int turn=0;turn<2;++turn){
            int mode=(i+turn)%2; // 0: round-trip, 1: resident
            auto start=Clock::now();fill(input.data());
            if(mode){
                begin_list();upload_work();
                for(int k=0;k<passes;++k){dispatch();if(k+1<passes)uav_barrier(l.Get(),work.Get());}
                read_work();submit();
            }else{
                for(int k=0;k<passes;++k){
                    begin_list();upload_work();dispatch();read_work();submit();
                    if(k+1<passes){
                        void* p=nullptr;check(read->Map(0,&full,&p),"intermediate read map");
                        fill(p);read->Unmap(0,&empty);
                    }
                }
            }
            double elapsed=ms(start);
            void* p=nullptr;check(read->Map(0,&full,&p),"final validation map");
            bool valid=std::memcmp(p,expected.data(),size_t(bytes))==0;read->Unmap(0,&empty);
            std::printf("compute bytes=%llu mode=%s iteration=%d warmup=%d passes=%d submissions=%d logical_copy_bytes=%llu elapsed_ms=%.3f validated=%d\n",(unsigned long long)bytes,mode?"resident":"roundtrip",i,i<2,passes,mode?1:passes,(unsigned long long)(bytes*2*(mode?1:passes)),elapsed,valid);
            if(!valid)throw std::runtime_error("compute output mismatch");
            if(i>=2)samples[mode].push_back(elapsed);
        }
        for(int m=0;m<2;++m){auto& v=samples[m];std::sort(v.begin(),v.end());std::printf("compute_summary bytes=%llu mode=%s median_ms=%.3f min_ms=%.3f max_ms=%.3f\n",(unsigned long long)bytes,m?"resident":"roundtrip",v[v.size()/2],v.front(),v.back());}
    }
    return 0;
}catch(const std::exception& e){std::fprintf(stderr,"FAILED: %s\n",e.what());return 1;}
}
