#include <windows.h>
#include <dstorage.h>
#include <wrl/client.h>
#include <cstdio>
using Microsoft::WRL::ComPtr;
int wmain(int argc,wchar_t** argv){
    HMODULE module=LoadLibraryExW(L"dstorage.dll",nullptr,LOAD_LIBRARY_SEARCH_APPLICATION_DIR|LOAD_LIBRARY_SEARCH_SYSTEM32);
    if(!module){std::printf("load error=%lu\n",GetLastError());return 1;}
    wchar_t path[32768]{};GetModuleFileNameW(module,path,32768);
    std::printf("loaded=%ls\n",path);
    auto factory=reinterpret_cast<decltype(&DStorageGetFactory)>(GetProcAddress(module,"DStorageGetFactory"));
    auto configure=reinterpret_cast<decltype(&DStorageSetConfiguration)>(GetProcAddress(module,"DStorageSetConfiguration"));
    if(!factory||!configure){std::printf("missing export\n");return 2;}
    if(argc>1){
        DSTORAGE_CONFIGURATION cfg{};
        HRESULT hr=configure(&cfg);
        std::printf("configuration=0x%08lx\n",(unsigned long)hr);
        if(FAILED(hr))return 3;
    }
    ComPtr<IDStorageFactory> obj;
    HRESULT hr=factory(__uuidof(IDStorageFactory),reinterpret_cast<void**>(obj.GetAddressOf()));
    std::printf("factory=0x%08lx\n",(unsigned long)hr);
    if(FAILED(hr))return 4;
    if(!obj)return 5;
    obj.Reset();
    std::printf("factory validated\n");
    return 0;
}
