//! Normal desktop's simple-mode adapter. Only normal desktop's existing
//! data-directory/instance claim can call this; there is no renderer path or
//! arbitrary report input. All observations and persistence use R18's bridge.
use super::{
    fault, layout_path_on,
    qualification_projects::{selected_volume, QualificationProjects},
    rpc_code, valid_id, Request,
};
use lpm_core::{LaunchCwdSelection, QualificationCatalog};
use serde_json::{json, Value};
use std::{
    fs,
    path::PathBuf,
    sync::{Arc,Mutex, TryLockError,atomic::{AtomicU64,Ordering}},
};

pub fn is_simple_request(raw: &Value) -> bool {
    matches!(
        raw.get("method").and_then(Value::as_str),
        Some(
            "scope.simple_status"
                | "scope.simple_begin"
                | "scope.simple_import"
                | "scope.simple_begin_directory"
                | "scope.simple_import_directory"
                | "scope.simple_stop"
                | "scope.simple_finish"
                | "scope.simple_list"
                | "scope.simple_component_rule_advice"
                | "scope.simple_component_draft_preview"
                | "scope.simple_component_draft_save"
                | "scope.simple_open_location"
                | "scope.simple_launch_candidate"
                | "scope.simple_confirm_entry"
                | "scope.simple_cancel_entry"
                | "scope.simple_confirm_cwd"
                | "scope.simple_cancel_cwd"
                | "scope.simple_reset_cwd"
                | "scope.simple_change_category"
                | "scope.simple_batch_category_preview"
                | "scope.simple_batch_category_apply"
                | "scope.simple_batch_category_undo_preview"
                | "scope.simple_batch_category_undo"
                | "scope.simple_batch_visibility_preview"
                | "scope.simple_batch_visibility_apply"
                | "scope.simple_batch_visibility_undo_preview"
                | "scope.simple_batch_visibility_undo"
                | "scope.simple_assign_resource"
                | "scope.simple_assign_component"
                | "scope.simple_revoke_resource"
                | "scope.simple_assign_project_delivery"
                | "scope.simple_revoke_project_delivery"
                | "scope.simple_pin_independent"
                | "scope.simple_release_independent"
                | "scope.simple_assign_same_software"
                | "scope.simple_revoke_same_software"
                | "scope.simple_revoke_component"
                | "scope.simple_set_ignored"
                | "scope.simple_add_manual"
                | "scope.simple_cancel_manual_add"
                | "scope.simple_undo_preview"
                | "scope.simple_undo_recent"
        )
    )
}

fn candidate_id(params: &Value) -> Option<&str> {
    let params = params.as_object().filter(|p| p.len() == 1)?;
    valid_candidate_id(params.get("candidate_id")?)
}

fn valid_candidate_id(value: &Value) -> Option<&str> {
    value.as_str().filter(|id| {
        id.len() == 64 && id.bytes().all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
    })
}

fn component_advice_revision(p:&Value)->Option<i64>{
    let o=p.as_object().filter(|o|o.len()==1)?;
    o.get("expected_revision")?.as_i64().filter(|r|*r>0)
}
fn component_draft_save(p:&Value)->Option<(i64,&str,bool)>{
    let o=p.as_object().filter(|o|o.len()==3)?;
    let revision=o.get("expected_revision")?.as_i64().filter(|r|*r>0)?;
    Some((revision,valid_candidate_id(o.get("digest")?)?,o.get("confirm")?.as_bool()?))
}


fn launch_params(params: &Value) -> Option<(&str, Option<(&str, i64)>)> {
    let fields = params.as_object()?;
    let id = valid_candidate_id(fields.get("candidate_id")?)?;
    match fields.len() {
        1 => Some((id,None)),
        3 => Some((id,Some((valid_candidate_id(fields.get("entry_id")?)?,
            fields.get("expected_revision")?.as_i64().filter(|r|*r>0)?)))),
        _ => None,
    }
}

fn cwd_params(params:&Value,requires_token:bool)->Option<(&str,&str,i64,Option<&str>)>{
    let p=params.as_object().filter(|p|p.len()==if requires_token{5}else{4})?;
    if p.get("confirm")?.as_bool()!=Some(true){return None}
    let token=if requires_token{Some(valid_candidate_id(p.get("selection_token")?)?)}else{None};
    Some((valid_candidate_id(p.get("candidate_id")?)?,valid_candidate_id(p.get("entry_id")?)?,
          p.get("expected_revision")?.as_i64().filter(|r|*r>0)?,token))
}

fn entry_confirm_params(p:&Value)->Option<(&str,&str,i64)>{
 let o=p.as_object().filter(|o|o.len()==4)?;
 if o.get("confirm")?.as_bool()!=Some(true){return None}
 Some((valid_candidate_id(o.get("candidate_id")?)?,valid_candidate_id(o.get("selection_token")?)?,o.get("expected_revision")?.as_i64().filter(|r|*r>0)?))
}
fn entry_cancel_params(p:&Value)->Option<&str>{
 let o=p.as_object().filter(|o|o.len()==1)?;valid_candidate_id(o.get("selection_token")?)
}
fn category_change(params: &Value) -> Option<(&str, &str, i64)> {
    let params = params.as_object().filter(|values| values.len() == 3)?;
    let id = valid_candidate_id(params.get("candidate_id")?)?;
    let category = params.get("category")?.as_str().filter(|category| QualificationCatalog::valid_manual_category(category))?;
    let revision = params.get("expected_revision")?.as_i64().filter(|revision| *revision > 0)?;
    Some((id, category, revision))
}

fn batch_category_params(p:&Value,apply:bool)->Option<(Vec<String>,&str,i64,Option<&str>)>{
    let o=p.as_object().filter(|o|o.len()==if apply{5}else{3})?;
    let ids=o.get("candidate_ids")?.as_array().filter(|ids|!ids.is_empty()&&ids.len()<=500)?;
    let mut seen=std::collections::BTreeSet::new();let mut final_ids=vec![];
    for id in ids{let id=valid_candidate_id(id)?;if !seen.insert(id){return None}final_ids.push(id.to_owned());}
    let category=o.get("category")?.as_str().filter(|c|*c!="unclassified"&&QualificationCatalog::valid_manual_category(c))?;
    let revision=o.get("expected_revision")?.as_i64().filter(|v|*v>0)?;
    let digest=if apply{if o.get("confirm")?.as_bool()!=Some(true){return None}Some(valid_candidate_id(o.get("digest")?)?)}else{None};
    Some((final_ids,category,revision,digest))
}
fn batch_visibility_params(p:&Value,apply:bool)->Option<(Vec<String>,bool,i64,Option<&str>)>{
    let o=p.as_object().filter(|o|o.len()==if apply{5}else{3})?;
    let ids=o.get("candidate_ids")?.as_array().filter(|ids|!ids.is_empty()&&ids.len()<=500)?;
    let mut seen=std::collections::BTreeSet::new();let mut final_ids=vec![];
    for id in ids{let id=valid_candidate_id(id)?;if !seen.insert(id){return None}final_ids.push(id.to_owned());}
    let ignored=o.get("ignored")?.as_bool()?;
    let revision=o.get("expected_revision")?.as_i64().filter(|v|*v>0)?;
    let digest=if apply{if o.get("confirm")?.as_bool()!=Some(true){return None}Some(valid_candidate_id(o.get("digest")?)?)}else{None};
    Some((final_ids,ignored,revision,digest))
}
fn batch_category_undo_params(p:&Value)->Option<(&str,i64)>{
    let o=p.as_object().filter(|o|o.len()==3)?;
    if o.get("confirm")?.as_bool()!=Some(true){return None}
    let id=o.get("batch_id")?.as_str().filter(|id|id.len()==32&&id.bytes().all(|b|b.is_ascii_digit()||matches!(b,b'a'..=b'f')))?;
    Some((id,o.get("expected_revision")?.as_i64().filter(|v|*v>0)?))
}

fn resource_assign(p:&Value)->Option<(&str,&str,i64)>{
    let o=p.as_object().filter(|o|o.len()==4)?;
    if o.get("confirm")?.as_bool()!=Some(true){return None}
    let resource=valid_candidate_id(o.get("resource_id")?)?;
    let consumer=valid_candidate_id(o.get("consumer_id")?)?;
    if resource==consumer{return None}
    Some((resource,consumer,o.get("expected_revision")?.as_i64().filter(|v|*v>0)?))
}
fn independent_pin(p:&Value)->Option<(&str,i64)>{
    let o=p.as_object().filter(|o|o.len()==3)?;
    if o.get("confirm")?.as_bool()!=Some(true){return None}
    Some((valid_candidate_id(o.get("candidate_id")?)?,o.get("expected_revision")?.as_i64().filter(|v|*v>0)?))
}
fn software_merge_assign(p:&Value)->Option<(&str,&str,i64)>{
    let o=p.as_object().filter(|o|o.len()==4)?;
    if o.get("confirm")?.as_bool()!=Some(true){return None}
    let main=valid_candidate_id(o.get("main_id")?)?;
    let member=valid_candidate_id(o.get("member_id")?)?;
    if main==member{return None}
    Some((main,member,o.get("expected_revision")?.as_i64().filter(|v|*v>0)?))
}
fn delivery_assign(p:&Value)->Option<(&str,&str,i64)>{
    let o=p.as_object().filter(|o|o.len()==4)?;
    if o.get("confirm")?.as_bool()!=Some(true){return None}
    let main=valid_candidate_id(o.get("main_id")?)?;
    let website=valid_candidate_id(o.get("website_id")?)?;
    if main==website{return None}
    Some((main,website,o.get("expected_revision")?.as_i64().filter(|v|*v>0)?))
}
fn component_assign(p:&Value)->Option<(&str,&str,i64)>{
    let o=p.as_object().filter(|o|o.len()==4)?;
    if o.get("confirm")?.as_bool()!=Some(true){return None}
    let child=valid_candidate_id(o.get("candidate_id")?)?;
    let owner=valid_candidate_id(o.get("owner_id")?)?;
    if child==owner{return None}
    Some((child,owner,o.get("expected_revision")?.as_i64().filter(|v|*v>0)?))
}
fn component_revoke(p:&Value)->Option<(i64,i64)>{
    let o=p.as_object().filter(|o|o.len()==3)?;
    if o.get("confirm")?.as_bool()!=Some(true){return None}
    let target=o.get("relation_revision")?.as_i64().filter(|v|*v>0)?;
    Some((target,o.get("expected_revision")?.as_i64().filter(|v|*v>=target)?))
}

fn visibility_change(params:&Value)->Option<(&str,bool,i64)>{
    let params=params.as_object().filter(|values|values.len()==3)?;
    let id=valid_candidate_id(params.get("candidate_id")?)?;
    let ignored=params.get("ignored")?.as_bool()?;
    let revision=params.get("expected_revision")?.as_i64().filter(|r|*r>0)?;
    Some((id,ignored,revision))
}

fn undo_params(params:&Value)->Option<(&str,i64,i64)>{
    let p=params.as_object().filter(|p|p.len()==4)?;
    let id=valid_candidate_id(p.get("candidate_id")?)?;
    let target=p.get("target_revision")?.as_i64().filter(|r|*r>0)?;
    let expected=p.get("expected_revision")?.as_i64().filter(|r|*r>=target)?;
    if p.get("confirm")?.as_bool()!=Some(true){return None}
    Some((id,target,expected))
}

fn manual_add_params(params:&Value)->Option<(&str,&str,&str,i64)>{
    let p=params.as_object().filter(|values|values.len()==5)?;
    let token=valid_candidate_id(p.get("selection_token")?)?;
    let name=p.get("display_name")?.as_str().filter(|name|!name.is_empty()&&name.trim()==*name&&name.chars().count()<=120&&!name.chars().any(char::is_control))?;
    let category=p.get("category")?.as_str().filter(|v|QualificationCatalog::valid_manual_category(v))?;
    let rev=p.get("expected_revision")?.as_i64().filter(|v|*v>0)?;
    if p.get("confirm")?.as_bool()!=Some(true){return None}
    Some((token,name,category,rev))
}
fn cancel_manual_params(params:&Value)->Option<&str>{
    let p=params.as_object().filter(|v|v.len()==1)?;
    valid_candidate_id(p.get("selection_token")?)
}
#[cfg(test)]
#[test]
fn undo_rejects_unconfirmed_stale_shape_and_arbitrary_path_before_catalog_access(){
    let temporary=tempfile::tempdir().unwrap();let missing=temporary.path().join("catalog");
    let host=SimpleInventory::new(missing.clone(),true);let id="b".repeat(64);
    for params in [
        json!({"candidate_id":id,"target_revision":3,"expected_revision":4,"confirm":false}),
        json!({"candidate_id":id,"target_revision":3,"expected_revision":2,"confirm":true}),
        json!({"candidate_id":id,"target_revision":0,"expected_revision":4,"confirm":true}),
        json!({"candidate_id":id,"target_revision":3,"expected_revision":4,"confirm":true,"path":"D:/arbitrary"}),
        json!({"candidate_id":"bad","target_revision":3,"expected_revision":4,"confirm":true}),
    ]{let req=json!({"jsonrpc":"2.0","id":1,"method":"scope.simple_undo_recent","params":params});
       assert!(is_simple_request(&req));assert_eq!(host.dispatch(req)["error"]["code"],-32602);assert!(!missing.exists());}
    let req=json!({"jsonrpc":"2.0","id":1,"method":"scope.simple_undo_preview","params":{"target_revision":1}});
    assert_eq!(host.dispatch(req)["error"]["code"],-32602);assert!(!missing.exists());
}
#[cfg(test)]
#[test]
fn manual_add_rejects_path_unconfirmed_and_bad_parameters(){
    let temporary=tempfile::tempdir().unwrap();
    let missing=temporary.path().join("catalog");
    let host=SimpleInventory::new(missing.clone(),true);
    let token="a".repeat(64);
    for params in [
        json!({"selection_token":token,"display_name":"x","category":"resource","expected_revision":1,"confirm":false}),
        json!({"selection_token":token,"display_name":"x","category":"resource","expected_revision":1,"confirm":true,"path":"D:/arbitrary"}),
        json!({"selection_token":"bad","display_name":"x","category":"resource","expected_revision":1,"confirm":true}),
        json!({"selection_token":token,"display_name":"","category":"resource","expected_revision":1,"confirm":true}),
        json!({"selection_token":token,"display_name":"x","category":"component","expected_revision":1,"confirm":true}),
    ]{
        let request=json!({"jsonrpc":"2.0","id":1,"method":"scope.simple_add_manual","params":params});
        assert!(is_simple_request(&request));assert_eq!(host.dispatch(request)["error"]["code"],-32602);assert!(!missing.exists());
    }
}

#[cfg(test)]
#[test]
fn visibility_rejects_invalid_parameters_before_catalog_access(){
    let temporary=tempfile::tempdir().unwrap();
    let missing=temporary.path().join("catalog");
    let host=SimpleInventory::new(missing.clone(),true);
    let id="b".repeat(64);
    for params in [
        json!({"candidate_id":id,"ignored":"true","expected_revision":1}),
        json!({"candidate_id":"bad","ignored":true,"expected_revision":1}),
        json!({"candidate_id":id,"ignored":true,"expected_revision":0}),
        json!({"candidate_id":id,"ignored":true,"expected_revision":1,"path":"D:/other"}),
        json!({"candidate_id":id,"ignored":false}),
    ]{
        let request=json!({"jsonrpc":"2.0","id":1,"method":"scope.simple_set_ignored","params":params});
        assert!(is_simple_request(&request));assert_eq!(host.dispatch(request)["error"]["code"],-32602);
        assert!(!missing.exists());
    }
}

#[cfg(test)]
#[test]
fn manual_category_rejects_invalid_parameters_before_catalog_access() {
    let temporary = tempfile::tempdir().unwrap();
    let missing = temporary.path().join("catalog");
    let host = SimpleInventory::new(missing.clone(), true);
    let id = "b".repeat(64);
    for params in [
        json!({"candidate_id":id,"category":"component","expected_revision":1}),
        json!({"candidate_id":"bad","category":"resource","expected_revision":1}),
        json!({"candidate_id":id,"category":"model","expected_revision":0}),
        json!({"candidate_id":id,"category":"bundle","expected_revision":1,"path":"D:\\other"}),
        json!({"candidate_id":id,"category":"archive"}),
    ] {
        let request = json!({"jsonrpc":"2.0","id":1,"method":"scope.simple_change_category","params":params});
        assert!(is_simple_request(&request));
        assert_eq!(host.dispatch(request)["error"]["code"], -32602);
        assert!(!missing.exists());
    }
}

#[cfg(test)]
#[test]
fn open_location_rejects_renderer_paths_and_malformed_ids_before_catalog_access() {
    let tmp = tempfile::tempdir().unwrap();
    let missing = tmp.path().join("missing");
    let host = SimpleInventory::new(missing.clone(), true);
    let valid = "a".repeat(64);
    for params in [
        json!({"path":"C:\\anywhere"}),
        json!({"candidate_id":valid,"path":"C:\\anywhere"}),
        json!({"candidate_id":"not-an-id"}),
        json!({"candidate_id":7}),
        json!({"candidate_id":"A".repeat(64)}),
        json!({}),
    ] {
        let request=json!({"jsonrpc":"2.0","id":1,"method":"scope.simple_open_location","params":params});
        assert!(is_simple_request(&request));
        assert_eq!(host.dispatch(request)["error"]["code"],-32602);
    }
    let response=host.dispatch(json!({"jsonrpc":"2.0","id":1,"method":"scope.simple_open_location","params":{"candidate_id":valid}}));
    assert_ne!(response["error"]["code"],-32602);
    assert!(!missing.exists());
}

#[cfg(all(test, target_os = "linux"))]
#[test]
fn saved_name_only_candidate_does_not_open_or_write_a_real_catalog() {
    let temp = tempfile::tempdir().unwrap();
    let data = temp.path().join("ledger");
    let source = temp.path().join("source");
    fs::create_dir(&data).unwrap();
    fs::create_dir_all(source.join("app")).unwrap();
    fs::write(source.join("app/package.json"), b"name only").unwrap();
    lpm_core::initialize(&data).unwrap();
    lpm_core::invoke(&data, "discovery.import_shallow", json!({"root":source})).unwrap();

    let db = data.join("catalog.sqlite3");
    let before = fs::read(&db).unwrap();
    let host = SimpleInventory::new(data, false);
    let call = |method, params| host.dispatch(json!({"jsonrpc":"2.0","id":1,"method":method,"params":params}));
    let listing = call("scope.simple_list", json!({}));
    let id = listing["result"]["items"][0]["provisional_id"].as_str().unwrap();
    assert_eq!(
        call("scope.simple_open_location", json!({"candidate_id":id}))["error"]["data"]["internal_code"],
        "ERR_LOCATION_UNAVAILABLE"
    );
    assert_eq!(
        call("scope.simple_open_location", json!({"candidate_id":"0".repeat(64)}))["error"]["data"]["internal_code"],
        "ERR_LOCATION_UNAVAILABLE"
    );
    drop(host);
    assert_eq!(fs::read(&db).unwrap(), before);
    assert_eq!(fs::read(source.join("app/package.json")).unwrap(), b"name only");
}

use lpm_core::volume_project_preview::{ScanCancellation,SelectedOrdinaryFolder};
#[derive(Clone)]
enum ScanScope{FixedVolumes,Directory(Option<SelectedOrdinaryFolder>)}
#[derive(Clone)]
struct ScanBatch {id:String,stop:Arc<ScanCancellation>,scope:ScanScope}
struct FolderSelection{token:String,folder:SelectedOrdinaryFolder}
fn valid_scan_id(v:&Value)->Option<&str>{
    v.as_str().filter(|s|s.len()==16&&s.bytes().all(|b|b.is_ascii_digit()||matches!(b,b'a'..=b'f')))
}
fn folder_selection_params(p:&Value)->Option<&str>{
    let p=p.as_object().filter(|p|p.len()==1)?;
    valid_scan_id(p.get("selection_token")?)
}
fn scan_control_params(p:&Value)->Option<&str>{
    let p=p.as_object().filter(|p|p.len()==1)?;
    valid_scan_id(p.get("scan_id")?)
}
fn scan_import_params(p:&Value)->Option<(char,&str,&str)>{
    let p=p.as_object().filter(|p|p.len()==3)?;
    let letter=p.get("letter")?.as_str()?.as_bytes();
    if letter.len()!=1||!letter[0].is_ascii_uppercase(){return None}
    let volume=p.get("volume_id")?.as_str()?;
    if !volume.strip_prefix("win-").is_some_and(|v|v.len()==8&&v.bytes().all(|b|b.is_ascii_digit()||matches!(b,b'a'..=b'f'))){return None}
    Some((letter[0] as char,volume,valid_scan_id(p.get("scan_id")?)?))
}
fn batch_stale(id:Value)->Value{
    fault(id,-32009,"ERR_STALE_REVISION","这次盘点已结束或批次不匹配，请重新开始。")
}

struct EntrySelection{token:String,id:String,path:String,revision:i64}
struct ManualSelection{token:String,path:String,file:bool,revision:i64}

pub struct SimpleInventory {
    data: PathBuf,
    own_missing: bool,
    normal_location: bool,
    bound: Mutex<Option<QualificationProjects>>,
    manual_selection: Mutex<Option<ManualSelection>>,
    entry_selection:Mutex<Option<EntrySelection>>,
    cwd_selection:Mutex<Option<LaunchCwdSelection>>,
    scan_batch:Mutex<Option<ScanBatch>>,
    folder_selection:Mutex<Option<FolderSelection>>,
    scan_sequence:AtomicU64,
}

impl SimpleInventory {
    pub fn new(data: PathBuf, own_missing: bool) -> Self {
        Self::new_with_location_policy(data,own_missing,false)
    }
    pub fn new_normal(data: PathBuf, own_missing: bool) -> Self {
        Self::new_with_location_policy(data,own_missing,true)
    }
    fn new_with_location_policy(data:PathBuf,own_missing:bool,normal_location:bool)->Self{
        Self {
            data,
            own_missing,
            normal_location,
            bound: Mutex::new(None),
            manual_selection: Mutex::new(None),
            entry_selection:Mutex::new(None),
            cwd_selection:Mutex::new(None),
            scan_batch:Mutex::new(None),
            folder_selection:Mutex::new(None),
            scan_sequence:AtomicU64::new(1),
        }
    }

    /// The native window cannot treat an unacknowledged batch as idle, even
    /// between disk workers. Poisoned state is conservatively still active.
    pub fn has_active_scan_batch(&self)->bool{
        self.scan_batch.lock().map_or(true,|slot|slot.is_some())
    }

    /// Called only by a second, explicitly authorized close recovery after
    /// the close gate proves no dispatched scan worker is alive. No data write
    /// or saved-result assertion is made. A stale batch cannot start again.
    pub fn retire_idle_batch_for_exit(&self)->Result<(),&'static str>{
        let _bound=self.bound.try_lock().map_err(|_|"本机仍有任务正在结束，窗口没有关闭。")?;
        let mut slot=self.scan_batch.lock().map_err(|_|"盘点批次状态不可用，窗口未关闭。")?;
        if let Some(batch)=slot.as_ref(){
            batch.stop.request_stop();
            eprintln!("ordinary_close_retired_idle_batch batch={} entries_final={}",batch.id,batch.stop.enumerated());
        }
        *slot=None;Ok(())
    }

    // Read-only; permit first-run initialization only for an actually empty
    // ordinary folder or the app-owned prospective catalogue directory.
    fn empty_location(&self) -> Result<bool, &'static str> {
        layout_path_on(&self.data,self.normal_location)?;
        match fs::symlink_metadata(&self.data) {
            Ok(m) if m.is_dir() => Ok(fs::read_dir(&self.data)
                .map_err(|_| "无法读取台账目录。")?
                .next()
                .is_none()),
            Ok(_) => Err("台账位置不是普通目录。"),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound && self.own_missing => Ok(true),
            Err(_) => Err("自定义台账不可用；没有创建新库。"),
        }
    }

    // The directory selection is native-only, read-only, and separate from
    // formal scope registration. Canceling the picker never opens a catalog.
    pub fn discard_folder_selection(&self)->Result<(),String>{
        if !self.normal_location||self.has_active_scan_batch(){return Err("请先结束本轮盘点。".into())}
        *self.folder_selection.lock().map_err(|_|"目录选择状态不可用")?=None;Ok(())
    }
    pub fn preview_folder_selected(&self,path:&str)->Result<Value,String>{
        self.discard_folder_selection()?;
        let folder=SelectedOrdinaryFolder::choose(path).map_err(|e|e.message)?;
        let token=self.scan_sequence.fetch_update(Ordering::AcqRel,Ordering::Acquire,|x|x.checked_add(1))
            .map(|id|format!("{id:016x}")).map_err(|_|"目录选择序号不可用")?;
        let mut receipt=folder.receipt();
        receipt["selection_token"]=json!(token);
        receipt["canceled"]=json!(false);
        *self.folder_selection.lock().map_err(|_|"目录选择状态不可用")?=Some(FolderSelection{token,folder});
        Ok(receipt)
    }

    /// The native picker is the only producer of a selected path. This
    /// preview is read-only and keeps just one process-local pending selection.
    pub fn discard_manual_selection(&self)->Result<(),String>{
        *self.manual_selection.lock().map_err(|_|"补录选择状态不可用")?=None;Ok(())
    }
    pub fn preview_manual_selected(&self,path:&str,file:bool)->Result<Value,String>{
        let mut bound=self.bound.try_lock().map_err(|_|"已有盘点正在进行，请稍候。")?;
        if bound.is_none(){
            let catalog=QualificationCatalog::open(&self.data).map_err(|e|e.message)?;
            *bound=Some(QualificationProjects::with_classified_catalog(catalog));
        }
        let preview=bound.as_ref().expect("bound").preview_normal_manual_item(path,file).map_err(|e|e.message)?;
        let mut pending=self.manual_selection.lock().map_err(|_|"补录选择状态不可用")?;
        *pending=None;
        if preview["status"]=="ready"{
            *pending=Some(ManualSelection{token:preview["selection_token"].as_str().ok_or("选择凭证无效")?.to_owned(),
               path:preview["path"].as_str().ok_or("位置无效")?.to_owned(),file,revision:preview["expected_revision"].as_i64().ok_or("修订无效")?});
        }
        Ok(preview)
    }

    pub fn discard_entry_selection(&self)->Result<(),String>{
        *self.entry_selection.lock().map_err(|_|"入口选择状态不可用")?=None;Ok(())
    }
    pub fn preview_entry_selected(&self,id:&str,path:&str)->Result<Value,String>{
        if valid_candidate_id(&json!(id)).is_none(){return Err("候选标识无效".into())}
        if self.has_active_scan_batch(){return Err("请先等待本轮盘点结束。".into())}
        let mut bound=self.bound.try_lock().map_err(|_|"当前盘点正在进行，请稍后")?;
        if bound.is_none(){let catalog=QualificationCatalog::open(&self.data).map_err(|e|e.message)?;*bound=Some(QualificationProjects::with_classified_catalog(catalog));}
        let preview=bound.as_ref().expect("bound").preview_normal_entry(id,path).map_err(|e|e.message)?;
        *self.entry_selection.lock().map_err(|_|"入口选择状态不可用")?=Some(EntrySelection{
            token:preview["selection_token"].as_str().ok_or("选择凭证无效")?.into(),id:id.into(),
            path:preview["path"].as_str().ok_or("路径无效")?.into(),revision:preview["expected_revision"].as_i64().ok_or("版本无效")?});
        Ok(preview)
    }
    fn with_cwd_catalog<T>(&self,action:impl FnOnce(&QualificationCatalog)->Result<T,lpm_core::CoreError>)->Result<T,String>{
        if self.has_active_scan_batch(){return Err("请先等待本轮盘点结束。".into())}
        let mut bound=self.bound.try_lock().map_err(|_|"当前盘点正在进行，请稍后")?;
        if bound.is_none(){
            let catalog=QualificationCatalog::open(&self.data).map_err(|e|e.message)?;
            *bound=Some(QualificationProjects::with_classified_catalog(catalog));
        }
        let catalog=bound.as_ref().expect("bound").normal_cwd_catalog().map_err(|e|e.message)?;
        action(catalog).map_err(|e|e.message)
    }
    pub fn begin_cwd_selection(&self,candidate:&str,entry:&str,revision:i64)->Result<(),String>{
        {
            let mut slot=self.cwd_selection.lock().map_err(|_|"目录选择状态不可用")?;
            *slot=None;
        }
        self.with_cwd_catalog(|catalog|catalog.check_launch_cwd_entry(candidate,entry,revision))
    }
    pub fn preview_cwd_selected(&self,candidate:&str,entry:&str,revision:i64,path:&str)->Result<Value,String>{
        let selection=self.with_cwd_catalog(|catalog|catalog.preview_launch_cwd(candidate,entry,revision,path))?;
        let preview=selection.preview();
        *self.cwd_selection.lock().map_err(|_|"目录选择状态不可用")?=Some(selection);
        Ok(preview)
    }

    pub fn dispatch(&self, raw: Value) -> Value {
        let id = raw
            .get("id")
            .filter(|v| valid_id(v))
            .cloned()
            .unwrap_or(Value::Null);
        let explicit = raw.get("params").is_some();
        let req = match serde_json::from_value::<Request>(raw) {
            Ok(r) if r.jsonrpc == "2.0" && valid_id(&r.id) => r,
            _ => return fault(id, -32600, "ERR_VALIDATION", "请求不是有效 JSON-RPC 信封。"),
        };
        let method = match req.method.as_str() {
            "scope.simple_status" | "scope.simple_begin" | "scope.simple_list" | "scope.simple_undo_preview" | "scope.simple_batch_category_undo_preview" | "scope.simple_batch_visibility_undo_preview"
                if explicit && req.params == json!({}) =>
            {
                req.method.as_str()
            }
            "scope.simple_import" if explicit && scan_import_params(&req.params).is_some() => req.method.as_str(),
            "scope.simple_begin_directory" if explicit && folder_selection_params(&req.params).is_some()=>req.method.as_str(),
            "scope.simple_import_directory" if explicit && scan_control_params(&req.params).is_some()=>req.method.as_str(),
            // Older callers without a new batch token cannot start a scan.
            "scope.simple_import" if explicit && selected_volume(&req.params).is_some() => return batch_stale(req.id),
            "scope.simple_stop" | "scope.simple_finish" if explicit && scan_control_params(&req.params).is_some()=>req.method.as_str(),
            "scope.simple_open_location" if explicit && candidate_id(&req.params).is_some() => req.method.as_str(),
            "scope.simple_launch_candidate" if explicit && launch_params(&req.params).is_some() => req.method.as_str(),
            "scope.simple_confirm_entry" if explicit && entry_confirm_params(&req.params).is_some()=>req.method.as_str(),
            "scope.simple_cancel_entry" | "scope.simple_cancel_cwd" if explicit && entry_cancel_params(&req.params).is_some()=>req.method.as_str(),
            "scope.simple_confirm_cwd" if explicit && cwd_params(&req.params,true).is_some()=>req.method.as_str(),
            "scope.simple_reset_cwd" if explicit && cwd_params(&req.params,false).is_some()=>req.method.as_str(),
            "scope.simple_change_category" if explicit && category_change(&req.params).is_some() => req.method.as_str(),
            "scope.simple_batch_category_preview" if explicit && batch_category_params(&req.params,false).is_some() => req.method.as_str(),
            "scope.simple_batch_category_apply" if explicit && batch_category_params(&req.params,true).is_some() => req.method.as_str(),
            "scope.simple_batch_category_undo" if explicit && batch_category_undo_params(&req.params).is_some() => req.method.as_str(),
            "scope.simple_batch_visibility_preview" if explicit && batch_visibility_params(&req.params,false).is_some() => req.method.as_str(),
            "scope.simple_batch_visibility_apply" if explicit && batch_visibility_params(&req.params,true).is_some() => req.method.as_str(),
            "scope.simple_batch_visibility_undo" if explicit && batch_category_undo_params(&req.params).is_some() => req.method.as_str(),

            "scope.simple_assign_resource" if explicit && resource_assign(&req.params).is_some()=>req.method.as_str(),
            "scope.simple_assign_project_delivery" if explicit && delivery_assign(&req.params).is_some()=>req.method.as_str(),
            "scope.simple_pin_independent" if explicit && independent_pin(&req.params).is_some()=>req.method.as_str(),
            "scope.simple_release_independent" if explicit && component_revoke(&req.params).is_some()=>req.method.as_str(),
            "scope.simple_assign_same_software" if explicit && software_merge_assign(&req.params).is_some()=>req.method.as_str(),
            "scope.simple_revoke_same_software" if explicit && component_revoke(&req.params).is_some()=>req.method.as_str(),
            "scope.simple_revoke_project_delivery" if explicit && component_revoke(&req.params).is_some()=>req.method.as_str(),
            "scope.simple_assign_component" if explicit && component_assign(&req.params).is_some()=>req.method.as_str(),
            "scope.simple_component_rule_advice" if explicit && component_advice_revision(&req.params).is_some()=>req.method.as_str(),
            "scope.simple_component_draft_preview" if explicit && component_advice_revision(&req.params).is_some()=>req.method.as_str(),
            "scope.simple_component_draft_save" if explicit && component_draft_save(&req.params).is_some()=>req.method.as_str(),
            "scope.simple_revoke_resource" if explicit && component_revoke(&req.params).is_some()=>req.method.as_str(),
            "scope.simple_revoke_component" if explicit && component_revoke(&req.params).is_some()=>req.method.as_str(),
            "scope.simple_set_ignored" if explicit && visibility_change(&req.params).is_some() => req.method.as_str(),
            "scope.simple_add_manual" if explicit && manual_add_params(&req.params).is_some()=>req.method.as_str(),
            "scope.simple_undo_recent" if explicit && undo_params(&req.params).is_some()=>req.method.as_str(),
            "scope.simple_cancel_manual_add" if explicit && cancel_manual_params(&req.params).is_some()=>req.method.as_str(),
            "scope.simple_status"
            | "scope.simple_begin"
            | "scope.simple_import"
            | "scope.simple_begin_directory"
            | "scope.simple_import_directory"
            | "scope.simple_stop"
            | "scope.simple_finish"
            | "scope.simple_list"
            | "scope.simple_open_location"
            | "scope.simple_launch_candidate"
            | "scope.simple_confirm_entry"
            | "scope.simple_cancel_entry"
            | "scope.simple_confirm_cwd"
            | "scope.simple_cancel_cwd"
            | "scope.simple_reset_cwd"
            | "scope.simple_change_category"
            | "scope.simple_batch_category_preview"
            | "scope.simple_batch_category_apply"
            | "scope.simple_batch_category_undo_preview"
            | "scope.simple_batch_category_undo"
            | "scope.simple_batch_visibility_preview"
            | "scope.simple_batch_visibility_apply"
            | "scope.simple_batch_visibility_undo_preview"
            | "scope.simple_batch_visibility_undo"
            | "scope.simple_assign_resource"
            | "scope.simple_assign_component"
            | "scope.simple_component_rule_advice"
                | "scope.simple_component_draft_preview"
                | "scope.simple_component_draft_save"
            | "scope.simple_revoke_resource"
            | "scope.simple_assign_project_delivery"
            | "scope.simple_revoke_project_delivery"
            | "scope.simple_pin_independent"
            | "scope.simple_release_independent"
            | "scope.simple_assign_same_software"
            | "scope.simple_revoke_same_software"
            | "scope.simple_revoke_component"
            | "scope.simple_set_ignored"
            | "scope.simple_add_manual"
            | "scope.simple_cancel_manual_add"
            | "scope.simple_undo_preview"
            | "scope.simple_undo_recent" => {
                return fault(req.id, -32602, "ERR_VALIDATION", "简易盘点参数无效。")
            }
            _ => return fault(req.id, -32601, "ERR_VALIDATION", "未知简易盘点方法。"),
        };
        if method=="scope.simple_cancel_entry"{
            let token=entry_cancel_params(&req.params).expect("validated");
            let Ok(mut pending)=self.entry_selection.lock()else{return fault(req.id,-32603,"ERR_INTERNAL","入口选择状态不可用。")};
            if pending.as_ref().is_some_and(|p|p.token==token){*pending=None;return json!({"jsonrpc":"2.0","id":req.id,"result":{"canceled":true}})}
            return fault(req.id,-32009,"ERR_STALE_REVISION","入口选择已失效。");
        }
        if method=="scope.simple_cancel_cwd"{
            let token=entry_cancel_params(&req.params).expect("validated");
            let Ok(mut slot)=self.cwd_selection.lock()else{return fault(req.id,-32603,"ERR_INTERNAL","目录选择状态不可用。")};
            if slot.as_ref().is_some_and(|pending|pending.has_token(token)){
                *slot=None;
                return json!({"jsonrpc":"2.0","id":req.id,"result":{"canceled":true}})
            }
            return fault(req.id,-32009,"ERR_STALE_REVISION","目录选择已失效。");
        }
        // Stop does not acquire the long-lived catalogue/session scan locks.
        // A stale ID can neither cancel nor reset a later batch.
        if method=="scope.simple_stop"{
            let id=scan_control_params(&req.params).expect("validated");
            let batch=match self.scan_batch.lock(){Ok(batch)=>batch,Err(_)=>return fault(req.id,-32603,"ERR_INTERNAL","盘点批次状态不可用。")};
            let Some(active)=batch.as_ref().filter(|b|b.id==id)else{return batch_stale(req.id)};
            let committing=active.stop.request_stop();
            eprintln!("ordinary_scan_stop_requested batch={} entries_at_request={:?} commit_in_progress={committing}",active.id,active.stop.stop_entries());
            return json!({"jsonrpc":"2.0","id":req.id,"result":{"stop_requested":true,"commit_in_progress":committing}});
        }
        let mut bound = match self.bound.try_lock() {
            Ok(x) => x,
            Err(TryLockError::WouldBlock) => {
                return fault(req.id, -32000, "ERR_BUSY", "已有盘点正在进行，请稍候。")
            }
            Err(TryLockError::Poisoned(_)) => {
                return fault(req.id, -32603, "ERR_INTERNAL", "盘点状态不可用，请重开。")
            }
        };
        if method=="scope.simple_finish"{
            let id=scan_control_params(&req.params).expect("validated");
            let Ok(mut slot)=self.scan_batch.lock()else{return fault(req.id,-32603,"ERR_INTERNAL","盘点批次状态不可用。")};
            if !slot.as_ref().is_some_and(|b|b.id==id){return batch_stale(req.id);}
            if let Some(active)=slot.as_ref(){eprintln!("ordinary_scan_finished batch={} stop_requested={} entries_at_request={:?} entries_final={}",active.id,active.stop.is_requested(),active.stop.stop_entries(),active.stop.enumerated());}
            *slot=None;
            return json!({"jsonrpc":"2.0","id":req.id,"result":{"finished":true}});
        }
        if matches!(method,"scope.simple_begin"|"scope.simple_begin_directory"){
            let Ok(slot)=self.scan_batch.lock()else{return fault(req.id,-32603,"ERR_INTERNAL","盘点批次状态不可用。")};
            if slot.is_some(){return fault(req.id,-32000,"ERR_BUSY","请先等待当前盘点结束。");}
        }
        if method == "scope.simple_status" {
            // Status never scans or initializes. A nonempty directory with no
            // catalogue must not be mistaken for a safe first-run location.
            match self.empty_location() {
                Ok(true) if bound.is_none() => {
                    return json!({"jsonrpc":"2.0","id":req.id,"result":{"state":"needs_initialization"}})
                }
                Ok(_) => {}
                Err(message) => return fault(req.id, -32013, "ERR_IO_PERMISSION", message),
            }
            // Re-check actual v10 validity on status even after binding.
            if let Err(e) = QualificationCatalog::open(&self.data) {
                return fault(req.id, rpc_code(e.code), e.code, &e.message);
            }
            return json!({"jsonrpc":"2.0","id":req.id,"result":{"state":"ready"}});
        }
        if bound.is_none() {
            match QualificationCatalog::open(&self.data) {
                Ok(catalog) => *bound = Some(QualificationProjects::with_classified_catalog(catalog)),
                Err(e) => return fault(req.id, rpc_code(e.code), e.code, &e.message),
            }
        }
        if let Some(candidate) = candidate_id(&req.params).filter(|_| method == "scope.simple_open_location") {
            return match bound.as_ref().expect("bound above").open_normal_location(candidate) {
                Ok(()) => json!({"jsonrpc":"2.0","id":req.id,"result":{"opened":true}}),
                Err(e) => fault(req.id, rpc_code(e.code), e.code, &e.message),
            };
        }
        if let Some((id,token,revision))=entry_confirm_params(&req.params).filter(|_|method=="scope.simple_confirm_entry"){
            if self.has_active_scan_batch(){return fault(req.id,-32000,"ERR_BUSY","请先等待本轮盘点结束。")}
            let Ok(mut slot)=self.entry_selection.lock()else{return fault(req.id,-32603,"ERR_INTERNAL","入口选择状态不可用。")};
            if !slot.as_ref().is_some_and(|p|p.token==token&&p.id==id&&p.revision==revision){
                return fault(req.id,-32009,"ERR_STALE_REVISION","入口选择已失效，请重新选择。");
            }
            let selection=slot.take().expect("validated");drop(slot);
            return match bound.as_ref().expect("bound").confirm_normal_entry(id,&selection.path,token,revision){
                Ok(value)=>json!({"jsonrpc":"2.0","id":req.id,"result":value}),Err(e)=>fault(req.id,rpc_code(e.code),e.code,&e.message)
            };
        }
        if matches!(method,"scope.simple_confirm_cwd"|"scope.simple_reset_cwd"){
            if self.has_active_scan_batch(){return fault(req.id,-32000,"ERR_BUSY","请先等待本轮盘点结束。")}
            let (id,entry,revision,token)=cwd_params(&req.params,method=="scope.simple_confirm_cwd").expect("validated");
            let result=bound.as_ref().expect("bound").normal_cwd_catalog().and_then(|catalog|{
                if let Some(token)=token{
                    let mut slot=self.cwd_selection.lock().map_err(|_|lpm_core::CoreError{
                        code:"ERR_INTERNAL",message:"目录选择状态不可用。".into()})?;
                    let stale=||lpm_core::CoreError{code:"ERR_STALE_REVISION",message:"目录选择已失效，请重新选择。".into()};
                    if !slot.as_ref().is_some_and(|p|p.matches(id,entry,token,revision)){return Err(stale());}
                    let selection=slot.take().ok_or_else(stale)?;
                    drop(slot);
                    catalog.confirm_launch_cwd(selection)
                }else{
                    catalog.reset_launch_cwd(id,entry,revision)
                }
            });
            return match result{
                Ok(value)=>json!({"jsonrpc":"2.0","id":req.id,"result":value}),
                Err(e)=>fault(req.id,rpc_code(e.code),e.code,&e.message),
            };
        }
        if let Some((candidate,selection))=launch_params(&req.params).filter(|_|method=="scope.simple_launch_candidate"){
            if self.has_active_scan_batch(){return fault(req.id,-32000,"ERR_BUSY","请先等待本轮盘点结束。")}
            return match bound.as_ref().expect("bound above").launch_normal_candidate(candidate,selection){
                Ok(value)=>json!({"jsonrpc":"2.0","id":req.id,"result":value}),
                Err(e)=>fault(req.id,rpc_code(e.code),e.code,&e.message),
            };
        }
        if matches!(method,"scope.simple_assign_resource"|"scope.simple_revoke_resource"){
            if self.has_active_scan_batch(){return fault(req.id,-32000,"ERR_BUSY","请等待本轮盘点结束。")}
            let result=bound.as_ref().expect("bound").normal_cwd_catalog().and_then(|catalog|{
                if method=="scope.simple_assign_resource"{
                    let (resource,consumer,revision)=resource_assign(&req.params).expect("validated");
                    catalog.assign_shared_resource(resource,consumer,revision)
                }else{
                    let (target,revision)=component_revoke(&req.params).expect("validated");
                    catalog.revoke_shared_resource(target,revision)
                }
            });
            return match result{Ok(value)=>json!({"jsonrpc":"2.0","id":req.id,"result":value}),Err(e)=>fault(req.id,rpc_code(e.code),e.code,&e.message)};
        }
        if matches!(method,"scope.simple_pin_independent"|"scope.simple_release_independent"){
            if self.has_active_scan_batch(){return fault(req.id,-32000,"ERR_BUSY","请等待本轮盘点结束。")}
            let result=bound.as_ref().expect("bound").normal_cwd_catalog().and_then(|catalog|{
                if method=="scope.simple_pin_independent"{
                    let (id,revision)=independent_pin(&req.params).expect("validated");
                    catalog.pin_independent(id,revision)
                }else{
                    let (target,revision)=component_revoke(&req.params).expect("validated");
                    catalog.release_independent_pin(target,revision)
                }
            });
            return match result{Ok(value)=>json!({"jsonrpc":"2.0","id":req.id,"result":value}),Err(e)=>fault(req.id,rpc_code(e.code),e.code,&e.message)};
        }
        if matches!(method,"scope.simple_assign_same_software"|"scope.simple_revoke_same_software"){
            if self.has_active_scan_batch(){return fault(req.id,-32000,"ERR_BUSY","请等待本轮盘点结束。")}
            let result=bound.as_ref().expect("bound").normal_cwd_catalog().and_then(|catalog|{
                if method=="scope.simple_assign_same_software"{
                    let (main,member,revision)=software_merge_assign(&req.params).expect("validated");
                    catalog.assign_same_software_merge(main,member,revision)
                }else{
                    let (target,revision)=component_revoke(&req.params).expect("validated");
                    catalog.revoke_same_software_merge(target,revision)
                }
            });
            return match result{Ok(value)=>json!({"jsonrpc":"2.0","id":req.id,"result":value}),Err(e)=>fault(req.id,rpc_code(e.code),e.code,&e.message)};
        }
        if matches!(method,"scope.simple_assign_project_delivery"|"scope.simple_revoke_project_delivery"){
            if self.has_active_scan_batch(){return fault(req.id,-32000,"ERR_BUSY","请等待本轮盘点结束。")}
            let result=bound.as_ref().expect("bound").normal_cwd_catalog().and_then(|catalog|{
                if method=="scope.simple_assign_project_delivery"{
                    let (main,website,revision)=delivery_assign(&req.params).expect("validated");
                    catalog.assign_project_delivery(main,website,revision)
                }else{
                    let (target,revision)=component_revoke(&req.params).expect("validated");
                    catalog.revoke_project_delivery(target,revision)
                }
            });
            return match result{Ok(value)=>json!({"jsonrpc":"2.0","id":req.id,"result":value}),Err(e)=>fault(req.id,rpc_code(e.code),e.code,&e.message)};
        }
        if method=="scope.simple_component_rule_advice"{
            if !self.normal_location{return fault(req.id,-32014,"ERR_AUTH_DENIED","只允许普通项目库查看配套纠错建议。")}
            if self.has_active_scan_batch(){return fault(req.id,-32000,"ERR_BUSY","请等待本轮盘点结束。")}
            let revision=component_advice_revision(&req.params).expect("validated");
            let result=bound.as_ref().expect("bound").normal_cwd_catalog().and_then(|catalog|catalog.component_rule_advice(revision));
            if self.has_active_scan_batch(){return fault(req.id,-32000,"ERR_BUSY","请等待本轮盘点结束。")}
            return match result{Ok(value)=>json!({"jsonrpc":"2.0","id":req.id,"result":value}),Err(e)=>fault(req.id,rpc_code(e.code),e.code,&e.message)};
        }
        if matches!(method,"scope.simple_component_draft_preview"|"scope.simple_component_draft_save"){
            if !self.normal_location{return fault(req.id,-32014,"ERR_AUTH_DENIED","只允许普通项目库从已核配套纠错创建禁用草案。")}
            if self.has_active_scan_batch(){return fault(req.id,-32000,"ERR_BUSY","请等待本轮盘点结束。")}
            let result=bound.as_ref().expect("bound").normal_cwd_catalog().and_then(|catalog|{
                if method=="scope.simple_component_draft_preview"{
                    catalog.component_rule_draft_preview(component_advice_revision(&req.params).expect("validated"))
                }else{
                    let (revision,digest,confirm)=component_draft_save(&req.params).expect("validated");
                    catalog.component_rule_draft_save(revision,digest,confirm)
                }
            });
            return match result{Ok(value)=>json!({"jsonrpc":"2.0","id":req.id,"result":value}),Err(e)=>fault(req.id,rpc_code(e.code),e.code,&e.message)};
        }
        if matches!(method,"scope.simple_assign_component"|"scope.simple_revoke_component"){
            if self.has_active_scan_batch(){return fault(req.id,-32000,"ERR_BUSY","请等待本轮盘点结束。")}
            let result=bound.as_ref().expect("bound").normal_cwd_catalog().and_then(|catalog|{
                if method=="scope.simple_assign_component"{
                    let (child,owner,revision)=component_assign(&req.params).expect("validated");
                    catalog.assign_exclusive_component(child,owner,revision)
                }else{
                    let (target,revision)=component_revoke(&req.params).expect("validated");
                    catalog.revoke_exclusive_component(target,revision)
                }
            });
            return match result{Ok(value)=>json!({"jsonrpc":"2.0","id":req.id,"result":value}),Err(e)=>fault(req.id,rpc_code(e.code),e.code,&e.message)};
        }

        if matches!(method,"scope.simple_batch_visibility_preview"|"scope.simple_batch_visibility_apply"|"scope.simple_batch_visibility_undo_preview"|"scope.simple_batch_visibility_undo"){
            if self.has_active_scan_batch(){return fault(req.id,-32000,"ERR_BUSY","请等待本轮盘点结束。")}
            let result=bound.as_ref().expect("bound above").normal_cwd_catalog().and_then(|catalog|{
                match method{
                    "scope.simple_batch_visibility_preview"|"scope.simple_batch_visibility_apply"=>{
                        let (ids,ignored,revision,digest)=batch_visibility_params(&req.params,method=="scope.simple_batch_visibility_apply").expect("validated");
                        if let Some(digest)=digest{catalog.apply_batch_visibility(&ids,ignored,revision,digest)}
                        else{catalog.preview_batch_visibility(&ids,ignored,revision)}
                    }
                    "scope.simple_batch_visibility_undo_preview"=>catalog.preview_batch_visibility_undo(),
                    _=>{let (batch,revision)=batch_category_undo_params(&req.params).expect("validated");catalog.undo_batch_visibility(batch,revision)}
                }
            });
            return match result{Ok(value)=>json!({"jsonrpc":"2.0","id":req.id,"result":value}),Err(e)=>fault(req.id,rpc_code(e.code),e.code,&e.message)};
        }
        if matches!(method,"scope.simple_batch_category_preview"|"scope.simple_batch_category_apply"|"scope.simple_batch_category_undo_preview"|"scope.simple_batch_category_undo"){
            if self.has_active_scan_batch(){return fault(req.id,-32000,"ERR_BUSY","请等待本轮盘点结束。")}
            let result=bound.as_ref().expect("bound above").normal_cwd_catalog().and_then(|catalog|{
                match method{
                    "scope.simple_batch_category_preview"|"scope.simple_batch_category_apply"=>{
                        let (ids,category,revision,digest)=batch_category_params(&req.params,method=="scope.simple_batch_category_apply").expect("validated");
                        if let Some(digest)=digest{catalog.apply_batch_category(&ids,category,revision,digest)}
                        else{catalog.preview_batch_category(&ids,category,revision)}
                    }
                    "scope.simple_batch_category_undo_preview"=>catalog.preview_batch_category_undo(),
                    _=>{let (batch,revision)=batch_category_undo_params(&req.params).expect("validated");catalog.undo_batch_category(batch,revision)}
                }
            });
            return match result{Ok(value)=>json!({"jsonrpc":"2.0","id":req.id,"result":value}),Err(e)=>fault(req.id,rpc_code(e.code),e.code,&e.message)};
        }
        if let Some((candidate, category, revision)) = category_change(&req.params).filter(|_| method == "scope.simple_change_category") {
            return match bound.as_ref().expect("bound above").change_normal_category(candidate, category, revision) {
                Ok(value) => json!({"jsonrpc":"2.0","id":req.id,"result":value}),
                Err(e) => fault(req.id, rpc_code(e.code), e.code, &e.message),
            };
        }
        if let Some((candidate,ignored,revision))=visibility_change(&req.params).filter(|_|method=="scope.simple_set_ignored"){
            return match bound.as_ref().expect("bound above").set_normal_ignored(candidate,ignored,revision){
                Ok(value)=>json!({"jsonrpc":"2.0","id":req.id,"result":value}),
                Err(e)=>fault(req.id,rpc_code(e.code),e.code,&e.message),
            };
        }
        if method=="scope.simple_undo_preview"{
            return match bound.as_ref().expect("bound above").preview_normal_undo(){
                Ok(value)=>json!({"jsonrpc":"2.0","id":req.id,"result":value}),
                Err(e)=>fault(req.id,rpc_code(e.code),e.code,&e.message),
            };
        }
        if let Some((id,target,revision))=undo_params(&req.params).filter(|_|method=="scope.simple_undo_recent"){
            return match bound.as_ref().expect("bound above").undo_normal_action(id,target,revision){
                Ok(value)=>json!({"jsonrpc":"2.0","id":req.id,"result":value}),
                Err(e)=>fault(req.id,rpc_code(e.code),e.code,&e.message),
            };
        }
        if method=="scope.simple_cancel_manual_add"{
            let token=cancel_manual_params(&req.params).expect("validated");
            let Ok(mut pending)=self.manual_selection.lock()else{return fault(req.id,-32603,"ERR_INTERNAL","补录状态不可用")};
            if pending.as_ref().is_some_and(|p|p.token==token){*pending=None}
            return json!({"jsonrpc":"2.0","id":req.id,"result":{"canceled":true}})
        }
        if method=="scope.simple_add_manual"{
            let (token,name,category,revision)=manual_add_params(&req.params).expect("validated");
            let Ok(mut pending)=self.manual_selection.lock()else{return fault(req.id,-32603,"ERR_INTERNAL","补录状态不可用")};
            if !pending.as_ref().is_some_and(|p|p.token==token&&p.revision==revision){
                return fault(req.id,-32000,"ERR_STALE_REVISION","请重新使用系统窗口选择对象。")
            }
            let chosen=pending.take().expect("matched");drop(pending);
            return match bound.as_ref().expect("bound above").add_normal_manual_item(&chosen.path,chosen.file,token,name,category,revision){
                Ok(value)=>json!({"jsonrpc":"2.0","id":req.id,"result":value}),
                Err(e)=>fault(req.id,rpc_code(e.code),e.code,&e.message),
            }
        }
        let catalog=bound.as_ref().expect("bound above");
        if method=="scope.simple_begin_directory"{
            if !self.normal_location{return fault(req.id,-32014,"ERR_AUTH_DENIED","只允许普通窗口选择本机目录。");}
            let token=folder_selection_params(&req.params).expect("validated");
            let Ok(mut pending)=self.folder_selection.lock()else{return fault(req.id,-32603,"ERR_INTERNAL","目录选择状态不可用。")};
            if !pending.as_ref().is_some_and(|p|p.token==token){return batch_stale(req.id);}
            let folder=pending.take().expect("matched").folder;
            let mut result=folder.receipt();
            let id=match self.scan_sequence.fetch_update(Ordering::AcqRel,Ordering::Acquire,|x|x.checked_add(1)){
                Ok(id)=>format!("{id:016x}"),Err(_)=>return fault(req.id,-32603,"ERR_INTERNAL","盘点批次序号不可用。")
            };
            let Ok(mut slot)=self.scan_batch.lock()else{return fault(req.id,-32603,"ERR_INTERNAL","盘点批次状态不可用。")};
            *slot=Some(ScanBatch{id:id.clone(),stop:Arc::new(ScanCancellation::default()),scope:ScanScope::Directory(Some(folder))});
            result["scan_id"]=json!(id);
            return json!({"jsonrpc":"2.0","id":req.id,"result":result});
        }
        let mut result=if method=="scope.simple_import_directory"{
            let scan=scan_control_params(&req.params).expect("validated");
            let (folder,stop)={
                let Ok(mut slot)=self.scan_batch.lock()else{return fault(req.id,-32603,"ERR_INTERNAL","盘点批次状态不可用。")};
                let Some(active)=slot.as_mut().filter(|b|b.id==scan)else{return batch_stale(req.id)};
                let ScanScope::Directory(folder)=&mut active.scope else{return batch_stale(req.id)};
                let Some(folder)=folder.take()else{return batch_stale(req.id)};
                (folder,active.stop.clone())
            };
            if stop.is_requested(){return fault(req.id,rpc_code("ERR_SCAN_CANCELED"),"ERR_SCAN_CANCELED","本次目录盘点已停止；未提交新观察。");}
            match catalog.import_normal_folder_stoppable(&folder,&stop){
                Ok(value)=>json!({"jsonrpc":"2.0","id":req.id,"result":value}),
                Err(e)=>fault(req.id.clone(),rpc_code(e.code),e.code,&e.message),
            }
        }else if method=="scope.simple_import"{
            let (letter,volume,scan)=scan_import_params(&req.params).expect("validated");
            let active=match self.scan_batch.lock(){
                Ok(slot)=>slot.as_ref().filter(|batch|batch.id==scan&&matches!(batch.scope,ScanScope::FixedVolumes)).cloned(),
                Err(_)=>return fault(req.id,-32603,"ERR_INTERNAL","盘点批次状态不可用。")
            };
            let Some(active)=active else{return batch_stale(req.id)};
            if active.stop.is_requested(){return fault(req.id,rpc_code("ERR_SCAN_CANCELED"),"ERR_SCAN_CANCELED","本次盘点已停止；未完成的盘未提交。");}
            match catalog.import_normal_stoppable(letter,volume,&active.stop){
                Ok(value)=>json!({"jsonrpc":"2.0","id":req.id,"result":value}),
                Err(e)=>{if e.code=="ERR_SCAN_CANCELED"{eprintln!("ordinary_scan_canceled batch={} drive={} entries_at_request={:?} entries_final={}",active.id,letter,active.stop.stop_entries(),active.stop.enumerated());} fault(req.id.clone(),rpc_code(e.code),e.code,&e.message)},
            }
        }else{
            let shared_method=match method{
                "scope.simple_begin"=>"scope.begin_classified_volumes",
                "scope.simple_list"=>"scope.provisional_list",
                _=>unreachable!()
            };
            catalog.dispatch(json!({"jsonrpc":"2.0","id":req.id,"method":shared_method,"params":req.params}))
        };
        if method=="scope.simple_begin"&&result.get("result").is_some(){
            result["result"]["historical_roots"]=catalog.normal_historical_drive_roots().unwrap_or(Value::Null);
            let id=match self.scan_sequence.fetch_update(Ordering::AcqRel,Ordering::Acquire,|x|x.checked_add(1)){
                Ok(id)=>format!("{id:016x}"),Err(_)=>return fault(req.id,-32603,"ERR_INTERNAL","盘点批次序号不可用。")
            };
            let Ok(mut slot)=self.scan_batch.lock()else{return fault(req.id,-32603,"ERR_INTERNAL","盘点批次状态不可用。")};
            *slot=Some(ScanBatch{id:id.clone(),stop:Arc::new(ScanCancellation::default()),scope:ScanScope::FixedVolumes});
            if let Ok(mut pending)=self.folder_selection.lock(){*pending=None;}
            result["result"]["scan_id"]=json!(id);
        }
        if matches!(method,"scope.simple_import"|"scope.simple_import_directory") && result.get("result").is_some() {
            // The full internally trusted report was already saved, with all
            // R18 evidence. Simple UI only needs its exact receipt and gaps.
            let value = &result["result"];
            let vaults=value["report"]["resource_collections"]["items"].as_array();
            let bundles=value["report"]["bundle_collections"]["items"].as_array();
            let automatic=["automatic_project_classification","automatic_rust_classification","automatic_node_classification"].iter()
                .flat_map(|key|value["report"][*key]["groups"].as_array().into_iter().flatten())
                .filter(|row|row["category"]=="project"&&!vaults.is_some_and(|items|items.iter().any(|vault|vault["proof"]["status"]=="verified"&&vault["relative_root"]==row["relative_root"]))&&!bundles.is_some_and(|items|items.iter().any(|bundle|bundle["proof"]["status"]=="verified"&&bundle["relative_root"]==row["relative_root"])))
                .filter_map(|row|row["relative_root"].as_str()).collect::<std::collections::BTreeSet<_>>().len();
            let installed = value["report"]["automatic_installed_classification"]["groups"]
                .as_array().map_or(0, |groups| groups.iter().filter(|row|row["category"]=="installed").count());
            let coverage = &value["report"]["automatic_installed_classification"];
            let independent=coverage["groups"].as_array().map_or(0,|rows|rows.iter().filter(|r|r["category"]=="installed"&&r["proof"]["independent_entry"]["policy"]=="installed_literal_app_paths_entry_v1").count());
            let registry_partial = coverage["registry_complete"] != true
                || coverage["registry_fields_complete"] != true;
            let position_limited = ["positions_over_budget","position_unavailable","position_identity_mismatch","position_identity_changed","registration_position_uncertain"]
                .iter().any(|key| coverage["scope_counts"][*key].as_u64().is_some_and(|count| count > 0));
            let archive=&value["report"]["archive_files"];
            let archive_count=archive["items"].as_array().map_or(0,|items|items.iter().filter(|i|i["proof"]["status"]=="verified").count());
            let archive_unverified=archive["unverified"].as_u64().unwrap_or(0)+archive["withheld"].as_u64().unwrap_or(0)+archive["msi"]["unverified"].as_u64().unwrap_or(0)+archive["msi"]["withheld"].as_u64().unwrap_or(0)+archive["items"].as_array().map_or(0,|items|items.iter().filter(|i|i["proof"]["status"]=="pending").count() as u64);
            let mut summary=json!({"saved":value["saved"],"gaps":value["report"]["inventory"]["gaps"],"gap_reasons":gap_reasons(&value["report"]),"automatic_archive_files":archive_count,"archive_unverified":archive_unverified,
                "automatic_project_groups":automatic,"automatic_installed_groups":installed,
                "installation_coverage":{"registry_partial":registry_partial,"position_limited":position_limited}});
            if let Some(models)=value["report"].get("model_files") {
                if let Some(items)=models["items"].as_array() {
                    summary["automatic_model_files"]=json!(items.iter().filter(|row|row["proof"]["status"]=="verified").count());
                    summary["model_unverified"]=json!(models["unverified"].as_u64().unwrap_or(0)
                        +models["withheld"].as_u64().unwrap_or(0)
                        +models["safetensors"]["unverified"].as_u64().unwrap_or(0)
                        +models["safetensors"]["withheld"].as_u64().unwrap_or(0)
                        +items.iter().filter(|row|row["proof"]["status"]=="pending").count() as u64);
                }
            }
            if let Some(items)=vaults {
                summary["automatic_resource_collections"]=json!(items.iter().filter(|row|row["proof"]["status"]=="verified").count());
                summary["resource_unverified"]=json!(value["report"]["resource_collections"]["withheld"].as_u64().unwrap_or(0)
                    +items.iter().filter(|row|row["proof"]["status"]=="pending").count() as u64);
            }
            if let Some(items)=bundles {
                let tools=items.iter().filter(|row|row["proof"]["status"]=="independent"&&row["proof"]["reason"]=="conda_base_tool_v1").count();
                if tools>0 {summary["automatic_conda_tools"]=json!(tools);}
                summary["automatic_bundle_collections"]=json!(items.iter().filter(|row|row["proof"]["status"]=="verified").count());
                summary["bundle_unverified"]=json!(value["report"]["bundle_collections"]["withheld"].as_u64().unwrap_or(0)
                    +items.iter().filter(|row|row["proof"]["status"]=="pending").count() as u64);
            }
            if independent>0{summary["automatic_independent_software"]=json!(independent);}
            if let Some(rows)=value["report"]["automatic_portable_classification"]["groups"].as_array(){
                let n=rows.len();if n>0{summary["automatic_portable_groups"]=json!(n);}
            }
            result["result"] = summary;
        }
        result
    }
}

// A summary from the saved native report, never a diagnostic guessed from
// an exception string. Planned exclusions/depth boundaries are not gaps.
fn gap_reasons(report:&Value)->Value {
    let Some(total)=report["inventory"]["gaps"].as_u64() else {return Value::Null};
    let Some(coverage)=report["coverage"].as_array() else {return Value::Null};
    let mut counts=std::collections::BTreeMap::<&'static str,u64>::new();
    for entry in coverage.iter().filter(|row|row["status"]=="gap"){
        let kind=match entry["reason"].as_str(){
            Some("permission_denied")=>"permission_denied",
            Some("offline_or_nonlocal")=>"offline_or_nonlocal",
            Some("missing")=>"missing",
            Some("identity_unavailable"|"changed_during_enumeration"|"entry_changed_or_unsafe")=>"identity_or_changed",
            _=>"other",
        };
        *counts.entry(kind).or_default()+=1;
    }
    if counts.values().sum::<u64>()!=total{return Value::Null}
    json!(counts)
}

#[cfg(test)]
#[test]
fn simple_gap_reasons_are_native_counts_only_not_planned_boundaries(){
    let report=json!({"inventory":{"gaps":5},"coverage":[
        {"status":"planned_boundary","reason":"permission_denied"},
        {"status":"planned_boundary","reason":"configured_depth"},
        {"status":"gap","reason":"permission_denied"},
        {"status":"gap","reason":"offline_or_nonlocal"},
        {"status":"gap","reason":"missing"},
        {"status":"gap","reason":"changed_during_enumeration"},
        {"status":"gap","reason":"new_unknown_reason"}
    ]});
    assert_eq!(gap_reasons(&report),json!({"permission_denied":1,"offline_or_nonlocal":1,"missing":1,"identity_or_changed":1,"other":1}));
    assert_eq!(gap_reasons(&json!({"inventory":{"gaps":2},"coverage":[]})),Value::Null);
    assert_eq!(gap_reasons(&json!({"inventory":{"gaps":0},"coverage":[{"status":"planned_boundary","reason":"configured_depth"}]})),json!({}));
}

#[cfg(test)]
#[test]
fn ordinary_stop_bypasses_scan_lock_is_idempotent_and_cannot_cancel_newer_batch(){
    let t=tempfile::tempdir().unwrap();let host=SimpleInventory::new(t.path().join("unused"),false);
    let old=ScanBatch{id:"0000000000000001".into(),stop:Arc::new(ScanCancellation::default()),scope:ScanScope::FixedVolumes};
    let next=ScanBatch{id:"0000000000000002".into(),stop:Arc::new(ScanCancellation::default()),scope:ScanScope::FixedVolumes};
    *host.scan_batch.lock().unwrap()=Some(old.clone());
    let bound=host.bound.lock().unwrap();
    let call=|method:&str,params:Value|host.dispatch(json!({"jsonrpc":"2.0","id":1,"method":method,"params":params}));
    assert_eq!(call("scope.simple_stop",json!({"scan_id":old.id}))["result"]["stop_requested"],true);
    assert!(old.stop.is_requested());
    assert_eq!(call("scope.simple_stop",json!({"scan_id":old.id}))["result"]["stop_requested"],true);
    assert_eq!(call("scope.simple_finish",json!({"scan_id":old.id}))["error"]["data"]["internal_code"],"ERR_BUSY");
    drop(bound);
    assert_eq!(call("scope.simple_finish",json!({"scan_id":old.id}))["result"]["finished"],true);
    *host.scan_batch.lock().unwrap()=Some(next.clone());
    assert_eq!(call("scope.simple_stop",json!({"scan_id":old.id}))["error"]["data"]["internal_code"],"ERR_STALE_REVISION");
    assert_eq!(call("scope.simple_stop",json!({"scan_id":next.id,"path":"C:\\"}))["error"]["code"],-32602);
    assert!(!next.stop.is_requested());
    assert!(!host.data.exists());
    assert!(scan_import_params(&json!({"letter":"C","volume_id":"win-12345678","scan_id":next.id})).is_some());
    assert!(scan_import_params(&json!({"letter":"C","volume_id":"win-12345678","scan_id":next.id,"path":"C:\\"})).is_none());
}

#[cfg(test)]
#[test]
fn close_recovery_only_retires_quiescent_batch_and_does_not_touch_catalog(){
    let t=tempfile::tempdir().unwrap();let path=t.path().join("not-a-catalog");
    let host=SimpleInventory::new(path.clone(),false);
    let batch=ScanBatch{id:"0000000000000001".into(),stop:Arc::new(ScanCancellation::default()),scope:ScanScope::FixedVolumes};
    *host.scan_batch.lock().unwrap()=Some(batch.clone());
    let held=host.bound.lock().unwrap();
    assert!(host.retire_idle_batch_for_exit().is_err());assert!(host.has_active_scan_batch());assert!(!batch.stop.is_requested());
    drop(held);
    host.retire_idle_batch_for_exit().unwrap();assert!(!host.has_active_scan_batch());assert!(batch.stop.is_requested());
    assert!(!path.exists());
}

#[cfg(test)]
mod tests;

#[cfg(test)]
#[test]
fn ordinary_launch_does_not_accept_arbitrary_paths_arguments_or_unknown_id(){
 let tmp=tempfile::tempdir().unwrap();let missing=tmp.path().join("catalog");
 let host=SimpleInventory::new(missing.clone(),true);let id="a".repeat(64);
 for params in [json!({"candidate_id":id,"path":"D:/tool.exe"}),json!({"candidate_id":id,"args":[]}),
    json!({"candidate_id":id,"cwd":"D:/"}),json!({"candidate_id":id,"environment":{}}),json!({"candidate_id":"bad"}),json!({})]{
  let request=json!({"jsonrpc":"2.0","id":1,"method":"scope.simple_launch_candidate","params":params});
  assert!(is_simple_request(&request));assert_eq!(host.dispatch(request)["error"]["code"],-32602);assert!(!missing.exists());
 }
 let data=tmp.path().join("initialized");std::fs::create_dir(&data).unwrap();lpm_core::initialize(&data).unwrap();
 let host=SimpleInventory::new(data.clone(),true);
 let before=std::fs::read(data.join("catalog.sqlite3")).unwrap();
 let response=host.dispatch(json!({"jsonrpc":"2.0","id":1,"method":"scope.simple_launch_candidate","params":{"candidate_id":id}}));
 assert_eq!(response["error"]["data"]["internal_code"],"ERR_LAUNCH_UNAVAILABLE");
 assert_eq!(std::fs::read(data.join("catalog.sqlite3")).unwrap(),before);
}

#[cfg(test)]
#[test]
fn manual_entry_confirmation_rejects_renderer_path_and_unconfirmed_or_missing_picker(){
 let tmp=tempfile::tempdir().unwrap();let data=tmp.path().join("catalog");let id="a".repeat(64);let token="b".repeat(64);
 let host=SimpleInventory::new(data.clone(),true);
 for p in [json!({"candidate_id":id,"selection_token":token,"expected_revision":1,"confirm":false}),
    json!({"candidate_id":id,"selection_token":token,"expected_revision":1,"confirm":true,"path":"D:/arbitrary.exe"}),
    json!({"candidate_id":id,"selection_token":token,"expected_revision":1,"confirm":true,"args":[]}),
    json!({"candidate_id":id,"selection_token":"bad","expected_revision":1,"confirm":true})]{
  assert_eq!(host.dispatch(json!({"jsonrpc":"2.0","id":1,"method":"scope.simple_confirm_entry","params":p}))["error"]["code"],-32602);
  assert!(!data.exists());
 }
 std::fs::create_dir(&data).unwrap();lpm_core::initialize(&data).unwrap();
 let before=std::fs::read(data.join("catalog.sqlite3")).unwrap();
 assert_eq!(host.dispatch(json!({"jsonrpc":"2.0","id":1,"method":"scope.simple_confirm_entry","params":{"candidate_id":id,"selection_token":token,"expected_revision":1,"confirm":true}}))["error"]["code"],-32009);
 assert_eq!(host.dispatch(json!({"jsonrpc":"2.0","id":1,"method":"scope.simple_cancel_entry","params":{"selection_token":token}}))["error"]["code"],-32009);
 assert_eq!(std::fs::read(data.join("catalog.sqlite3")).unwrap(),before);
}

#[cfg(test)]
#[test]
fn selected_launch_rejects_unbound_parameters_before_catalog_access() {
    let tmp=tempfile::tempdir().unwrap();
    let path=tmp.path().join("missing");
    let host=SimpleInventory::new(path.clone(),true);
    let id="a".repeat(64);
    let entry="b".repeat(64);
    let valid=json!({"candidate_id":id,"entry_id":entry,"expected_revision":1});
    assert_eq!(launch_params(&valid),Some((id.as_str(),Some((entry.as_str(),1)))));
    let call=|params|host.dispatch(json!({"jsonrpc":"2.0","id":1,"method":"scope.simple_launch_candidate","params":params}));
    for (name,value) in [("path",json!("D:/arbitrary.exe")),("args",json!([])),("cwd",json!("D:/")),("env",json!({}))] {
        let mut params=valid.clone();
        params[name]=value;
        assert_eq!(call(params)["error"]["code"],-32602);
    }
    for params in [json!({"candidate_id":id,"entry_id":entry}),
        json!({"candidate_id":id,"entry_id":"bad","expected_revision":1}),
        json!({"candidate_id":id,"entry_id":entry,"expected_revision":0})] {
        assert_eq!(call(params)["error"]["code"],-32602);
    }
    assert!(!path.exists());
}

#[cfg(test)]
#[test]
fn cwd_confirmation_rejects_paths_arguments_and_missing_native_selection() {
    let tmp=tempfile::tempdir().unwrap();
    let missing=tmp.path().join("missing");
    let host=SimpleInventory::new(missing.clone(),true);
    let candidate="a".repeat(64);
    let entry="b".repeat(64);
    let token="c".repeat(64);
    let base=json!({"candidate_id":candidate,"entry_id":entry,"selection_token":token,"expected_revision":1,"confirm":true});
    let call=|host:&SimpleInventory,method:&str,params| {
        let request=json!({"jsonrpc":"2.0","id":1,"method":method,"params":params});
        assert!(is_simple_request(&request));
        host.dispatch(request)
    };
    for (key,value) in [("path",json!("D:/outside")),("args",json!([])),("cwd",json!("D:/")),("confirm",json!(false)),("entry_id",json!("bad"))] {
        let mut invalid=base.clone();
        invalid[key]=value;
        assert_eq!(call(&host,"scope.simple_confirm_cwd",invalid)["error"]["code"],-32602);
    }
    assert_eq!(call(&host,"scope.simple_reset_cwd",base.clone())["error"]["code"],-32602);
    assert!(!missing.exists());
    let data=tmp.path().join("catalog");
    std::fs::create_dir(&data).unwrap();
    lpm_core::initialize(&data).unwrap();
    let host=SimpleInventory::new(data.clone(),false);
    let before=std::fs::read(data.join("catalog.sqlite3")).unwrap();
    assert_eq!(call(&host,"scope.simple_confirm_cwd",base)["error"]["code"],-32009);
    assert_eq!(call(&host,"scope.simple_cancel_cwd",json!({"selection_token":token}))["error"]["code"],-32009);
    assert_eq!(call(&host,"scope.simple_reset_cwd",json!({"candidate_id":candidate,"entry_id":entry,"expected_revision":1,"confirm":true}))["error"]["code"],-32009);
    assert_eq!(std::fs::read(data.join("catalog.sqlite3")).unwrap(),before);
}

#[cfg(test)]
#[test]
fn selected_folder_renderer_cannot_supply_arbitrary_path(){
    let t=tempfile::tempdir().unwrap();let missing=t.path().join("data");
    let host=SimpleInventory::new_normal(missing.clone(),true);
    for (method,params) in [
        ("scope.simple_begin_directory",json!({"path":"G:\\anywhere"})),
        ("scope.simple_import_directory",json!({"scan_id":"0000000000000001","path":"G:\\anywhere"})),
        ("scope.simple_begin_directory",json!({"selection_token":"bad"})),
    ]{
        let request=json!({"jsonrpc":"2.0","id":1,"method":method,"params":params});
        assert!(is_simple_request(&request));
        assert_eq!(host.dispatch(request)["error"]["code"],-32602);
        assert!(!missing.exists());
    }
}

#[cfg(all(test,windows))]
#[test]
fn native_selected_folder_token_cancel_and_single_dispatch_use_existing_batch_guard(){
    let t=tempfile::tempdir().unwrap();let root=t.path().join("root");let data=t.path().join("data");
    fs::create_dir_all(root.join("child")).unwrap();fs::write(root.join("child/model.gguf"),
        include_bytes!("../../lpm-scanner/src/shallow_gguf_format/fixture/basic.gguf")).unwrap();
    let host=SimpleInventory::new_normal(data.clone(),true);
    let selected=host.preview_folder_selected(root.to_str().unwrap()).unwrap();
    assert!(selected["selection_token"].is_string());host.discard_folder_selection().unwrap();
    assert!(!data.exists(),"picker cancellation cannot initialize catalog");
    fs::create_dir(&data).unwrap();lpm_core::initialize(&data).unwrap();
    let call=|method,params|host.dispatch(json!({"jsonrpc":"2.0","id":1,"method":method,"params":params}));
    let begin=|token:&Value|call("scope.simple_begin_directory",json!({"selection_token":token}));
    assert!(begin(&selected["selection_token"]).get("error").is_some());
    let selection=host.preview_folder_selected(root.to_str().unwrap()).unwrap();
    let batch=begin(&selection["selection_token"]);let id=batch["result"]["scan_id"].as_str().unwrap();
    assert_eq!(batch["result"]["scope"],"directory");assert!(host.has_active_scan_batch());
    assert!(call("scope.simple_stop",json!({"scan_id":id}))["result"]["stop_requested"]==true);
    assert_eq!(call("scope.simple_import_directory",json!({"scan_id":id}))["error"]["data"]["internal_code"],"ERR_SCAN_CANCELED");
    assert_eq!(call("scope.simple_finish",json!({"scan_id":id}))["result"]["finished"],true);
    assert!(call("scope.simple_list",json!({}))["result"]["items"].as_array().unwrap().is_empty());
    let selection=host.preview_folder_selected(root.to_str().unwrap()).unwrap();
    let batch=begin(&selection["selection_token"]);let id=batch["result"]["scan_id"].as_str().unwrap();
    assert!(call("scope.simple_import",json!({"scan_id":id,"letter":"G","volume_id":selection["root_identity"]["volume_id"]})).get("error").is_some());
    let imported=call("scope.simple_import_directory",json!({"scan_id":id}));
    assert_eq!(imported["result"]["automatic_model_files"],1,"{imported}");
    assert!(call("scope.simple_import_directory",json!({"scan_id":id})).get("error").is_some());
    assert_eq!(call("scope.simple_finish",json!({"scan_id":id}))["result"]["finished"],true);
    assert_eq!(call("scope.simple_list",json!({}))["result"]["items"].as_array().unwrap().iter().filter(|r|r["category"]=="model").count(),1);
}

#[cfg(test)]
#[test]
fn exclusive_component_rpc_rejects_unconfirmed_self_arbitrary_paths_and_stale_shapes(){
    let t=tempfile::tempdir().unwrap();let absent=t.path().join("absent");
    let host=SimpleInventory::new_normal(absent.clone(),true);let a="a".repeat(64);let b="b".repeat(64);
    for (method,p) in [
        ("scope.simple_assign_component",json!({"candidate_id":a,"owner_id":b,"expected_revision":2,"confirm":false})),
        ("scope.simple_assign_component",json!({"candidate_id":a,"owner_id":a,"expected_revision":2,"confirm":true})),
        ("scope.simple_assign_component",json!({"candidate_id":a,"owner_id":b,"expected_revision":2,"confirm":true,"path":"G:/arbitrary"})),
        ("scope.simple_revoke_component",json!({"relation_revision":3,"expected_revision":2,"confirm":true})),
        ("scope.simple_revoke_component",json!({"relation_revision":2,"expected_revision":2,"confirm":false})),
    ]{
        let req=json!({"jsonrpc":"2.0","id":1,"method":method,"params":p});
        assert!(is_simple_request(&req));assert_eq!(host.dispatch(req)["error"]["code"],-32602);assert!(!absent.exists());
    }
}

#[cfg(test)]
#[test]
fn shared_resource_rpc_rejects_unconfirmed_self_arbitrary_paths_and_stale_shapes(){
    let t=tempfile::tempdir().unwrap();let absent=t.path().join("absent");
    let host=SimpleInventory::new_normal(absent.clone(),true);let a="a".repeat(64);let b="b".repeat(64);
    for (method,p) in [
        ("scope.simple_assign_resource",json!({"resource_id":a,"consumer_id":b,"expected_revision":2,"confirm":false})),
        ("scope.simple_assign_resource",json!({"resource_id":a,"consumer_id":a,"expected_revision":2,"confirm":true})),
        ("scope.simple_assign_resource",json!({"resource_id":a,"consumer_id":b,"expected_revision":2,"confirm":true,"path":"G:/arbitrary"})),
        ("scope.simple_revoke_resource",json!({"relation_revision":3,"expected_revision":2,"confirm":true})),
        ("scope.simple_revoke_resource",json!({"relation_revision":2,"expected_revision":2,"confirm":false})),
    ]{
        let req=json!({"jsonrpc":"2.0","id":1,"method":method,"params":p});
        assert!(is_simple_request(&req));assert_eq!(host.dispatch(req)["error"]["code"],-32602);assert!(!absent.exists());
    }
}

#[cfg(test)]
#[test]
fn project_delivery_rpc_requires_explicit_exact_existing_ids(){
    let t=tempfile::tempdir().unwrap();let absent=t.path().join("absent");
    let host=SimpleInventory::new_normal(absent.clone(),true);let a="a".repeat(64);let b="b".repeat(64);
    for (method,p) in [
        ("scope.simple_assign_project_delivery",json!({"main_id":a,"website_id":b,"expected_revision":2,"confirm":false})),
        ("scope.simple_assign_project_delivery",json!({"main_id":a,"website_id":a,"expected_revision":2,"confirm":true})),
        ("scope.simple_assign_project_delivery",json!({"main_id":a,"website_id":b,"expected_revision":2,"confirm":true,"path":"G:/arbitrary"})),
        ("scope.simple_revoke_project_delivery",json!({"relation_revision":3,"expected_revision":2,"confirm":true})),
        ("scope.simple_revoke_project_delivery",json!({"relation_revision":2,"expected_revision":2,"confirm":false})),
    ]{
        let req=json!({"jsonrpc":"2.0","id":1,"method":method,"params":p});
        assert!(is_simple_request(&req));assert_eq!(host.dispatch(req)["error"]["code"],-32602);assert!(!absent.exists());
    }
}

#[cfg(test)]
#[test]
fn same_software_rpc_requires_explicit_exact_existing_ids(){
    let t=tempfile::tempdir().unwrap();let absent=t.path().join("absent");
    let host=SimpleInventory::new_normal(absent.clone(),true);let a="a".repeat(64);let b="b".repeat(64);
    for (method,p) in [
        ("scope.simple_assign_same_software",json!({"main_id":a,"member_id":b,"expected_revision":2,"confirm":false})),
        ("scope.simple_assign_same_software",json!({"main_id":a,"member_id":a,"expected_revision":2,"confirm":true})),
        ("scope.simple_assign_same_software",json!({"main_id":a,"member_id":b,"expected_revision":2,"confirm":true,"preferred_entry_id":a})),
        ("scope.simple_revoke_same_software",json!({"relation_revision":3,"expected_revision":2,"confirm":true})),
        ("scope.simple_revoke_same_software",json!({"relation_revision":2,"expected_revision":2,"confirm":false})),
    ]{
        let req=json!({"jsonrpc":"2.0","id":1,"method":method,"params":p});
        assert!(is_simple_request(&req));assert_eq!(host.dispatch(req)["error"]["code"],-32602);assert!(!absent.exists());
    }
}

#[cfg(test)]
#[test]
fn independent_pin_requires_explicit_confirmation_and_revision_before_catalog_access(){
    let tmp=tempfile::tempdir().unwrap();let missing=tmp.path().join("catalog");let host=SimpleInventory::new_normal(missing.clone(),true);let a="a".repeat(64);
    for (method,params) in [
        ("scope.simple_pin_independent",json!({"candidate_id":a,"expected_revision":2,"confirm":false})),
        ("scope.simple_pin_independent",json!({"candidate_id":a,"expected_revision":0,"confirm":true})),
        ("scope.simple_pin_independent",json!({"candidate_id":a,"expected_revision":2,"confirm":true,"path":"D:/arbitrary"})),
        ("scope.simple_release_independent",json!({"relation_revision":3,"expected_revision":2,"confirm":true})),
        ("scope.simple_release_independent",json!({"relation_revision":2,"expected_revision":2,"confirm":false})),
    ]{
        let req=json!({"jsonrpc":"2.0","id":1,"method":method,"params":params});
        assert!(is_simple_request(&req));assert_eq!(host.dispatch(req)["error"]["code"],-32602);assert!(!missing.exists());
    }
}

#[cfg(test)]
#[test]
fn ordinary_batch_category_boundary_rejects_malformed_without_initializing() {
    let temp=tempfile::tempdir().unwrap();
    let missing=temp.path().join("never-created");
    let host=SimpleInventory::new_normal(missing.clone(),false);
    let a="a".repeat(64);let b="b".repeat(64);
    let preview="scope.simple_batch_category_preview";
    let apply="scope.simple_batch_category_apply";
    let undo="scope.simple_batch_category_undo";
    for (method,params) in [
        (preview,json!({"candidate_ids":[],"category":"model","expected_revision":2})),
        (preview,json!({"candidate_ids":[a,a],"category":"model","expected_revision":2})),
        (preview,json!({"candidate_ids":[a],"category":"unclassified","expected_revision":2})),
        (preview,json!({"candidate_ids":[a,b],"category":"model","expected_revision":2,"path":"G:/untrusted"})),
        (preview,json!({"candidate_ids":vec![a.clone();501],"category":"model","expected_revision":2})),
        (apply,json!({"candidate_ids":[a,b],"category":"model","expected_revision":2,"digest":a,"confirm":false})),
        (apply,json!({"candidate_ids":[a],"category":"model","expected_revision":2,"digest":"invalid","confirm":true})),
        (apply,json!({"candidate_ids":[a],"category":"model","expected_revision":2,"digest":a,"confirm":true,"path":"G:/untrusted"})),
        (undo,json!({"batch_id":"bad","expected_revision":2,"confirm":true})),
        (undo,json!({"batch_id":"a".repeat(32),"expected_revision":2,"confirm":false})),
        ("scope.simple_batch_category_undo_preview",json!({"now":true})),
    ] {
        let req=json!({"jsonrpc":"2.0","id":1,"method":method,"params":params});
        assert!(is_simple_request(&req));
        assert_eq!(host.dispatch(req)["error"]["code"],-32602, "{method}");
        assert!(!missing.exists());
    }
}

#[cfg(test)]
#[test]
fn ordinary_batch_visibility_boundary_rejects_malformed_without_initializing(){
    let temp=tempfile::tempdir().unwrap();let missing=temp.path().join("never-created");
    let host=SimpleInventory::new_normal(missing.clone(),false);
    let a="a".repeat(64);
    let p="scope.simple_batch_visibility_preview";let apply="scope.simple_batch_visibility_apply";let u="scope.simple_batch_visibility_undo";
    for (method,params) in [
        (p,json!({"candidate_ids":[],"ignored":true,"expected_revision":2})),
        (p,json!({"candidate_ids":[a,a],"ignored":true,"expected_revision":2})),
        (p,json!({"candidate_ids":[a],"ignored":"true","expected_revision":2})),
        (p,json!({"candidate_ids":[a],"ignored":true,"expected_revision":2,"path":"G:/untrusted"})),
        (p,json!({"candidate_ids":(0..501).map(|i|format!("{i:064x}")).collect::<Vec<_>>(),"ignored":true,"expected_revision":2})),
        (apply,json!({"candidate_ids":[a],"ignored":true,"expected_revision":2,"digest":a,"confirm":false})),
        (apply,json!({"candidate_ids":[a],"ignored":true,"expected_revision":2,"digest":"invalid","confirm":true})),
        (u,json!({"batch_id":"bad","expected_revision":2,"confirm":true})),
        (u,json!({"batch_id":"a".repeat(32),"expected_revision":2,"confirm":false})),
        ("scope.simple_batch_visibility_undo_preview",json!({"extra":true})),
    ]{
        let req=json!({"jsonrpc":"2.0","id":1,"method":method,"params":params});assert!(is_simple_request(&req));
        assert_eq!(host.dispatch(req)["error"]["code"],-32602,"{method}");assert!(!missing.exists());
    }
    for (method,params) in [
        (p,json!({"candidate_ids":[a],"ignored":true,"expected_revision":2})),
        (apply,json!({"candidate_ids":[a],"ignored":true,"expected_revision":2,"digest":a,"confirm":true})),
        (u,json!({"batch_id":"a".repeat(32),"expected_revision":2,"confirm":true})),
        ("scope.simple_batch_visibility_undo_preview",json!({})),
    ]{
        let req=json!({"jsonrpc":"2.0","id":1,"method":method,"params":params});
        assert_eq!(super::dispatch(&missing,req)["error"]["code"],-32601,"{method}");assert!(!missing.exists());
    }
}

#[cfg(test)]
#[test]
fn ordinary_batch_visibility_waits_for_active_scan(){
    let temp=tempfile::tempdir().unwrap();let db=temp.path().join("catalog");
    fs::create_dir(&db).unwrap();lpm_core::initialize(&db).unwrap();
    let host=SimpleInventory::new_normal(db.clone(),false);
    *host.scan_batch.lock().unwrap()=Some(ScanBatch{id:"0000000000000001".into(),stop:Arc::new(ScanCancellation::default()),scope:ScanScope::FixedVolumes});
    let valid="a".repeat(64);
    for (method,params) in [
        ("scope.simple_batch_visibility_preview",json!({"candidate_ids":[valid],"ignored":true,"expected_revision":1})),
        ("scope.simple_batch_visibility_apply",json!({"candidate_ids":[valid],"ignored":true,"expected_revision":1,"digest":valid,"confirm":true})),
        ("scope.simple_batch_visibility_undo",json!({"batch_id":"a".repeat(32),"expected_revision":1,"confirm":true})),
        ("scope.simple_batch_visibility_undo_preview",json!({})),
    ]{
        let r=host.dispatch(json!({"jsonrpc":"2.0","id":1,"method":method,"params":params}));
        assert_eq!(r["error"]["data"]["internal_code"],"ERR_BUSY","{method}: {r}");
    }
}

#[cfg(test)]
#[test]
fn ordinary_component_advice_boundary_read_only_and_waits_for_scan(){
    let temp=tempfile::tempdir().unwrap();let missing=temp.path().join("never-created");
    let method="scope.simple_component_rule_advice";
    let host=SimpleInventory::new_normal(missing.clone(),false);
    for p in [json!({}),json!({"expected_revision":0}),json!({"expected_revision":"2"}),
        json!({"expected_revision":2,"root":"G:/arbitrary"}),json!({"expected_revision":2,"confirm":true})]{
        let req=json!({"jsonrpc":"2.0","id":1,"method":method,"params":p});assert!(is_simple_request(&req));
        assert_eq!(host.dispatch(req)["error"]["code"],-32602);assert!(!missing.exists());
    }
    let valid=json!({"jsonrpc":"2.0","id":1,"method":method,"params":{"expected_revision":2}});
    assert_eq!(super::dispatch(&missing,valid.clone())["error"]["code"],-32601);assert!(!missing.exists());
    let db=temp.path().join("catalog");fs::create_dir(&db).unwrap();lpm_core::initialize(&db).unwrap();
    let host=SimpleInventory::new_normal(db.clone(),false);
    *host.scan_batch.lock().unwrap()=Some(ScanBatch{id:"0000000000000001".into(),stop:Arc::new(ScanCancellation::default()),scope:ScanScope::FixedVolumes});
    let busy=host.dispatch(valid);assert_eq!(busy["error"]["data"]["internal_code"],"ERR_BUSY");
    let listing=QualificationCatalog::open(&db).unwrap().list_normal_roles().unwrap();let revision=listing["global_revision"].as_i64().unwrap();
    *host.scan_batch.lock().unwrap()=None;
    let req=json!({"jsonrpc":"2.0","id":1,"method":method,"params":{"expected_revision":revision}});
    assert_eq!(SimpleInventory::new(db.clone(),false).dispatch(req.clone())["error"]["data"]["internal_code"],"ERR_AUTH_DENIED");
    let value=host.dispatch(req);assert_eq!(value["result"]["pure_read"],true);assert_eq!(value["result"]["writes_rules"],false);
    assert_eq!(QualificationCatalog::open(&db).unwrap().list_normal_roles().unwrap(),listing);
}

#[cfg(test)]
mod ordinary_component_draft_boundary;
