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
int wmain(int argc,wchar_t** argv) try {
 constexpr UINT bytes=64*1024*1024;
 const UINT chunk=(argc>1?_wtoi(argv[1]):256)*1024;
 const UINT staging=(argc>2?_wtoi(argv[2]):32)*1024*1024;
 const bool conventional=argc>3 && wcscmp(argv[3],L"win32")==0;
 const bool compressed=argc>3 && (wcscmp(argv[3],L"gdeflate-cpu")==0 || wcscmp(argv[3],L"gdeflate-auto")==0);
 const bool cpuOnly=argc>3 && wcscmp(argv[3],L"gdeflate-cpu")==0;
 if(!chunk || bytes%chunk || chunk<128*1024 || chunk>2*1024*1024 || staging<chunk || staging>128*1024*1024)throw std::runtime_error("invalid parameters");
 std::printf("mode=%ls chunk=%u staging=%u bytes=%u\n",argc>3?argv[3]:L"storage",chunk,staging,bytes);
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
 auto configure=reinterpret_cast<decltype(&DStorageSetConfiguration)>(GetProcAddress(module,"DStorageSetConfiguration"));
 if(!configure)throw std::runtime_error("configuration export");
 DSTORAGE_CONFIGURATION config{};config.DisableGpuDecompression=cpuOnly;
 check(configure(&config),"configuration");
 ComPtr<IDStorageFactory> factory;check(getFactory(__uuidof(IDStorageFactory),reinterpret_cast<void**>(factory.GetAddressOf())),"storage factory");
 factory->SetDebugFlags(DSTORAGE_DEBUG_SHOW_ERRORS);
 check(factory->SetStagingBufferSize(staging),"staging");
 struct Chunk { UINT64 offset; UINT size; };
 std::vector<Chunk> chunks;
 if(compressed){
  auto makeCodec=reinterpret_cast<decltype(&DStorageCreateCompressionCodec)>(GetProcAddress(module,"DStorageCreateCompressionCodec"));
  if(!makeCodec)throw std::runtime_error("codec export");
  ComPtr<IDStorageCompressionCodec> codec;
  check(makeCodec(DSTORAGE_COMPRESSION_FORMAT_GDEFLATE,0,IID_PPV_ARGS(codec.GetAddressOf())),"codec");
  std::vector<unsigned char> output(codec->CompressBufferBound(chunk));
  std::ofstream fileOut("compressed.bin",std::ios::binary|std::ios::trunc);UINT64 offset=0;
  for(UINT i=0;i<bytes;i+=chunk){
   size_t size=0;check(codec->CompressBuffer(expected.data()+i,chunk,DSTORAGE_COMPRESSION_BEST_RATIO,output.data(),output.size(),&size),"compress");
   if(!size||size>UINT_MAX||size>staging)throw std::runtime_error("compressed size");
   fileOut.write(reinterpret_cast<const char*>(output.data()),size);
   chunks.push_back({offset,static_cast<UINT>(size)});offset+=size;
  }
  if(!fileOut)throw std::runtime_error("compressed file write");fileOut.close();
  std::printf("compressed_bytes=%llu\n",(unsigned long long)offset);
  DWORD n2=GetFullPathNameW(L"compressed.bin",32768,path,nullptr);if(!n2||n2>=32768)throw std::runtime_error("compressed path");
 }else for(UINT i=0;i<bytes;i+=chunk)chunks.push_back({i,chunk});
 ComPtr<IDStorageFile> file;check(factory->OpenFile(path,IID_PPV_ARGS(file.GetAddressOf())),"open file");
 DSTORAGE_QUEUE_DESC qd{};qd.Capacity=1024;qd.Priority=DSTORAGE_PRIORITY_NORMAL;qd.SourceType=DSTORAGE_REQUEST_SOURCE_FILE;qd.Device=dev.Get();
 ComPtr<IDStorageQueue> q;check(factory->CreateQueue(&qd,IID_PPV_ARGS(q.GetAddressOf())),"storage queue");
 auto buffer=[&](D3D12_HEAP_TYPE type,D3D12_RESOURCE_STATES state){
  D3D12_HEAP_PROPERTIES hp{};hp.Type=type;hp.CreationNodeMask=1;hp.VisibleNodeMask=1;
  D3D12_RESOURCE_DESC rd{};rd.Dimension=D3D12_RESOURCE_DIMENSION_BUFFER;rd.Width=bytes;rd.Height=1;rd.DepthOrArraySize=1;rd.MipLevels=1;rd.SampleDesc.Count=1;rd.Layout=D3D12_TEXTURE_LAYOUT_ROW_MAJOR;
  ComPtr<ID3D12Resource> res;check(dev->CreateCommittedResource(&hp,D3D12_HEAP_FLAG_NONE,&rd,state,nullptr,IID_PPV_ARGS(res.GetAddressOf())),"buffer");return res;
 };
 auto gpu=buffer(D3D12_HEAP_TYPE_DEFAULT,D3D12_RESOURCE_STATE_COMMON), read=buffer(D3D12_HEAP_TYPE_READBACK,D3D12_RESOURCE_STATE_COPY_DEST);
 auto upload=buffer(D3D12_HEAP_TYPE_UPLOAD,D3D12_RESOURCE_STATE_GENERIC_READ);
 void* uploadPtr=nullptr;D3D12_RANGE noRead{0,0};check(upload->Map(0,&noRead,&uploadPtr),"upload map");

 D3D12_COMMAND_QUEUE_DESC cd{};cd.Type=D3D12_COMMAND_LIST_TYPE_COPY;
 ComPtr<ID3D12CommandQueue> cq;check(dev->CreateCommandQueue(&cd,IID_PPV_ARGS(cq.GetAddressOf())),"copy queue");
 ComPtr<ID3D12CommandAllocator> ca;check(dev->CreateCommandAllocator(cd.Type,IID_PPV_ARGS(ca.GetAddressOf())),"allocator");
 ComPtr<ID3D12GraphicsCommandList> list;check(dev->CreateCommandList(0,cd.Type,ca.Get(),nullptr,IID_PPV_ARGS(list.GetAddressOf())),"list");check(list->Close(),"initial close");
 ComPtr<ID3D12Fence> sf,cf;check(dev->CreateFence(0,D3D12_FENCE_FLAG_NONE,IID_PPV_ARGS(sf.GetAddressOf())),"storage fence");check(dev->CreateFence(0,D3D12_FENCE_FLAG_NONE,IID_PPV_ARGS(cf.GetAddressOf())),"copy fence");
 HANDLE event=CreateEventW(nullptr,FALSE,FALSE,nullptr);if(!event)throw std::runtime_error("event");
 auto copy=[&](ID3D12Resource* dst,ID3D12Resource* src,UINT64 signal){
  check(ca->Reset(),"allocator reset");check(list->Reset(ca.Get(),nullptr),"list reset");
  list->CopyBufferRegion(dst,0,src,0,bytes);check(list->Close(),"copy close");
  ID3D12CommandList* lists[]={list.Get()};cq->ExecuteCommandLists(1,lists);
  check(cq->Signal(cf.Get(),signal),"copy signal");waitFence(cf.Get(),event,signal);
 };
 std::vector<double> samples;
 for(UINT64 round=1;round<=7;++round){
  ULONG64 cpuStart=0,cpuEnd=0;QueryProcessCycleTime(GetCurrentProcess(),&cpuStart);
  auto start=clock::now();
  if(conventional){
   HANDLE input=CreateFileW(path,GENERIC_READ,FILE_SHARE_READ,nullptr,OPEN_EXISTING,FILE_FLAG_SEQUENTIAL_SCAN,nullptr);
   if(input==INVALID_HANDLE_VALUE)throw std::runtime_error("Win32 open");
   for(UINT offset=0;offset<bytes;offset+=chunk){DWORD got=0;if(!ReadFile(input,static_cast<unsigned char*>(uploadPtr)+offset,chunk,&got,nullptr)||got!=chunk){CloseHandle(input);throw std::runtime_error("Win32 read");}}
   CloseHandle(input);copy(gpu.Get(),upload.Get(),round*2-1);
  }else{
  for(UINT offset=0;offset<bytes;offset+=chunk){
   DSTORAGE_REQUEST req{};req.Options.SourceType=DSTORAGE_REQUEST_SOURCE_FILE;req.Options.DestinationType=DSTORAGE_REQUEST_DESTINATION_BUFFER;req.Options.CompressionFormat=compressed?DSTORAGE_COMPRESSION_FORMAT_GDEFLATE:DSTORAGE_COMPRESSION_FORMAT_NONE;
   req.Source.File.Source=file.Get();req.Source.File.Offset=chunks[offset/chunk].offset;req.Source.File.Size=chunks[offset/chunk].size;req.UncompressedSize=chunk;
   req.Destination.Buffer.Resource=gpu.Get();req.Destination.Buffer.Offset=offset;req.Destination.Buffer.Size=chunk;q->EnqueueRequest(&req);
  }
  q->EnqueueSignal(sf.Get(),round);q->Submit();waitFence(sf.Get(),event,round);
  DSTORAGE_ERROR_RECORD err{};q->RetrieveErrorRecord(&err);check(err.FirstFailure.HResult,"storage request");
  }
  auto end=clock::now();QueryProcessCycleTime(GetCurrentProcess(),&cpuEnd);
  copy(read.Get(),gpu.Get(),round*2);
  void* mapped=nullptr;D3D12_RANGE range{0,bytes};check(read->Map(0,&range,&mapped),"map");
  bool valid=std::equal(expected.begin(),expected.end(),static_cast<unsigned char*>(mapped));D3D12_RANGE empty{0,0};read->Unmap(0,&empty);
  double ms=std::chrono::duration<double,std::milli>(end-start).count();
  std::printf("round=%llu transfer_ms=%.3f process_cycles=%llu validated=%d\n",(unsigned long long)round,ms,(unsigned long long)(cpuEnd-cpuStart),valid);std::fflush(stdout);
  if(!valid)throw std::runtime_error("byte mismatch");if(round>2)samples.push_back(ms);
 }
 upload->Unmap(0,nullptr);CloseHandle(event);std::sort(samples.begin(),samples.end());std::printf("median_ms=%.3f validated=7/7\n",samples[samples.size()/2]);return 0;
} catch(const std::exception& e){std::printf("failure=%s\n",e.what());return 1;}
