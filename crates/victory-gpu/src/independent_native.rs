//! Optional cooperative bridge for native D3D12 objects, using the caller's
//! existing device. No title pointers, loader hooks or changes to shader code.
use std::{ffi::{c_char,c_void},os::windows::ffi::OsStrExt,path::PathBuf,
    sync::{OnceLock,atomic::{AtomicU64,Ordering::Relaxed}}};
use windows::Win32::Graphics::Direct3D12::*;
use windows::core::{GUID,HRESULT,Interface,Result};

type Raw=*mut c_void;
type Root=unsafe extern "C" fn(Raw,u32,*const c_void,usize,*const GUID,*mut Raw)->i32;
type Pipeline=unsafe extern "C" fn(Raw,*const D3D12_GRAPHICS_PIPELINE_STATE_DESC,*const GUID,*mut Raw)->i32;
type Resource=unsafe extern "C" fn(Raw,*const D3D12_HEAP_PROPERTIES,D3D12_HEAP_FLAGS,
    *const D3D12_RESOURCE_DESC,D3D12_RESOURCE_STATES,*const D3D12_CLEAR_VALUE,*const GUID,*mut Raw)->i32;
type Unused=unsafe extern "C" fn();
#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) struct TemporalInput {
    pub resource: Raw,
    pub state: u32,
    pub kind: u32,
    pub width: u32,
    pub height: u32,
}
const _:()=assert!(std::mem::size_of::<TemporalInput>()==24);
type TemporalRecord=unsafe extern "C" fn(u64,Raw,*const c_void,*const c_void,
    *const c_void,*const TemporalInput,u32,*mut i32)->i32;
#[repr(C)]
struct Api {
    version:u32,size:u32,
    root:Option<Root>,pipeline:Option<Pipeline>,heap:Option<Unused>,
    resource:Option<Resource>,srv:Option<Unused>,sampler:Option<Unused>,draw:Option<Unused>,
}
const _:()=assert!(std::mem::size_of::<Api>()==64);
type GetApi=unsafe extern "C" fn(u32)->*const Api;
#[link(name="kernel32")]
unsafe extern "system" {
    fn LoadLibraryExW(name:*const u16,file:Raw,flags:u32)->Raw;
    fn GetProcAddress(module:Raw,name:*const c_char)->Raw;
    fn FreeLibrary(module:Raw)->i32;
    fn GetLastError()->u32;
}
struct Bridge {root:Root,pipeline:Pipeline,resource:Resource,temporal:Option<TemporalRecord>}
static BRIDGE:OnceLock<Option<Bridge>>=OnceLock::new();
static ROOTS:AtomicU64=AtomicU64::new(0);
static TEMPORAL:AtomicU64=AtomicU64::new(0);
static TEMPORAL_REJECTED:AtomicU64=AtomicU64::new(0);
static TEMPORAL_FAILED:AtomicU64=AtomicU64::new(0);
static PIPELINES:AtomicU64=AtomicU64::new(0);
static RESOURCES:AtomicU64=AtomicU64::new(0);
static REJECTED:AtomicU64=AtomicU64::new(0);
static INELIGIBLE:AtomicU64=AtomicU64::new(0);
const INVALID_ARG:i32=0x80070057u32 as i32;

fn load(path:PathBuf)->std::result::Result<Bridge,String>{
    let path=path.canonicalize().map_err(|e|format!("canonical DLL path: {e}"))?;
    if !path.is_file()||!path.file_name().is_some_and(|s|s.eq_ignore_ascii_case("independent_gdk175.dll")){
        return Err("expected trusted independent_gdk175.dll".into());
    }
    let mut wide:Vec<u16>=path.as_os_str().encode_wide().collect();
    if wide.contains(&0){return Err("embedded NUL".into())}
    wide.push(0);
    // SAFETY: explicit user-selected, trusted native DLL path, no title DLLs.
    let module=unsafe{LoadLibraryExW(wide.as_ptr(),std::ptr::null_mut(),0x100|0x1000)};
    if module.is_null(){return Err(format!("LoadLibraryExW error {}",unsafe{GetLastError()}))}
    struct Guard(Raw);
    impl Drop for Guard{fn drop(&mut self){unsafe{FreeLibrary(self.0);}}}
    let guard=Guard(module);
    let address=unsafe{GetProcAddress(module,c"ic175_get".as_ptr())};
    if address.is_null(){return Err("ic175_get missing".into())}
    // SAFETY: the selected trusted DLL exports this exact C ABI.
    let get:GetApi=unsafe{std::mem::transmute(address)};
    if !unsafe{get(0)}.is_null(){return Err("unsupported ABI accepted".into())}
    let ptr=unsafe{get(1)};
    if ptr.is_null(){return Err("IC175 ABI 1 unavailable".into())}
    let header=ptr.cast::<u32>();
    if unsafe{*header}!=1||unsafe{*header.add(1)} as usize!=std::mem::size_of::<Api>(){
        return Err("IC175 table size/version mismatch".into())
    }
    let api=unsafe{&*ptr};
    let temporal=unsafe{GetProcAddress(module,c"ic175_temporal_record_v1".as_ptr())};
    let temporal=if temporal.is_null(){None}else{
        Some(unsafe{std::mem::transmute::<Raw,TemporalRecord>(temporal)})
    };
    let bridge=Bridge{
        root:api.root.ok_or("root callback missing")?,
        pipeline:api.pipeline.ok_or("pipeline callback missing")?,
        resource:api.resource.ok_or("resource callback missing")?,
        temporal,
    };
    // Keep the DLL loaded for process lifetime; concurrent callers use the
    // same immutable function table. Returned COM objects are native D3D12.
    std::mem::forget(guard);
    tracing::info!(path=%path.display(),abi=1,native_temporal=bridge.temporal.is_some(),"IC175 native bridge loaded");
    Ok(bridge)
}
fn bridge()->Option<&'static Bridge>{
    BRIDGE.get_or_init(||{
        let path=std::env::var_os("VICTORY_IC175_DLL")?;
        if path.is_empty(){return None}
        match load(PathBuf::from(path)){
            Ok(v)=>Some(v),
            Err(e)=>{tracing::warn!(error=%e,"IC175 bridge unavailable; native baseline retained");None}
        }
    }).as_ref()
}
fn count(kind:&str,counter:&AtomicU64){
    let total=counter.fetch_add(1,Relaxed)+1;
    if total==1||total.is_power_of_two(){
        tracing::info!(operation=kind,total,"IC175 native bridge event");
    }
}
fn blob(bytes:&[u8])->bool{bytes.len()>=32&&bytes.len()<=64*1024*1024&&bytes.starts_with(b"DXBC")}
fn shader_size(s:&D3D12_SHADER_BYTECODE)->bool{
    !s.pShaderBytecode.is_null()&&(32..=64*1024*1024).contains(&s.BytecodeLength)
}
unsafe fn result<T:Interface>(hr:i32,raw:Raw)->Result<T>{
    // SAFETY: a successful call transfers a single owning COM reference.
    // On unexpected failure with a pointer, release the transferred reference.
    if hr<0{
        if !raw.is_null(){drop(unsafe{T::from_raw(raw)})}
        return Err(HRESULT(hr).into())
    }
    if raw.is_null(){return Err(windows::core::Error::empty())}
    Ok(unsafe{T::from_raw(raw)})
}
pub(crate) unsafe fn root(device:&ID3D12Device,bytes:&[u8])->Result<ID3D12RootSignature>{
    if let Some(b)=bridge(){
        if blob(bytes){
            let mut out=std::ptr::null_mut();
            let hr=unsafe{(b.root)(device.as_raw(),0,bytes.as_ptr().cast(),bytes.len(),&ID3D12RootSignature::IID,&mut out)};
            if hr==INVALID_ARG&&out.is_null(){
                count("root_rejected_fallback",&REJECTED);
            }else{
                let object=unsafe{result(hr,out)}?;
                count("root_created",&ROOTS);
                return Ok(object)
            }
        }else{count("root_outside_bridge_scope",&INELIGIBLE)}
    }
    unsafe{device.CreateRootSignature(0,bytes)}
}
pub(crate) unsafe fn pipeline(device:&ID3D12Device,desc:&D3D12_GRAPHICS_PIPELINE_STATE_DESC)->Result<ID3D12PipelineState>{
    if let Some(b)=bridge(){
        if desc.NumRenderTargets==1&&desc.SampleDesc.Count==1&&desc.InputLayout.NumElements<=32&&
            (desc.InputLayout.NumElements==0||!desc.InputLayout.pInputElementDescs.is_null())&&
            shader_size(&desc.VS)&&shader_size(&desc.PS){
            let mut out=std::ptr::null_mut();
            let hr=unsafe{(b.pipeline)(device.as_raw(),desc,&ID3D12PipelineState::IID,&mut out)};
            if hr==INVALID_ARG&&out.is_null(){
                count("pipeline_rejected_fallback",&REJECTED);
            }else{
                let object=unsafe{result(hr,out)}?;
                count("pipeline_created",&PIPELINES);
                return Ok(object)
            }
        }else{count("pipeline_outside_bridge_scope",&INELIGIBLE)}
    }
    unsafe{device.CreateGraphicsPipelineState(desc)}
}
pub(crate) unsafe fn committed_buffer(device:&ID3D12Device,heap:&D3D12_HEAP_PROPERTIES,
    flags:D3D12_HEAP_FLAGS,desc:&D3D12_RESOURCE_DESC,state:D3D12_RESOURCE_STATES,
    buffer:&mut Option<ID3D12Resource>)->Result<()>{
    if let Some(b)=bridge(){
        // IC175 v1 only permits NONE, upload/default buffers, up to 256 MiB.
        // Do not change CREATE_NOT_RESIDENT, mapping, or retirement semantics.
        if flags==D3D12_HEAP_FLAG_NONE&&desc.Dimension==D3D12_RESOURCE_DIMENSION_BUFFER&&
            (heap.Type==D3D12_HEAP_TYPE_UPLOAD||heap.Type==D3D12_HEAP_TYPE_DEFAULT)&&
            (1..=256*1024*1024).contains(&desc.Width)&&desc.Height==1&&desc.DepthOrArraySize==1&&
            desc.MipLevels==1&&desc.SampleDesc.Count==1&&desc.Layout==D3D12_TEXTURE_LAYOUT_ROW_MAJOR{
            let mut out=std::ptr::null_mut();
            let hr=unsafe{(b.resource)(device.as_raw(),heap,flags,desc,state,std::ptr::null(),&ID3D12Resource::IID,&mut out)};
            if hr==INVALID_ARG&&out.is_null(){
                count("resource_rejected_fallback",&REJECTED);
            }else{
                *buffer=Some(unsafe{result(hr,out)}?);
                count("resource_created",&RESOURCES);
                return Ok(())
            }
        }else{count("resource_outside_bridge_scope",&INELIGIBLE)}
    }
    unsafe{device.CreateCommittedResource(heap,flags,desc,state,None,buffer)}
}

// None means preflight rejection only; the original path can still execute.
// Some(code) means the host SDK evaluation was invoked exactly once, even if
// it failed. The caller must not repeat it on the same command list.
pub(crate) unsafe fn temporal_record(sdk_version:u64,list:Raw,token:*const c_void,
    viewport:*const c_void,evaluate:*const c_void,inputs:&[TemporalInput])->Option<i32>{
    let callback=bridge()?.temporal?;
    let mut code=-1;
    let hr=unsafe{callback(sdk_version,list,token,viewport,evaluate,
        inputs.as_ptr(),inputs.len() as u32,&mut code)};
    if hr!=0 {
        count("temporal_preflight_rejected",&TEMPORAL_REJECTED);
        return None;
    }
    if code==0 {
        count("temporal_recorded",&TEMPORAL);
    } else {
        count("temporal_sdk_failed",&TEMPORAL_FAILED);
    }
    Some(code)
}
