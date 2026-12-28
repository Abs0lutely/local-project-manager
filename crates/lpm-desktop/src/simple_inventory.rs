//! Normal desktop's simple-mode adapter. Only normal desktop's existing
//! data-directory/instance claim can call this; there is no renderer path or
//! arbitrary report input. All observations and persistence use R18's bridge.
use super::{
    fault, layout_path,
    qualification_projects::{selected_volume, QualificationProjects},
    rpc_code, valid_id, Request,
};
use lpm_core::QualificationCatalog;
use serde_json::{json, Value};
use std::{
    fs,
    path::PathBuf,
    sync::{Mutex, TryLockError},
};

pub fn is_simple_request(raw: &Value) -> bool {
    matches!(
        raw.get("method").and_then(Value::as_str),
        Some(
            "scope.simple_status"
                | "scope.simple_begin"
                | "scope.simple_import"
                | "scope.simple_list"
                | "scope.simple_open_location"
                | "scope.simple_change_category"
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

fn category_change(params: &Value) -> Option<(&str, &str, i64)> {
    let params = params.as_object().filter(|values| values.len() == 3)?;
    let id = valid_candidate_id(params.get("candidate_id")?)?;
    let category = params.get("category")?.as_str().filter(|category| QualificationCatalog::valid_manual_category(category))?;
    let revision = params.get("expected_revision")?.as_i64().filter(|revision| *revision > 0)?;
    Some((id, category, revision))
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

struct ManualSelection{token:String,path:String,file:bool,revision:i64}

pub struct SimpleInventory {
    data: PathBuf,
    own_missing: bool,
    bound: Mutex<Option<QualificationProjects>>,
    manual_selection: Mutex<Option<ManualSelection>>,
}

impl SimpleInventory {
    pub fn new(data: PathBuf, own_missing: bool) -> Self {
        Self {
            data,
            own_missing,
            bound: Mutex::new(None),
            manual_selection: Mutex::new(None),
        }
    }

    // Read-only; permit first-run initialization only for an actually empty
    // ordinary folder or the app-owned prospective catalogue directory.
    fn empty_location(&self) -> Result<bool, &'static str> {
        layout_path(&self.data)?;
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
            "scope.simple_status" | "scope.simple_begin" | "scope.simple_list" | "scope.simple_undo_preview"
                if explicit && req.params == json!({}) =>
            {
                req.method.as_str()
            }
            "scope.simple_import" if explicit && selected_volume(&req.params).is_some() => {
                req.method.as_str()
            }
            "scope.simple_open_location" if explicit && candidate_id(&req.params).is_some() => req.method.as_str(),
            "scope.simple_change_category" if explicit && category_change(&req.params).is_some() => req.method.as_str(),
            "scope.simple_set_ignored" if explicit && visibility_change(&req.params).is_some() => req.method.as_str(),
            "scope.simple_add_manual" if explicit && manual_add_params(&req.params).is_some()=>req.method.as_str(),
            "scope.simple_undo_recent" if explicit && undo_params(&req.params).is_some()=>req.method.as_str(),
            "scope.simple_cancel_manual_add" if explicit && cancel_manual_params(&req.params).is_some()=>req.method.as_str(),
            "scope.simple_status"
            | "scope.simple_begin"
            | "scope.simple_import"
            | "scope.simple_list"
            | "scope.simple_open_location"
            | "scope.simple_change_category"
            | "scope.simple_set_ignored"
            | "scope.simple_add_manual"
            | "scope.simple_cancel_manual_add"
            | "scope.simple_undo_preview"
            | "scope.simple_undo_recent" => {
                return fault(req.id, -32602, "ERR_VALIDATION", "简易盘点参数无效。")
            }
            _ => return fault(req.id, -32601, "ERR_VALIDATION", "未知简易盘点方法。"),
        };
        let mut bound = match self.bound.try_lock() {
            Ok(x) => x,
            Err(TryLockError::WouldBlock) => {
                return fault(req.id, -32000, "ERR_BUSY", "已有盘点正在进行，请稍候。")
            }
            Err(TryLockError::Poisoned(_)) => {
                return fault(req.id, -32603, "ERR_INTERNAL", "盘点状态不可用，请重开。")
            }
        };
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
        let shared_method = match method {
            "scope.simple_begin" => "scope.begin_classified_volumes",
            "scope.simple_import" => "scope.import_volume_provisional",
            "scope.simple_list" => "scope.provisional_list",
            _ => unreachable!(),
        };
        let mut result = bound.as_ref().expect("bound above").dispatch(json!({
            "jsonrpc":"2.0","id":req.id,"method":shared_method,"params":req.params
        }));
        if method == "scope.simple_begin" && result.get("result").is_some() {
            // The ordinary result can name previously saved drive letters that
            // are not in today's enumeration. A failed history read is unknown,
            // not a claim that there were no old roots.
            result["result"]["historical_roots"] = bound.as_ref().expect("bound above")
                .normal_historical_drive_roots().unwrap_or(Value::Null);
        }
        if method == "scope.simple_import" && result.get("result").is_some() {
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
                summary["automatic_bundle_collections"]=json!(items.iter().filter(|row|row["proof"]["status"]=="verified").count());
                summary["bundle_unverified"]=json!(value["report"]["bundle_collections"]["withheld"].as_u64().unwrap_or(0)
                    +items.iter().filter(|row|row["proof"]["status"]=="pending").count() as u64);
            }
            if independent>0{summary["automatic_independent_software"]=json!(independent);}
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
mod tests;
