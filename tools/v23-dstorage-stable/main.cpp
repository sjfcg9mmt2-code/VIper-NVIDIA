#define NOMINMAX
#include <windows.h>
#include <d3d12.h>
#include <dxgi1_6.h>
#include <dstorage.h>
#include <wrl/client.h>
#include <cstdio>
#include <vector>
#include <fstream>
#include <chrono>
#include <stdexcept>
#include <algorithm>
using Microsoft::WRL::ComPtr;
void check(HRESULT hr,const char* stage){
 if(FAILED(hr)){std::printf("FAIL %s HRESULT=0x%08lx\n",stage,(unsigned long)hr);std::fflush(stdout);throw std::runtime_error(stage);}
}
void waitFence(ID3D12Fence* f,HANDLE event,UINT64 value){
 check(f->SetEventOnCompletion(value,event),"fence event");
 if(WaitForSingleObject(event,30000)!=WAIT_OBJECT_0 || f->GetCompletedValue()!=value) throw std::runtime_error("fence timeout or device removed");
}
int wmain() try {
 constexpr UINT chunk=256*1024, bytes=64*1024*1024;
 using clock=std::chrono::steady_clock;
 std::vector<unsigned char> expected(bytes);
 UINT rng=2305;
 for(UINT i=0;i<bytes;++i){rng^=rng<<13;rng^=rng>>17;rng^=rng<<5;expected[i]=(i%512<256)?0:static_cast<unsigned char>(rng);}
 wchar_t path[32768]{};
 DWORD n=GetFullPathNameW(L"synthetic.bin",32768,path,nullptr);
 if(!n||n>=32768)throw std::runtime_error("file path");
 {std::ofstream file("synthetic.bin",std::ios::binary|std::ios::trunc);file.write(reinterpret_cast<const char*>(expected.data()),bytes);if(!file)throw std::runtime_error("file write");}
 ComPtr<IDXGIFactory6> dxgi;check(CreateDXGIFactory1(IID_PPV_ARGS(dxgi.GetAddressOf())),"DXGI factory");
 ComPtr<IDXGIAdapter1> adapter;ComPtr<ID3D12Device> dev;
 for(UINT i=0;dxgi->EnumAdapterByGpuPreference(i,DXGI_GPU_PREFERENCE_HIGH_PERFORMANCE,IID_PPV_ARGS(adapter.ReleaseAndGetAddressOf()))==S_OK;++i){
  DXGI_ADAPTER_DESC1 desc{};check(adapter->GetDesc1(&desc),"adapter desc");
  if(desc.Flags&DXGI_ADAPTER_FLAG_SOFTWARE || desc.VendorId!=0x10de)continue;
  if(SUCCEEDED(D3D12CreateDevice(adapter.Get(),D3D_FEATURE_LEVEL_12_0,IID_PPV_ARGS(dev.ReleaseAndGetAddressOf())))){std::printf("adapter=%ls\n",desc.Description);break;}
 }
 if(!dev)throw std::runtime_error("no NVIDIA D3D12 device");
 auto module=LoadLibraryExW(L"dstorage.dll",nullptr,LOAD_LIBRARY_SEARCH_APPLICATION_DIR|LOAD_LIBRARY_SEARCH_SYSTEM32);
 if(!module)throw std::runtime_error("dstorage load");
 wchar_t dllPath[32768]{};GetModuleFileNameW(module,dllPath,32768);std::printf("runtime=%ls\n",dllPath);
 auto getFactory=reinterpret_cast<decltype(&DStorageGetFactory)>(GetProcAddress(module,"DStorageGetFactory"));
 if(!getFactory)throw std::runtime_error("factory export");
 ComPtr<IDStorageFactory> factory;check(getFactory(__uuidof(IDStorageFactory),reinterpret_cast<void**>(factory.GetAddressOf())),"storage factory");
 factory->SetDebugFlags(DSTORAGE_DEBUG_SHOW_ERRORS);
 check(factory->SetStagingBufferSize(32*1024*1024),"staging");
 ComPtr<IDStorageFile> file;check(factory->OpenFile(path,IID_PPV_ARGS(file.GetAddressOf())),"open file");
 DSTORAGE_QUEUE_DESC qd{};qd.Capacity=512;qd.Priority=DSTORAGE_PRIORITY_NORMAL;qd.SourceType=DSTORAGE_REQUEST_SOURCE_FILE;qd.Device=dev.Get();
 ComPtr<IDStorageQueue> q;check(factory->CreateQueue(&qd,IID_PPV_ARGS(q.GetAddressOf())),"storage queue");
 auto buffer=[&](D3D12_HEAP_TYPE type,D3D12_RESOURCE_STATES state){
  D3D12_HEAP_PROPERTIES hp{};hp.Type=type;hp.CreationNodeMask=1;hp.VisibleNodeMask=1;
  D3D12_RESOURCE_DESC rd{};rd.Dimension=D3D12_RESOURCE_DIMENSION_BUFFER;rd.Width=bytes;rd.Height=1;rd.DepthOrArraySize=1;rd.MipLevels=1;rd.SampleDesc.Count=1;rd.Layout=D3D12_TEXTURE_LAYOUT_ROW_MAJOR;
  ComPtr<ID3D12Resource> res;check(dev->CreateCommittedResource(&hp,D3D12_HEAP_FLAG_NONE,&rd,state,nullptr,IID_PPV_ARGS(res.GetAddressOf())),"buffer");return res;
 };
 auto gpu=buffer(D3D12_HEAP_TYPE_DEFAULT,D3D12_RESOURCE_STATE_COMMON), read=buffer(D3D12_HEAP_TYPE_READBACK,D3D12_RESOURCE_STATE_COPY_DEST);
 D3D12_COMMAND_QUEUE_DESC cd{};cd.Type=D3D12_COMMAND_LIST_TYPE_COPY;
 ComPtr<ID3D12CommandQueue> cq;check(dev->CreateCommandQueue(&cd,IID_PPV_ARGS(cq.GetAddressOf())),"copy queue");
 ComPtr<ID3D12CommandAllocator> ca;check(dev->CreateCommandAllocator(cd.Type,IID_PPV_ARGS(ca.GetAddressOf())),"allocator");
 ComPtr<ID3D12GraphicsCommandList> list;check(dev->CreateCommandList(0,cd.Type,ca.Get(),nullptr,IID_PPV_ARGS(list.GetAddressOf())),"list");check(list->Close(),"initial close");
 ComPtr<ID3D12Fence> sf,cf;check(dev->CreateFence(0,D3D12_FENCE_FLAG_NONE,IID_PPV_ARGS(sf.GetAddressOf())),"storage fence");check(dev->CreateFence(0,D3D12_FENCE_FLAG_NONE,IID_PPV_ARGS(cf.GetAddressOf())),"copy fence");
 HANDLE event=CreateEventW(nullptr,FALSE,FALSE,nullptr);if(!event)throw std::runtime_error("event");
 std::vector<double> samples;
 for(UINT64 round=1;round<=7;++round){
  auto start=clock::now();
  for(UINT offset=0;offset<bytes;offset+=chunk){
   DSTORAGE_REQUEST req{};req.Options.SourceType=DSTORAGE_REQUEST_SOURCE_FILE;req.Options.DestinationType=DSTORAGE_REQUEST_DESTINATION_BUFFER;req.Options.CompressionFormat=DSTORAGE_COMPRESSION_FORMAT_NONE;
   req.Source.File.Source=file.Get();req.Source.File.Offset=offset;req.Source.File.Size=chunk;req.UncompressedSize=chunk;
   req.Destination.Buffer.Resource=gpu.Get();req.Destination.Buffer.Offset=offset;req.Destination.Buffer.Size=chunk;q->EnqueueRequest(&req);
  }
  q->EnqueueSignal(sf.Get(),round);q->Submit();waitFence(sf.Get(),event,round);
  auto end=clock::now();
  DSTORAGE_ERROR_RECORD err{};q->RetrieveErrorRecord(&err);check(err.FirstFailure.HResult,"storage request");
  check(ca->Reset(),"allocator reset");check(list->Reset(ca.Get(),nullptr),"list reset");list->CopyBufferRegion(read.Get(),0,gpu.Get(),0,bytes);check(list->Close(),"copy close");
  ID3D12CommandList* lists[]={list.Get()};cq->ExecuteCommandLists(1,lists);check(cq->Signal(cf.Get(),round),"copy signal");waitFence(cf.Get(),event,round);
  void* mapped=nullptr;D3D12_RANGE range{0,bytes};check(read->Map(0,&range,&mapped),"map");
  bool valid=std::equal(expected.begin(),expected.end(),static_cast<unsigned char*>(mapped));D3D12_RANGE empty{0,0};read->Unmap(0,&empty);
  double ms=std::chrono::duration<double,std::milli>(end-start).count();
  std::printf("round=%llu storage_ms=%.3f validated=%d\n",(unsigned long long)round,ms,valid);std::fflush(stdout);
  if(!valid)throw std::runtime_error("byte mismatch");if(round>2)samples.push_back(ms);
 }
 CloseHandle(event);std::sort(samples.begin(),samples.end());std::printf("median_ms=%.3f validated=7/7\n",samples[samples.size()/2]);return 0;
} catch(const std::exception& e){std::printf("failure=%s\n",e.what());return 1;}
