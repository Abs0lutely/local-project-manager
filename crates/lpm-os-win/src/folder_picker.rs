//! Explicit modern Windows Shell folder picker. Only existing filesystem folders;
//! the native scope layer independently rejects unsafe paths and reparse points.
#[cfg(windows)]
pub fn pick_existing_folder(owner:usize)->Result<Option<std::path::PathBuf>,&'static str>{
 pick(owner,true,"选择已存在的本机目录（保存范围，不立即扫描）")
}
#[cfg(windows)]
pub fn pick_ordinary_scan_folder(owner:usize)->Result<Option<std::path::PathBuf>,&'static str>{
 pick(owner,true,"选择要单独盘点的目录（选定后开始浅查并自动入库）")
}
#[cfg(windows)]
pub fn pick_launch_directory(owner:usize)->Result<Option<std::path::PathBuf>,&'static str>{
 pick(owner,true,"选择此对象内的工作目录（不启动程序）")
}
#[cfg(windows)]
pub fn pick_manual_item(owner:usize,file:bool)->Result<Option<std::path::PathBuf>,&'static str>{
 pick(owner,!file,if file{"选择要补录的本机文件（不执行）"}else{"选择要补录的本机目录（不扫描）"})
}
#[cfg(windows)]
fn pick(owner:usize,folder:bool,title:&str)->Result<Option<std::path::PathBuf>,&'static str>{
 use windows::{core::PCWSTR,Win32::{Foundation::HWND,System::Com::{CoInitializeEx,CoUninitialize,CoCreateInstance,CoTaskMemFree,COINIT_APARTMENTTHREADED,CLSCTX_INPROC_SERVER},UI::Shell::{IFileOpenDialog,FileOpenDialog,FOS_PICKFOLDERS,FOS_FILEMUSTEXIST,FOS_FORCEFILESYSTEM,FOS_PATHMUSTEXIST,FOS_NOCHANGEDIR,FOS_DONTADDTORECENT,SIGDN_FILESYSPATH}}};
 unsafe{
   CoInitializeEx(None,COINIT_APARTMENTTHREADED).ok().map_err(|_|"目录选择窗口初始化失败")?;
   struct Com;impl Drop for Com{fn drop(&mut self){unsafe{CoUninitialize()}}}let _com=Com;
   let dialog:IFileOpenDialog=CoCreateInstance(&FileOpenDialog,None,CLSCTX_INPROC_SERVER).map_err(|_|"无法打开系统目录选择窗口")?;
   let options=dialog.GetOptions().map_err(|_|"无法核对目录窗口设置")?;
   dialog.SetOptions(options|if folder{FOS_PICKFOLDERS}else{FOS_FILEMUSTEXIST}|FOS_FORCEFILESYSTEM|FOS_PATHMUSTEXIST|FOS_NOCHANGEDIR|FOS_DONTADDTORECENT).map_err(|_|"无法限定已存在的文件系统目录")?;
   let title:Vec<u16>=title.encode_utf16().chain(Some(0)).collect();
   dialog.SetTitle(PCWSTR(title.as_ptr())).map_err(|_|"无法设置目录窗口标题")?;
   match dialog.Show(Some(HWND(owner as *mut core::ffi::c_void))){
     Ok(())=>{},
     Err(e) if e.code().0==0x800704C7u32 as i32=>return Ok(None),
     Err(_)=>return Err("未完成目录选择"),
   }
   let item=dialog.GetResult().map_err(|_|"未获得已选目录")?;
   let path=item.GetDisplayName(SIGDN_FILESYSPATH).map_err(|_|"目录不是可识别的本机文件系统位置")?;
   let decoded=path.to_string();CoTaskMemFree(Some(path.0.cast()));
   Ok(Some(std::path::PathBuf::from(decoded.map_err(|_|"目录路径无法表示")?)))
 }
}
