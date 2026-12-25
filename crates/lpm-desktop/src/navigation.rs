//! Native trusted request parser and last navigation result; never scans or launches.
use serde_json::{json, Value};
use std::{ffi::OsString, path::{Path, PathBuf}, sync::Mutex};

pub fn launch_path(args: impl IntoIterator<Item=OsString>) -> Result<Option<PathBuf>, &'static str> {
    let mut args = args.into_iter();
    let Some(flag) = args.next() else { return Ok(None) };
    let path = if flag=="--locate" {
        args.next().ok_or("--locate 缺少本机绝对路径。")?
    } else {
        flag
    };
    if args.next().is_some() { return Err("一次只定位一个已登记项目。") }
    let path = PathBuf::from(path);
    let Some(s) = path.to_str() else { return Err("路径含无法识别的字符。") };
    if !path.is_absolute() || s.chars().any(char::is_control) || s.encode_utf16().count() > 32767 {
        return Err("请选择一个有效的本机绝对路径。");
    }
    #[cfg(windows)]
    {
        use std::path::{Component, Prefix};
        if !matches!(path.components().next(), Some(Component::Prefix(p)) if matches!(p.kind(), Prefix::Disk(_)))
            || s[2..].contains(':') {
            return Err("仅支持本机盘符路径，不接受网络、设备或数据流路径。");
        }
    }
    Ok(Some(path))
}

#[derive(Default)]
pub struct Navigation(Mutex<Nav>);
#[derive(Default)]
struct Nav { sequence: u64, last: Option<Value> }

impl Navigation {
    pub fn status(&self) -> Value {
        let state = self.0.lock().unwrap_or_else(|p|p.into_inner());
        json!({"sequence":state.sequence,"result":state.last})
    }
    pub fn locate(&self, catalog: &Path, path: &Path) -> Value {
        let result = match path.to_str() {
            Some(p) => match lpm_core::invoke_from(catalog,"assets.locate",json!({"path":p}),lpm_core::ActorKind::Gui) {
                Ok(v) => v.get("data").filter(|d|d.is_object()).cloned().unwrap_or(v),
                Err(e) => json!({"status":"error","code":e.code,"matches":[]}),
            },
            None => json!({"status":"error","code":"ERR_VALIDATION","matches":[]}),
        };
        // Project only fields needed to navigate; never pass the incoming path, CLI
        // arguments, filesystem details or raw native failure strings to the renderer.
        let status = result["status"].as_str().unwrap_or("error");
        let matches = result["matches"].as_array().into_iter().flatten().take(100).filter_map(|m| {
            let id=m["id"].as_str()?;
            let label=m["name"].as_str().or_else(||m["display_name"].as_str()).unwrap_or("未命名");
            Some(json!({"id":id,"name":label}))
        }).collect::<Vec<_>>();
        let view = match status {
            "matched" if matches.len()==1 => json!({"status":status,"matches":matches}),
            "ambiguous" => json!({"status":status,"matches":matches,"limited":result["has_more"]==true,"total_matches":result["total_matches"].as_u64().unwrap_or(matches.len() as u64)}),
            "not_registered" if result["hint"]=="spelling_unverified" =>
                json!({"status":status,"matches":[],"hint":"spelling_unverified"}),
            "not_registered" => json!({"status":status,"matches":[]}),
            _ => json!({"status":"error","code":result["code"].as_str().unwrap_or("ERR_VALIDATION"),"matches":[]}),
        };
        let mut state = self.0.lock().unwrap_or_else(|p|p.into_inner());
        state.sequence = state.sequence.saturating_add(1);
        state.last = Some(view.clone());
        view
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn launch_intent_accepts_only_single_explicit_absolute_path() {
        let parse=|args:&[&str]|launch_path(args.iter().map(OsString::from));
        assert_eq!(parse(&[]).unwrap(),None);
        #[cfg(not(windows))]
        let absolute="/foo/A B";
        #[cfg(windows)]
        let absolute=r"C:\foo\A B";
        assert_eq!(parse(&["--locate",absolute]),Ok(Some(PathBuf::from(absolute))));
        assert_eq!(parse(&[absolute]),Ok(Some(PathBuf::from(absolute))));
        assert!(parse(&["--locate","relative"]).is_err());
        assert!(parse(&[absolute,absolute]).is_err());
        #[cfg(windows)] for p in [r"\\host\share", r"\\.\PhysicalDrive0",r"C:\work\file:stream"]{assert!(parse(&[p]).is_err(), "{p}");}
        assert!(parse(&["--locate",absolute,"--scan"]).is_err());
        assert!(parse(&["--locate","bad\npath"]).is_err());
    }
    #[test]
    fn initialized_ledger_reports_unregistered_without_changing_revision() {
        let dir=tempfile::tempdir().unwrap();
        lpm_core::initialize(dir.path()).unwrap();
        let nav=Navigation::default();
        let path=dir.path().join("not-a-registered-project");
        assert_eq!(nav.locate(dir.path(),&path), json!({"status":"not_registered","matches":[]}));
        assert_eq!(nav.status()["sequence"],1);
        assert_eq!(lpm_core::invoke(dir.path(),"system.health",json!({})).unwrap()["global_revision"],1);
        assert!(!path.exists());
    }
    #[test]
    fn cold_location_is_kept_without_creating_db_or_exposing_incoming_path() {
        let dir=tempfile::tempdir().unwrap();
        let nav=Navigation::default();
        assert_eq!(nav.status()["sequence"],0);
        let path=dir.path().join("private-name");
        let result=nav.locate(dir.path(),&path);
        assert_eq!(result["status"],"error","{result}");
        assert_eq!(nav.status()["sequence"],1);
        assert!(!nav.status().to_string().contains("private-name"));
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(),0);
    }
}
