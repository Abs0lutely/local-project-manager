#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
use serde_json::{json,Value};
use std::path::PathBuf;
use tauri::{Emitter,Manager,State,WebviewUrl,WebviewWindowBuilder};
use lpm_desktop::navigation::{launch_path,Navigation};
#[cfg(windows)]
use lpm_os_win::{InstanceGuard, LocationInbox, LockError, WakeRequest};
#[cfg(windows)] use std::time::Duration;

#[cfg(windows)]
enum Claim { Active, Missing, Busy }
#[cfg(windows)]
struct DesktopLock {
    inbox: LocationInbox,
    _guard: InstanceGuard,
}

struct DesktopContext {
    data_dir:PathBuf,own_preview:bool,
    #[cfg(windows)]
    normal:bool,
    simple_inventory:std::sync::Arc<lpm_desktop::simple_inventory::SimpleInventory>,
    ordinary_close:std::sync::Arc<lpm_desktop::ordinary_close::OrdinaryClose>,
    navigation:Navigation,
    #[cfg(windows)]
    guard: std::sync::Mutex<Option<DesktopLock>>,
    #[cfg(windows)]
    default_guard: std::sync::Mutex<Option<DesktopLock>>,
}

#[cfg(windows)]
impl DesktopContext {
    /// Stable prospective default window before it acquires physical identity.
    /// This never creates the default folder or a database.
    fn claim_default(&self)->Result<Claim,&'static str> {
        if !self.own_preview{return Ok(Claim::Missing)}
        let mut lock=self.default_guard.lock().map_err(|_|"默认窗口实例锁状态异常。")?;
        if lock.is_some(){return Ok(Claim::Active)}
        let claim=if self.normal {lpm_os_win::try_normal_default_window_mutex()}
             else {lpm_os_win::try_default_window_mutex()};
        match claim {
            Ok(guard)=>{
                let inbox=LocationInbox::bind(&guard).map_err(|_|"无法启动本机默认窗口唤醒通道。")?;
                *lock=Some(DesktopLock{inbox,_guard:guard});
                Ok(Claim::Active)
            }
            Err(LockError::Busy)=>Ok(Claim::Busy),
            Err(_)=>Err("无法安全获取默认窗口实例锁。"),
        }
    }
    fn claim(&self)->Result<Claim, &'static str> {
        let mut lock=self.guard.lock().map_err(|_|"原生实例锁状态异常。")?;
        if lock.is_some(){return Ok(Claim::Active)}
        if !self.data_dir.exists(){return Ok(Claim::Missing)}
        match lpm_os_win::try_instance_mutex(&self.data_dir){
            Ok(guard)=>{
                let inbox=LocationInbox::bind(&guard).map_err(|_|"无法受控建立本机窗口唤醒通道。")?;
                *lock=Some(DesktopLock{inbox,_guard:guard});
                Ok(Claim::Active)
            }
            Err(LockError::Busy)=>Ok(Claim::Busy),
            Err(_)=>Err("无法验证本机目录或安全获取原生窗口实例锁。"),
        }
    }
    fn take_wakes(&self)->[Option<WakeRequest>;2] {
        fn next(lock:&std::sync::Mutex<Option<DesktopLock>>)->Option<WakeRequest> {
            lock.lock().ok()?.as_mut()?.inbox.try_receive().ok().flatten()
        }
        [next(&self.default_guard),next(&self.guard)]
    }
}

#[cfg(windows)]
fn startup_notice(message:&str) {
    use std::iter::once;
    #[link(name="user32")]
    unsafe extern "system" {fn MessageBoxW(hwnd:*mut std::ffi::c_void,text:*const u16,title:*const u16,kind:u32)->i32;}
    let text:Vec<u16>=message.encode_utf16().chain(once(0)).collect();
    let title:Vec<u16>="盘点 · 启动".encode_utf16().chain(once(0)).collect();
    unsafe{MessageBoxW(std::ptr::null_mut(),text.as_ptr(),title.as_ptr(),0x10);}
}

#[tauri::command]
async fn rpc(context:State<'_,DesktopContext>,request:Value)->Result<Value,String> {
    // This narrowly matched metadata-only preview must not claim or open a catalogue,
    // including when its envelope is malformed. All other RPCs retain the existing guard.
    if lpm_desktop::is_volume_preview_request(&request) {
        let id = request.get("id").cloned().unwrap_or(Value::Null);
        return Ok(match tokio::task::spawn_blocking(move || lpm_desktop::dispatch_volume_preview(request)).await {
            Ok(value) => value,
            Err(_) => json!({"jsonrpc":"2.0","id":id,"error":{"code":-32603,"message":"本机核心任务异常终止。","data":{"internal_code":"ERR_INTERNAL"}}}),
        });
    }
    #[cfg(windows)]
    {
        // First-run preview may not have a directory at all. Only a strictly
        // confirmed initialize can create it; lock the actual physical folder
        // before the core ever creates the catalog file.
        let prepared=if context.own_preview && !context.data_dir.exists() &&
                        lpm_desktop::is_confirmed_initializer(&request) {
            lpm_desktop::create_preview(&context.data_dir).map_err(|_|"无法安全创建独立预览目录。")
        } else {Ok(())};
        if let Err(message)=prepared.and_then(|_| match context.claim()? {
            Claim::Busy=>Err("此台账已有窗口。请切回原窗口；本窗口不能写入。"),
            Claim::Missing if lpm_desktop::simple_inventory::is_simple_request(&request) && request["method"]!="scope.simple_status"=>Err("请先建立或打开本地台账。"),
            _=>Ok(()),
        }) {
            let id=request.get("id").cloned().unwrap_or(Value::Null);
            return Ok(json!({"jsonrpc":"2.0","id":id,"error":{"code":-32014,"message":message,"data":{"internal_code":"ERR_AUTH_DENIED"}}}))
        }
    }
    // The close gate tracks real worker lifetime even before a scan ID exists
    // and while a result/commit is in flight.
    let scan_worker=if matches!(request.get("method").and_then(Value::as_str),Some("scope.simple_begin"|"scope.simple_import"|"scope.simple_begin_directory"|"scope.simple_import_directory"|"scope.simple_stop"|"scope.simple_finish"|"catalog.initialize")){
        match context.ordinary_close.worker(){
            Ok(worker)=>Some(worker),
            Err(message)=>{let id=request.get("id").cloned().unwrap_or(Value::Null);
                return Ok(json!({"jsonrpc":"2.0","id":id,"error":{"code":-32014,"message":message,"data":{"internal_code":"ERR_AUTH_DENIED"}}}))
            }
        }
    }else{None};
    if lpm_desktop::simple_inventory::is_simple_request(&request) {
        let inventory=context.simple_inventory.clone();
        let id=request.get("id").cloned().unwrap_or(Value::Null);
        return Ok(match tokio::task::spawn_blocking(move || {let _worker=scan_worker;inventory.dispatch(request)}).await {
            Ok(value)=>value,
            Err(_)=>json!({"jsonrpc":"2.0","id":id,"error":{"code":-32603,"message":"本机核心任务异常终止。","data":{"internal_code":"ERR_INTERNAL"}}}),
        });
    }
    let data_dir=context.data_dir.clone();
    let own_preview=context.own_preview && !cfg!(windows);
    let id=request.get("id").cloned().unwrap_or(Value::Null);
    Ok(match tokio::task::spawn_blocking(move || {let _worker=scan_worker;lpm_desktop::dispatch_with_preview(&data_dir,request,own_preview)}).await {
        Ok(value)=>value,
        Err(_)=>json!({"jsonrpc":"2.0","id":id,"error":{"code":-32603,"message":"本机核心任务异常终止。","data":{"internal_code":"ERR_INTERNAL"}}}),
    })
}
#[tauri::command]
fn ordinary_close_ready(context:State<'_,DesktopContext>)->Result<(),String>{
    context.ordinary_close.listener_ready().map_err(str::to_owned)
}
#[tauri::command]
fn ordinary_close_continue(context:State<'_,DesktopContext>)->Result<(),String>{
    context.ordinary_close.continue_window().map_err(str::to_owned)?;
    eprintln!("ordinary_window_close_declined");
    Ok(())
}
#[tauri::command]
fn ordinary_close_window(window:tauri::Window,context:State<'_,DesktopContext>)->Result<(),String>{
    if window.label()!="main"{return Err("只能关闭当前盘点主窗口。".into());}
    context.ordinary_close.approve_exit(||context.simple_inventory.has_active_scan_batch()).map_err(str::to_owned)?;
    eprintln!("ordinary_window_close_approved no_active_scan=true");
    if let Err(e)=window.close(){
        context.ordinary_close.close_failed();
        return Err(format!("窗口未关闭，请重试：{e}"));
    }
    Ok(())
}

#[tauri::command]
fn ordinary_close_recover_window(window:tauri::Window,context:State<'_,DesktopContext>)->Result<(),String>{
    if window.label()!="main"{return Err("只能关闭当前盘点主窗口。".into());}
    context.ordinary_close.approve_recovery_exit(||context.simple_inventory.retire_idle_batch_for_exit()).map_err(str::to_owned)?;
    eprintln!("ordinary_window_close_recovery_approved no_active_scan=true");
    if let Err(e)=window.close(){
        context.ordinary_close.close_failed();
        return Err(format!("窗口未关闭，请重试：{e}"));
    }
    Ok(())
}

#[tauri::command]
fn navigation_status(context:State<'_,DesktopContext>)->Value {
    context.navigation.status()
}


#[tauri::command]
async fn choose_backup_parent(app:tauri::AppHandle)->Result<Value,String>{
 #[cfg(windows)] {
    let ctx=app.state::<DesktopContext>();if !matches!(ctx.claim(),Ok(Claim::Active)){return Err("请先打开独立台账".into())}
    if lpm_core::invoke(&ctx.data_dir,"system.health",json!({})).is_err(){return Err("台账未准备好".into())}
    let owner=app.get_webview_window("main").ok_or("主窗口不可用")?.hwnd().map_err(|_|"主窗口不可用")?.0 as usize;
    static BUSY:std::sync::atomic::AtomicBool=std::sync::atomic::AtomicBool::new(false);
    if BUSY.swap(true,std::sync::atomic::Ordering::AcqRel){return Err("目录选择已打开".into())}
    return tokio::task::spawn_blocking(move||{struct Busy;impl Drop for Busy{fn drop(&mut self){BUSY.store(false,std::sync::atomic::Ordering::Release);}}let _g=Busy;
       let Some(path)=lpm_os_win::folder_picker::pick_existing_folder(owner).map_err(str::to_owned)? else{return Ok(json!({"canceled":true}))};
       let path=path.to_str().ok_or("目录无法表示")?;Ok(json!({"path":path,"canceled":false,"does_not_register_scan_root":true}))
    }).await.map_err(|_|"目录选择任务异常终止")?;
 }
 #[cfg(not(windows))]{let _=app;Err("原生目录选择仅限Windows资格实现".into())}
}

#[tauri::command]
async fn choose_simple_scan_directory(app:tauri::AppHandle)->Result<Value,String>{
    #[cfg(windows)]{
        let ctx=app.state::<DesktopContext>();
        if !ctx.normal||!matches!(ctx.claim(),Ok(Claim::Active|Claim::Missing)){return Err("请使用普通盘点主窗口。".into())}
        let inventory=ctx.simple_inventory.clone();
        let owner=app.get_webview_window("main").ok_or("主窗口不可用")?.hwnd().map_err(|_|"主窗口不可用")?.0 as usize;
        static BUSY:std::sync::atomic::AtomicBool=std::sync::atomic::AtomicBool::new(false);
        let worker=ctx.ordinary_close.worker().map_err(str::to_owned)?;
        if BUSY.swap(true,std::sync::atomic::Ordering::AcqRel){return Err("目录选择窗口已经打开".into())}
        return tokio::task::spawn_blocking(move||{
            struct Busy;impl Drop for Busy{fn drop(&mut self){BUSY.store(false,std::sync::atomic::Ordering::Release);}}
            let _busy=Busy;let _worker=worker;
            inventory.discard_folder_selection()?;
            let Some(path)=lpm_os_win::folder_picker::pick_ordinary_scan_folder(owner).map_err(str::to_owned)? else{return Ok(json!({"canceled":true}))};
            inventory.preview_folder_selected(path.to_str().ok_or("目录无法表示")?)
        }).await.map_err(|_|"目录选择任务异常终止")?;
    }
    #[cfg(not(windows))]{let _=app;Err("当前平台不支持普通本机目录盘点。".into())}
}

#[tauri::command]
async fn choose_scan_root(app:tauri::AppHandle,depth:u8)->Result<Value,String>{
    #[cfg(windows)] {
       if depth>32{return Err("深度无效".into())}
       let ctx=app.state::<DesktopContext>();
       if !matches!(ctx.claim(),Ok(Claim::Active)){return Err("请先建立或打开独立台账".into())}
       if lpm_core::invoke(&ctx.data_dir,"system.health",json!({})).is_err(){return Err("台账尚未准备好".into())}
       let data=ctx.data_dir.clone();
       let owner=app.get_webview_window("main").ok_or("主窗口不可用")?.hwnd().map_err(|_|"主窗口不可用")?.0 as usize;
       // Only an actual native user choice supplies a filesystem path. The renderer cannot select a raw path.
       static BUSY:std::sync::atomic::AtomicBool=std::sync::atomic::AtomicBool::new(false);
       if BUSY.swap(true,std::sync::atomic::Ordering::AcqRel){return Err("目录选择窗口已经打开".into())}
       let res=tokio::task::spawn_blocking(move||{
          struct Busy;impl Drop for Busy{fn drop(&mut self){BUSY.store(false,std::sync::atomic::Ordering::Release);}}
          let _busy=Busy;
          let Some(path)=lpm_os_win::folder_picker::pick_existing_folder(owner).map_err(str::to_owned)? else{return Ok(json!({"canceled":true}))};
          let path=path.to_str().ok_or("目录无法表示")?;
          lpm_core::invoke_from(&data,"scope.add_folder",json!({"path":path,"depth":depth}),lpm_core::ActorKind::Gui).map_err(|e|e.message)
       }).await.map_err(|_|"目录选择任务异常终止")?;
       return res;
    }
    #[cfg(not(windows))] {let _=(app,depth);Err("当前平台只能从已登记目录中选择；可使用 CLI root add 登记。".into())}
}

#[tauri::command]
async fn choose_manual_item(app:tauri::AppHandle,kind:String)->Result<Value,String>{
    #[cfg(windows)]{
       let file=match kind.as_str(){"file"=>true,"directory"=>false,_=>return Err("请选择文件或目录。".into())};
       let ctx=app.state::<DesktopContext>();
       if !matches!(ctx.claim(),Ok(Claim::Active)){return Err("请先打开普通项目库。".into())}
       if lpm_core::invoke(&ctx.data_dir,"system.health",json!({})).is_err(){return Err("台账尚未准备好。".into())}
       let inventory=ctx.simple_inventory.clone();
       let owner=app.get_webview_window("main").ok_or("主窗口不可用")?.hwnd().map_err(|_|"主窗口不可用")?.0 as usize;
       static BUSY:std::sync::atomic::AtomicBool=std::sync::atomic::AtomicBool::new(false);
       if BUSY.swap(true,std::sync::atomic::Ordering::AcqRel){return Err("请选择当前对象或取消。".into())}
       return tokio::task::spawn_blocking(move||{
          struct Busy;impl Drop for Busy{fn drop(&mut self){BUSY.store(false,std::sync::atomic::Ordering::Release);}}
          let _busy=Busy;
          inventory.discard_manual_selection()?;
          let Some(path)=lpm_os_win::folder_picker::pick_manual_item(owner,file).map_err(str::to_owned)? else{return Ok(json!({"status":"canceled"}))};
          inventory.preview_manual_selected(path.to_str().ok_or("位置无法表示")?,file)
       }).await.map_err(|_|"文件选择任务异常终止")?;
    }
    #[cfg(not(windows))]{let _=(app,kind);Err("当前平台不支持本机文件选择。".into())}
}

#[tauri::command]
async fn choose_manual_entry(app:tauri::AppHandle,candidate_id:String)->Result<Value,String>{
    #[cfg(windows)]{
       let ctx=app.state::<DesktopContext>();
       if !matches!(ctx.claim(),Ok(Claim::Active)){return Err("请先打开普通项目库。".into())}
       if candidate_id.len()!=64||!candidate_id.bytes().all(|b|b.is_ascii_digit()||matches!(b,b'a'..=b'f')){return Err("候选标识无效".into())}
       let owner=app.get_webview_window("main").ok_or("主窗口不可用")?.hwnd().map_err(|_|"主窗口不可用")?.0 as usize;
       let inventory=ctx.simple_inventory.clone();
       static BUSY:std::sync::atomic::AtomicBool=std::sync::atomic::AtomicBool::new(false);
       if BUSY.swap(true,std::sync::atomic::Ordering::AcqRel){return Err("请选择当前入口或先取消".into())}
       return tokio::task::spawn_blocking(move||{
          struct Busy;impl Drop for Busy{fn drop(&mut self){BUSY.store(false,std::sync::atomic::Ordering::Release);}}let _busy=Busy;
          inventory.discard_entry_selection()?;
          let Some(path)=lpm_os_win::folder_picker::pick_manual_item(owner,true).map_err(str::to_owned)? else{return Ok(json!({"status":"canceled"}))};
          inventory.preview_entry_selected(&candidate_id,path.to_str().ok_or("位置无法显示")?)
       }).await.map_err(|_|"入口选择异常终止")?;
    }
    #[cfg(not(windows))]{let _=(app,candidate_id);Err("当前平台不支持本地 EXE 选择".into())}
}
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields,rename_all="camelCase")]
struct LaunchDirectoryRequest {
    candidate_id:String,
    entry_id:String,
    expected_revision:i64,
}

#[tauri::command]
async fn choose_launch_directory(app:tauri::AppHandle,selection:LaunchDirectoryRequest)->Result<Value,String>{
    let LaunchDirectoryRequest{candidate_id,entry_id,expected_revision}=selection;
    #[cfg(windows)] {
        let ctx=app.state::<DesktopContext>();
        if !matches!(ctx.claim(),Ok(Claim::Active)){return Err("请先打开普通项目库。".into());}
        let owner=app.get_webview_window("main").ok_or("主窗口不可用")?.hwnd().map_err(|_|"主窗口不可用")?.0 as usize;
        let inventory=ctx.simple_inventory.clone();
        static BUSY:std::sync::atomic::AtomicBool=std::sync::atomic::AtomicBool::new(false);
        if BUSY.swap(true,std::sync::atomic::Ordering::AcqRel){return Err("请先完成当前工作目录选择。".into());}
        return tokio::task::spawn_blocking(move||{
            struct Busy;
            impl Drop for Busy{fn drop(&mut self){BUSY.store(false,std::sync::atomic::Ordering::Release);}}
            let _busy=Busy;
            inventory.begin_cwd_selection(&candidate_id,&entry_id,expected_revision)?;
            let Some(path)=lpm_os_win::folder_picker::pick_launch_directory(owner).map_err(str::to_owned)?
                else{return Ok(json!({"status":"canceled"}));};
            inventory.preview_cwd_selected(&candidate_id,&entry_id,expected_revision,path.to_str().ok_or("位置无法显示")?)
        }).await.map_err(|_|"工作目录选择异常终止")?;
    }
    #[cfg(not(windows))]
    {let _=(app,candidate_id,entry_id,expected_revision);Err("当前平台不支持本机工作目录选择。".into())}
}

#[cfg(windows)]
fn wake_window(app:&tauri::AppHandle) {
    let handle=app.clone();
    let _=app.run_on_main_thread(move || {
        if let Some(window)=handle.get_webview_window("main") {
            let _=window.show();
            let _=window.unminimize();
            // Windows may refuse foreground activation; the primary still receives navigation.
            let _=window.set_focus();
            if !window.is_focused().unwrap_or(false) {
                let _=window.request_user_attention(Some(tauri::UserAttentionType::Informational));
            }
        }
    });
}

#[cfg(windows)]
fn confirm_catalog_upgrade(data:&std::path::Path,plan:&lpm_core::StartupMigrationPlan)->bool{
    #[link(name="user32")]
    unsafe extern "system" {fn MessageBoxW(hwnd:*mut std::ffi::c_void,text:*const u16,title:*const u16,kind:u32)->i32;}
    let msg=format!("检测到已有台账版本 {}，当前程序需要版本 {}。\n\n数据目录：{}\n\n确认后将先生成且校验独立迁移前备份（backups），再事务升级。旧版程序不能打开升级后的库。不会扫描或执行任何候选软件。\n\n选择“否”将退出，原库保持不变。是否升级？",plan.from,plan.to,data.display());
    let text:Vec<u16>=msg.encode_utf16().chain(Some(0)).collect();
    let title:Vec<u16>="盘点 · 迁移台账确认".encode_utf16().chain(Some(0)).collect();
    unsafe{MessageBoxW(std::ptr::null_mut(),text.as_ptr(),title.as_ptr(),0x4|0x20|0x100)==6}
}

fn main() {
    let args:Vec<_>=std::env::args_os().skip(1).collect();
    let portable_requested=args.len()==1&&args[0]=="--portable-data";
    let location=match launch_path(if portable_requested{Vec::new()}else{args}) {
        Ok(path)=>path,
        Err(message)=>{
            #[cfg(windows)]
            startup_notice(message);
            #[cfg(not(windows))]
            eprintln!("{message}");
            std::process::exit(2);
        }
    };
    #[cfg(windows)]
    if location.as_deref().is_some_and(|p|!lpm_os_win::local_location_path(p)) {
        startup_notice("只定位可用的本机盘符路径，不接受网络路径或设备。");
        std::process::exit(2);
    }
    let result=tauri::Builder::default()
        .setup(move |app| {
            // Tauri panics on an error returned by a setup hook: report the
            // actual startup rejection before that hook can hide it.
            let startup=(|| -> Result<(),Box<dyn std::error::Error>> {
            let override_dir=std::env::var_os("LPM_DATA_DIR");
            let exe=std::env::current_exe()?;
            let program=exe.parent().ok_or_else(||std::io::Error::other("程序目录不可验证"))?;
            use lpm_desktop::normal_entry::{self,DataSource};
            let normal=normal_entry::detect(program,portable_requested).map_err(std::io::Error::other)?;
            let (data_dir,profile,own_preview,_qualification_installed,normal_source)=if let Some(package)=normal {
                let paths=normal_entry::resolve(program,package,override_dir.as_deref(),||{
                    app.path().local_data_dir().map_err(|_|"无法确定本机 LocalAppData 目录。")
                }).map_err(std::io::Error::other)?;
                eprintln!("ordinary_startup_data source={}",paths.source.label());
                (paths.data,Some(paths.profile),paths.source==DataSource::LocalAppData,false,Some(paths.source))
            }else{
                let portable=lpm_desktop::qualification_portable_mode(program,portable_requested).map_err(std::io::Error::other)?;
                let own_preview=override_dir.is_none()&&!portable;
                if portable&&override_dir.is_some(){return Err(std::io::Error::other("随身模式不能与自定义数据目录同时使用").into())}
                let installed=if portable{None}else{lpm_desktop::qualification_installed_dirs(program).map_err(std::io::Error::other)?};
                #[cfg(windows)]
                if !portable&&installed.is_none(){return Err(std::io::Error::other("缺少有效的正常入口或 V90 资格包标记。没有回退到默认台账。").into())}
                let data=if portable{lpm_desktop::portable_data_dir(program).map_err(std::io::Error::other)?}else if let Some(raw)=override_dir.as_deref(){lpm_desktop::selected_data_dir(Some(raw),PathBuf::new()).map_err(std::io::Error::other)?}else if let Some((d,_))=&installed{d.clone()}else{
                    lpm_desktop::selected_data_dir(None,app.path().app_local_data_dir()?).map_err(std::io::Error::other)?
                };
                lpm_desktop::validate_data_layout(program,&data,portable,override_dir.is_some()).map_err(std::io::Error::other)?;
                let profile=if portable{Some(program.join("portable-data").join("webview2"))}else{installed.as_ref().map(|(_,p)|p.clone())};
                if let Some(p)=&profile{lpm_desktop::validate_profile_layout(program,&data,p,portable).map_err(std::io::Error::other)?;}
                (data,profile,own_preview,installed.is_some(),None)
            };
            // No directory is created by the shell: only explicit catalog.initialize
            // may create the M0 store. Startup can forward-upgrade only a recognized native catalog.
            let context=DesktopContext {
                simple_inventory:std::sync::Arc::new(if normal.is_some(){
                    lpm_desktop::simple_inventory::SimpleInventory::new_normal(data_dir.clone(),own_preview)
                }else{lpm_desktop::simple_inventory::SimpleInventory::new(data_dir.clone(),own_preview)}),
                ordinary_close:std::sync::Arc::new(lpm_desktop::ordinary_close::OrdinaryClose::default()),
                data_dir,own_preview,navigation:Navigation::default(),
                #[cfg(windows)]
                normal:normal.is_some(),
                #[cfg(windows)]
                guard:std::sync::Mutex::new(None),
                #[cfg(windows)]
                default_guard:std::sync::Mutex::new(None),
            };
            #[cfg(windows)]
            if let Claim::Busy=context.claim_default().map_err(std::io::Error::other)? {
                let request=location.clone().map_or(WakeRequest::Activate,WakeRequest::Locate);
                // Installed V90 allows different drives; never route a
                // prospective default request to another drive's window.
                if _qualification_installed{
                    if context.data_dir.exists()&&lpm_os_win::send_wake(&context.data_dir,request,Duration::from_millis(1500)).is_ok(){std::process::exit(0)}
                    return Err(std::io::Error::other("另一资格窗口已开启，请关闭后再选择此测试目录。没有打开其他台账。").into());
                }
                let timeout=Duration::from_millis(1500);
                let delivered=if context.normal {lpm_os_win::send_normal_default_wake(request,timeout)}
                              else {lpm_os_win::send_default_wake(request,timeout)};
                match delivered {
                    Ok(())=>std::process::exit(0),
                    Err(_)=>return Err(std::io::Error::other("默认窗口已运行，但未确认收到唤醒请求。请手动切换到原窗口。").into()),
                }
            }
            #[cfg(windows)]
            if let Claim::Busy=context.claim().map_err(std::io::Error::other)? {
                let request=location.clone().map_or(WakeRequest::Activate,WakeRequest::Locate);
                match lpm_os_win::send_wake(&context.data_dir,request,Duration::from_millis(1500)) {
                    Ok(())=>std::process::exit(0),
                    Err(_)=>return Err(std::io::Error::other("已有窗口，但未确认收到唤醒请求。请手动切换到原窗口。").into()),
                }
            }
            if let Some(source)=normal_source {
                normal_entry::preflight_catalog(&context.data_dir,source).map_err(std::io::Error::other)?;
            }
            // Run only after claiming the existing window/data identity. A future
            // schema or failed verified migration prevents the first window.
            let proceed=lpm_desktop::prepare_catalog_with_confirmation(&context.data_dir,|plan|{
                #[cfg(windows)]{confirm_catalog_upgrade(&context.data_dir,plan)}
                #[cfg(not(windows))]{let _=plan;false}
            }).map_err(|e|std::io::Error::other(format!("{}: {}",e.code,e.message)))?;
            if !proceed{std::process::exit(0)}
            if let Some(p)=&profile{lpm_desktop::create_webview_profile(p).map_err(std::io::Error::other)?;}
            app.manage(context);
            let builder=WebviewWindowBuilder::new(app,"main",WebviewUrl::App("index.html".into()));
            let builder=if let Some(p)=profile{builder.data_directory(p)}else{builder};
            builder
                .title("盘点 · 本地项目管理")
                .inner_size(1160.0,760.0)
                .min_inner_size(560.0,460.0)
                .on_navigation(|u|matches!((u.scheme(),u.host_str()),("tauri",Some("localhost"))|("http",Some("tauri.localhost"))|("https",Some("tauri.localhost"))))
                .build()?;
            let handle=app.handle().clone();
            std::thread::spawn(move || {
                let context=handle.state::<DesktopContext>();
                if let Some(path)=location {
                    context.navigation.locate(&context.data_dir,&path);
                    let _=handle.emit("pandian-location-ready",());
                }
                #[cfg(windows)]
                loop {
                    for request in context.take_wakes().into_iter().flatten() {
                        wake_window(&handle);
                        if let WakeRequest::Locate(path)=request {
                            context.navigation.locate(&context.data_dir,&path);
                            let _=handle.emit("pandian-location-ready",());
                        }
                    }
                    std::thread::sleep(Duration::from_millis(100));
                }
            });
            Ok(())
            })();
            if let Err(err)=startup {
                #[cfg(windows)]
                startup_notice(&format!("原生窗口未启动：{err}"));
                #[cfg(not(windows))]
                eprintln!("原生窗口未启动：{err}");
                std::process::exit(1);
            }
            Ok(())
        })
        .on_window_event(|window,event|{
            if window.label()!="main"{return}
            if let tauri::WindowEvent::CloseRequested{api,..}=event{
                let context=window.state::<DesktopContext>();
                match context.ordinary_close.request(||context.simple_inventory.has_active_scan_batch()){
                    lpm_desktop::ordinary_close::CloseRequest::Allow=>{},
                    lpm_desktop::ordinary_close::CloseRequest::Notify=>{
                        api.prevent_close();
                        eprintln!("ordinary_window_close_prompt");
                        if window.emit("pandian-ordinary-close-requested",()).is_err(){let _=context.ordinary_close.continue_window();}
                    },
                    lpm_desktop::ordinary_close::CloseRequest::Hold=>api.prevent_close(),
                }
            }
        })
        .invoke_handler(tauri::generate_handler![rpc,navigation_status,choose_scan_root,choose_simple_scan_directory,choose_backup_parent,choose_manual_item,choose_manual_entry,choose_launch_directory,ordinary_close_ready,ordinary_close_continue,ordinary_close_window,ordinary_close_recover_window])
        .run(tauri::generate_context!());
    if let Err(err)=result {
        #[cfg(windows)]
        startup_notice(&format!("原生窗口未启动：{err}"));
        #[cfg(not(windows))]
        eprintln!("原生窗口未启动：{err}");
        std::process::exit(1);
    }
}
