//! Narrow qualification host policy, also testable without a native WebView.
//! An explicitly supplied, separate qualification catalogue may be bound;
//! it never calls the production shell setup or selects default data.
use std::{
    ffi::{OsStr, OsString},
    path::{Path, PathBuf},
};

pub const PREVIEW_PAGE: &str = "volume-preview.html";
pub const PREVIEW_WINDOW: &str = "volume-preview";

/// Require an explicitly chosen, existing, empty and ordinary local directory.
/// Each launch uses a new test-owned directory. Never create or clear a profile.
pub fn profile_directory(args: &[OsString]) -> Result<PathBuf, &'static str> {
    if args.len() != 2 || args[0] != OsStr::new("--profile-dir") {
        return Err("请明确指定专属空测试目录：--profile-dir ABSOLUTE_DIRECTORY。");
    }
    let path = Path::new(&args[1]);
    if !path.is_absolute()
        || path.file_name().is_none()
        || path
            .to_str()
            .is_none_or(|s| s.split(['/', '\\']).any(|part| part == "." || part == ".."))
    {
        return Err("预览需明确的本机绝对目录，不能使用盘根或相对路径。");
    }
    // Reuse the established local fixed-disk and non-link/reparse ancestor check.
    // layout_path alone accepts a not-yet-existing leaf, so existence is checked
    // independently before WebView is ever initialized.
    let physical = super::layout_path(path)?;
    if !physical.is_dir() {
        return Err("预览目录必须已存在；不会自动创建。");
    }
    let mut entries = std::fs::read_dir(&physical).map_err(|_| "无法核实专属预览目录。")?;
    if entries.next().is_some() {
        return Err("预览目录必须为空；不会清理或使用已有文件。");
    }
    Ok(physical)
}

/// Default launch remains exactly the original read-only mode. Saving is
/// explicit and limited to a separately chosen existing test catalogue.
pub fn launch_paths(args: &[OsString]) -> Result<(PathBuf, Option<PathBuf>), &'static str> {
    if args.len() == 2 { return profile_directory(args).map(|p| (p, None)); }
    if args.len() != 4 || args[2] != OsStr::new("--qualification-catalog-dir") {
        return Err("请指定 --profile-dir ABS；可另指定 --qualification-catalog-dir EXISTING_V10。");
    }
    let profile = profile_directory(&args[..2])?;
    let raw = Path::new(&args[3]);
    if raw.file_name().is_none() || raw.to_str().is_none_or(|s|s.split(['/', '\\']).any(|p| p=="."||p=="..")) {
        return Err("暂定库须为明确的独立本机台账目录。");
    }
    let data = super::layout_path(raw)?;
    if !data.is_dir() {
        return Err("暂定库必须已初始化；不会自动创建或升级。");
    }
    let pk=super::location_key(&profile);
    let dk=super::location_key(&data);
    if super::same_or_child(&pk,&dk) || super::same_or_child(&dk,&pk) {
        return Err("预览配置目录与暂定台账目录须独立，不能重叠。");
    }
    // Canonical path is used only for overlap validation. Keep the original
    // ordinary drive-letter spelling for core catalogue guards on Windows;
    // the catalogue binding itself pins and rechecks the physical DB file.
    Ok((profile,Some(raw.to_owned())))
}

/// The shell allows only its exact local preview asset as a page navigation.
/// The native URL adapter separately excludes credentials, ports, queries and fragments.
pub fn is_preview_location(scheme: &str, host: Option<&str>, path: &str) -> bool {
    matches!(
        (scheme, host),
        ("tauri", Some("localhost"))
            | ("http", Some("tauri.localhost"))
            | ("https", Some("tauri.localhost"))
    ) && path.strip_prefix('/') == Some(PREVIEW_PAGE)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn args(path: &Path) -> Vec<OsString> {
        vec!["--profile-dir".into(), path.as_os_str().into()]
    }

    #[test]
    fn r3_profile_only_explicit_fresh_existing_directory() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("profile");
        assert!(profile_directory(&[]).is_err());
        assert!(profile_directory(&["--profile-dir".into()]).is_err());
        assert!(profile_directory(&["--profile-dir".into(), "relative".into()]).is_err());
        assert!(profile_directory(&args(&path)).is_err());
        assert!(!path.exists());
        std::fs::create_dir(&path).unwrap();
        let expected = std::fs::canonicalize(&path).unwrap();
        assert_eq!(profile_directory(&args(&path)).unwrap(), expected);
        assert_eq!(std::fs::read_dir(&path).unwrap().count(), 0);
        assert!(profile_directory(&["--data-dir".into(), path.as_os_str().into()]).is_err());
        assert!(profile_directory(&[
            args(&path)[0].clone(),
            args(&path)[1].clone(),
            "--other".into()
        ])
        .is_err());
        assert!(profile_directory(&args(&path.join("..").join("profile"))).is_err());
        assert!(profile_directory(&args(&path.join(".").join("..").join("profile"))).is_err());

        let marker = path.join("synthetic-marker");
        std::fs::write(&marker, b"do not overwrite").unwrap();
        assert!(profile_directory(&args(&path)).is_err());
        assert!(profile_directory(&args(&marker)).is_err());
        assert_eq!(std::fs::read(&marker).unwrap(), b"do not overwrite");
        assert_eq!(std::fs::read_dir(&path).unwrap().count(), 1);
    }

    #[cfg(unix)]
    #[test]
    fn r3_profile_rejects_symbolic_leaf_or_ancestor_without_touching_target() {
        let temp = tempfile::tempdir().unwrap();
        let real = temp.path().join("real");
        std::fs::create_dir(&real).unwrap();
        std::fs::create_dir(real.join("child")).unwrap();
        let alias = temp.path().join("alias");
        std::os::unix::fs::symlink(&real, &alias).unwrap();
        assert!(profile_directory(&args(&alias)).is_err());
        assert!(profile_directory(&args(&alias.join("child"))).is_err());
        assert_eq!(std::fs::read_dir(real.join("child")).unwrap().count(), 0);
    }

    #[test]
    fn r3_only_exact_local_preview_location() {
        assert!(is_preview_location(
            "tauri",
            Some("localhost"),
            "/volume-preview.html"
        ));
        assert!(is_preview_location(
            "http",
            Some("tauri.localhost"),
            "/volume-preview.html"
        ));
        assert!(is_preview_location(
            "https",
            Some("tauri.localhost"),
            "/volume-preview.html"
        ));
        for (scheme, host, path) in [
            ("https", Some("example.invalid"), "/volume-preview.html"),
            ("file", None, "/volume-preview.html"),
            ("tauri", Some("localhost"), "/index.html"),
            ("http", Some("tauri.localhost"), "/"),
            ("http", Some("localhost"), "/volume-preview.html"),
            (
                "http",
                Some("tauri.localhost.example.invalid"),
                "/volume-preview.html",
            ),
            (
                "http",
                Some("tauri.localhost"),
                "/volume-preview.html/extra",
            ),
        ] {
            assert!(!is_preview_location(scheme, host, path));
        }
    }

    #[test]
    fn r3_registered_rpc_delegate_only_accepts_precise_preview_envelope() {
        // This is the same catalogue-free delegate registered by the new host.
        for (method, params) in [
            ("scope.preview_volumes", json!({"path":"C:\\"})),
            ("scope.view", json!({})),
            ("scope.save", json!({})),
            ("catalog.initialize", json!({"confirm":true})),
            ("discovery.prepare", json!({"confirm":true})),
            ("launch.start_entrypoint", json!({})),
        ] {
            let reply = super::super::dispatch_volume_preview(
                json!({"jsonrpc":"2.0","id":7,"method":method,"params":params}),
            );
            assert_eq!(reply["id"], 7);
            assert!(reply.get("result").is_none());
            assert!(reply.get("error").is_some());
        }
        #[cfg(not(windows))]
        {
            let reply = super::super::dispatch_volume_preview(
                json!({"jsonrpc":"2.0","id":8,"method":"scope.preview_volumes","params":{}}),
            );
            assert_eq!(reply["id"], 8);
            assert_eq!(reply["result"]["state"], "unsupported");
        }
    }
}
