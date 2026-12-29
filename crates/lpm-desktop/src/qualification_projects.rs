//! Shared guarded fixed-volume bridge. The opt-in qualification host binds
//! explicitly; the normal shell uses the narrow simple-inventory adapter.
use super::{fault, rpc_code, valid_id, Request};
use lpm_core::{volume_project_preview::VolumeProjectSession, QualificationCatalog};
use serde_json::{json, Value};
use std::sync::{Mutex, TryLockError};

#[derive(Default)]
pub struct QualificationProjects {
    session: Mutex<VolumeProjectSession>,
    catalog: Option<QualificationCatalog>,
    classify_projects: bool,
}

impl QualificationProjects {
    pub fn with_catalog(catalog: QualificationCatalog) -> Self {
        Self { session: Mutex::default(), catalog: Some(catalog), classify_projects:false }
    }

    /// The ordinary product opts into the new bounded classification. The
    /// existing qualification entry never calls this constructor.
    pub fn with_classified_catalog(catalog:QualificationCatalog)->Self{
        Self{session:Mutex::default(),catalog:Some(catalog),classify_projects:true}
    }

    pub(super) fn open_normal_location(&self, id: &str) -> Result<(), lpm_core::CoreError> {
        self.catalog.as_ref().filter(|_| self.classify_projects)
            .ok_or_else(|| lpm_core::CoreError {
                code: "ERR_AUTH_DENIED",
                message: "请先打开普通项目库。".into(),
            })?
            .open_candidate_location(id)
    }

    pub(super) fn launch_normal_candidate(&self,id:&str,selection:Option<(&str,i64)>)->Result<Value,lpm_core::CoreError>{
        let catalog = self.catalog.as_ref().filter(|_|self.classify_projects)
            .ok_or_else(||lpm_core::CoreError{code:"ERR_AUTH_DENIED",message:"请先打开普通项目库。".into()})?;
        match selection {
            Some((entry,revision))=>catalog.launch_candidate_entry(id,entry,revision),
            None=>catalog.launch_candidate(id),
        }
    }

    pub(super) fn import_normal_folder_stoppable(&self,folder:&lpm_core::volume_project_preview::SelectedOrdinaryFolder,stop:&lpm_core::volume_project_preview::ScanCancellation)->Result<Value,lpm_core::CoreError>{
        let catalog=self.catalog.as_ref().filter(|_|self.classify_projects)
            .ok_or_else(||lpm_core::CoreError{code:"ERR_AUTH_DENIED",message:"请先打开普通项目库。".into()})?;
        folder.import_stoppable(catalog,stop)
    }

    pub(super) fn normal_cwd_catalog(&self)->Result<&QualificationCatalog,lpm_core::CoreError>{
        self.catalog.as_ref().filter(|_|self.classify_projects)
            .ok_or_else(||lpm_core::CoreError{code:"ERR_AUTH_DENIED",message:"请先打开普通项目库。".into()})
    }

    pub(super) fn preview_normal_entry(&self,id:&str,path:&str)->Result<Value,lpm_core::CoreError>{
        self.catalog.as_ref().filter(|_|self.classify_projects)
          .ok_or_else(||lpm_core::CoreError{code:"ERR_AUTH_DENIED",message:"请先打开普通项目库。".into()})?
          .preview_manual_entry(id,path)
    }
    pub(super) fn confirm_normal_entry(&self,id:&str,path:&str,token:&str,revision:i64)->Result<Value,lpm_core::CoreError>{
        self.catalog.as_ref().filter(|_|self.classify_projects)
          .ok_or_else(||lpm_core::CoreError{code:"ERR_AUTH_DENIED",message:"请先打开普通项目库。".into()})?
          .confirm_manual_entry(id,path,token,revision)
    }
    pub(super) fn change_normal_category(&self, id: &str, category: &str, revision: i64) -> Result<Value, lpm_core::CoreError> {
        self.catalog.as_ref().filter(|_| self.classify_projects)
            .ok_or_else(||lpm_core::CoreError{code:"ERR_AUTH_DENIED",message:"请先打开普通项目库。".into()})?
            .change_candidate_category(id, category, revision)
    }
    pub(super) fn set_normal_ignored(&self,id:&str,ignored:bool,revision:i64)->Result<Value,lpm_core::CoreError>{
        self.catalog.as_ref().filter(|_| self.classify_projects)
            .ok_or_else(||lpm_core::CoreError{code:"ERR_AUTH_DENIED",message:"请先打开普通项目库。".into()})?
            .set_candidate_ignored(id,ignored,revision)
    }

    pub(super) fn preview_normal_undo(&self)->Result<Value,lpm_core::CoreError>{
        self.catalog.as_ref().filter(|_|self.classify_projects).ok_or_else(||lpm_core::CoreError{code:"ERR_AUTH_DENIED",message:"请先打开普通项目库。".into()})?.preview_recent_undo()
    }

    pub(super) fn undo_normal_action(&self,id:&str,target:i64,revision:i64)->Result<Value,lpm_core::CoreError>{
        self.catalog.as_ref().filter(|_|self.classify_projects).ok_or_else(||lpm_core::CoreError{code:"ERR_AUTH_DENIED",message:"请先打开普通项目库。".into()})?.undo_recent_action(id,target,revision)
    }

    pub(super) fn preview_normal_manual_item(&self,path:&str,file:bool)->Result<Value,lpm_core::CoreError>{
        self.catalog.as_ref().filter(|_|self.classify_projects).ok_or_else(||lpm_core::CoreError{code:"ERR_AUTH_DENIED",message:"请先打开普通项目库。".into()})?.preview_manual_item(path,file)
    }
    pub(super) fn add_normal_manual_item(&self,path:&str,file:bool,token:&str,name:&str,category:&str,revision:i64)->Result<Value,lpm_core::CoreError>{
        self.catalog.as_ref().filter(|_|self.classify_projects).ok_or_else(||lpm_core::CoreError{code:"ERR_AUTH_DENIED",message:"请先打开普通项目库。".into()})?.add_manual_item(path,file,token,name,category,revision)
    }

    pub(super) fn normal_historical_drive_roots(&self) -> Result<Value, lpm_core::CoreError> {
        self.catalog.as_ref().filter(|_| self.classify_projects)
            .ok_or_else(||lpm_core::CoreError{code:"ERR_AUTH_DENIED",message:"请先打开普通项目库。".into()})?
            .normal_historical_drive_roots()
    }

    /// Ordinary import with a batch-owned stop token. Qualification and CLI
    /// callers retain the existing independent, non-stoppable preview contract.
    pub(super) fn import_normal_stoppable(&self,letter:char,volume_id:&str,stop:&lpm_core::volume_project_preview::ScanCancellation)->Result<Value,lpm_core::CoreError>{
        let catalog=self.catalog.as_ref().filter(|_|self.classify_projects)
            .ok_or_else(||lpm_core::CoreError{code:"ERR_AUTH_DENIED",message:"请先打开普通项目库。".into()})?;
        let mut session=self.session.try_lock().map_err(|_|lpm_core::CoreError{code:"ERR_BUSY",message:"已有盘点正在进行，请稍候。".into()})?;
        session.import_projects_classified_stoppable(letter,volume_id,catalog,stop)
    }

    pub fn dispatch(&self, raw: Value) -> Value {
        let id = raw
            .get("id")
            .filter(|v| valid_id(v))
            .cloned()
            .unwrap_or(Value::Null);
        let explicit_params = raw.get("params").is_some();
        let req = match serde_json::from_value::<Request>(raw) {
            Ok(r) if r.jsonrpc == "2.0" && valid_id(&r.id) => r,
            _ => return fault(id, -32600, "ERR_VALIDATION", "请求不是有效 JSON-RPC 信封。"),
        };
        let selected = match req.method.as_str() {
            "scope.preview_volumes" if explicit_params && req.params == json!({}) => None,
            "scope.begin_classified_volumes" if self.classify_projects && explicit_params && req.params == json!({}) => None,
            "scope.preview_volumes" => {
                return fault(req.id, -32602, "ERR_VALIDATION", "盘符预览不接受参数。")
            }
            "scope.provisional_list" if explicit_params && req.params == json!({}) => None,
            "scope.provisional_list" => return fault(req.id,-32602,"ERR_VALIDATION","暂定库查询不接受参数。"),
            "scope.preview_volume_projects" | "scope.import_volume_provisional" if explicit_params => {
                match selected_volume(&req.params) {
                    Some(value) => Some(value),
                    None => {
                        return fault(
                            req.id,
                            -32602,
                            "ERR_VALIDATION",
                            "须使用已显示的固定盘符及卷身份。",
                        )
                    }
                }
            }
            "scope.preview_volume_projects" | "scope.import_volume_provisional" => {
                return fault(req.id, -32602, "ERR_VALIDATION", "缺少固定盘选择。")
            }
            _ => return fault(req.id, -32601, "ERR_VALIDATION", "未知只读预览方法。"),
        };
        if matches!(req.method.as_str(),"scope.import_volume_provisional"|"scope.provisional_list") && self.catalog.is_none() {
            return fault(req.id,-32602,"ERR_VALIDATION","本窗口未指定独立暂定台账，只能只读预览。");
        }
        // Keep enumeration and scan mutually exclusive without blocking the
        // WebView or queuing an accidental repeated request.
        let mut session = match self.session.try_lock() {
            Ok(guard) => guard,
            Err(TryLockError::WouldBlock) => {
                return fault(req.id, -32000, "ERR_BUSY", "已有只读预览正在进行，请稍候。")
            }
            Err(TryLockError::Poisoned(_)) => {
                return fault(
                    req.id,
                    -32603,
                    "ERR_INTERNAL",
                    "预览状态不可用，请重启独立资格窗口。",
                )
            }
        };
        let result = match (req.method.as_str(), selected) {
            ("scope.begin_classified_volumes", None) => session.begin_classified().map(|mut data| {
                data["provisional_save_enabled"] = json!(true);
                data
            }),
            ("scope.preview_volumes", None) => session.read_volumes().map(|mut data| {
                if self.catalog.is_some() { data["provisional_save_enabled"]=json!(true); }
                data
            }),
            ("scope.provisional_list", None) => {
                let catalog = self.catalog.as_ref().expect("bound above");
                if self.classify_projects { catalog.list_normal_roles() } else { catalog.list() }
            },
            ("scope.import_volume_provisional", Some((letter,id))) => {
                let catalog=self.catalog.as_ref().expect("bound above");
                if self.classify_projects {session.import_projects_classified(letter,id,catalog)}
                else {session.import_projects(letter,id,catalog)}
            },
            ("scope.preview_volume_projects", Some((letter,id))) => session.preview_projects(letter,id),
            _ => return fault(req.id,-32602,"ERR_VALIDATION","请求字段无效。"),
        };
        match result {
            Ok(data) => json!({"jsonrpc":"2.0","id":req.id,"result":data}),
            Err(err) => fault(req.id, rpc_code(err.code), err.code, &err.message),
        }
    }
}

pub(super) fn selected_volume(params: &Value) -> Option<(char, &str)> {
    let fields = params.as_object()?;
    if fields.len() != 2 {
        return None;
    }
    let letter = fields.get("letter")?.as_str()?;
    let volume_id = fields.get("volume_id")?.as_str()?;
    if letter.len() != 1
        || !letter.as_bytes()[0].is_ascii_uppercase()
        || volume_id.len() != 12
        || !volume_id.starts_with("win-")
        || !volume_id[4..]
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
    {
        return None;
    }
    Some((letter.as_bytes()[0] as char, volume_id))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn rpc(method: &str, params: Value) -> Value {
        json!({"jsonrpc":"2.0","id":7,"method":method,"params":params})
    }

    #[test]
    fn narrow_rpc_contract_and_busy() {
        let host = QualificationProjects::default();
        for params in [
            json!({}),
            json!(null),
            json!({"letter":"C:","volume_id":"win-12345678"}),
            json!({"letter":"c","volume_id":"win-12345678"}),
            json!({"letter":"C","volume_id":"arbitrary"}),
            json!({"letter":"C","volume_id":"win-12345678","path":"C:\\"}),
            json!({"letter":"C","volume_id":"win-12345678","catalog":"C:\\"}),
        ] {
            assert_eq!(
                host.dispatch(rpc("scope.preview_volume_projects", params))["error"]["code"],
                -32602
            );
        }
        let request = rpc(
            "scope.preview_volume_projects",
            json!({"letter":"C","volume_id":"win-12345678"}),
        );
        let mut missing = request.clone();
        missing.as_object_mut().unwrap().remove("params");
        assert_eq!(host.dispatch(missing)["error"]["code"], -32602);
        let mut invalid = request.clone();
        invalid["path"] = json!("D:\\");
        assert_eq!(host.dispatch(invalid)["error"]["code"], -32600);
        for method in [
            "discovery.prepare",
            "scope.save",
            "catalog.initialize",
            "scope.preview_volume_projects ",
        ] {
            assert_eq!(
                host.dispatch(rpc(method, json!({})))["error"]["code"],
                -32601
            );
        }
        let guard = host.session.lock().unwrap();
        assert_eq!(
            host.dispatch(request.clone())["error"]["data"]["internal_code"],
            "ERR_BUSY"
        );
        assert_eq!(
            host.dispatch(rpc("scope.preview_volumes", json!({})))["error"]["data"]
                ["internal_code"],
            "ERR_BUSY"
        );
        drop(guard);
        assert_eq!(
            host.dispatch(request)["error"]["data"]["internal_code"],
            "ERR_STALE_REVISION"
        );
    }

    #[cfg(not(windows))]
    #[test]
    fn unsupported_real_host_does_not_offer_volume() {
        let host = QualificationProjects::default();
        let data = host.dispatch(rpc("scope.preview_volumes", json!({})));
        assert_eq!(data["result"]["state"], "unsupported");
        let reply = host.dispatch(rpc(
            "scope.preview_volume_projects",
            json!({"letter":"C","volume_id":"win-12345678"}),
        ));
        assert_eq!(
            reply["error"]["data"]["internal_code"],
            "ERR_STALE_REVISION"
        );
    }
}

#[cfg(test)]
mod qualification_save_tests;
