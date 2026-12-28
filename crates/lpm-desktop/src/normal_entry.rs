//! Normal package identity and data selection, without creating files or migrating a catalog.
use super::{layout_path_on, location_key, same_or_child};
use serde::Deserialize;
use std::{
    ffi::OsStr,
    fs::{self, File, Metadata, OpenOptions},
    io::{ErrorKind, Read},
    path::{Path, PathBuf},
};

pub const NORMAL_MARKER: &str = "PANDIAN-NORMAL.marker";
pub const INSTALLED_MARKER: &[u8] = b"PandianNormalInstalledV1\n";
pub const PORTABLE_MARKER: &[u8] = b"PandianNormalPortableV1\n";
const CUSTOM_FILE: &str = "catalog-location.json";
const CATALOG: &str = "catalog.sqlite3";
const MAX_CONFIG: u64 = 128 * 1024;
#[cfg(windows)]
const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NormalPackage {
    Installed,
    Portable,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DataSource {
    Environment,
    Portable,
    Custom,
    LocalAppData,
}

impl DataSource {
    pub fn label(self) -> &'static str {
        match self {
            Self::Environment => "environment",
            Self::Portable => "portable",
            Self::Custom => "custom",
            Self::LocalAppData => "local-app-data",
        }
    }
}

#[derive(Debug)]
pub struct NormalPaths {
    pub data: PathBuf,
    pub profile: PathBuf,
    pub source: DataSource,
}

fn linked(meta: &Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        meta.file_type().is_symlink() || meta.file_attributes() & 0x400 != 0
    }
    #[cfg(not(windows))]
    meta.file_type().is_symlink()
}

fn metadata(path: &Path) -> Result<Option<Metadata>, &'static str> {
    match fs::symlink_metadata(path) {
        Ok(meta) => Ok(Some(meta)),
        Err(err) if err.kind() == ErrorKind::NotFound => Ok(None),
        Err(_) => Err("无法读取指定位置，未选择其他数据目录。"),
    }
}

fn open_options() -> OpenOptions {
    let mut options = OpenOptions::new();
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.custom_flags(FILE_FLAG_OPEN_REPARSE_POINT);
    }
    #[cfg(not(windows))]
    { options.read(true); }
    options
}

fn open_file(path: &Path, writable: bool) -> Result<File, &'static str> {
    let file = open_options().read(true).write(writable).open(path)
        .map_err(|_| "无法按所需权限打开普通文件，未选择其他数据目录。")?;
    let meta = file.metadata().map_err(|_| "无法核对已打开文件。")?;
    if !meta.is_file() || linked(&meta) {
        return Err("拒绝链接或非普通文件。");
    }
    if writable && meta.permissions().readonly() {
        return Err("台账文件当前只读，未选择其他数据目录。");
    }
    Ok(file)
}

fn read_small(path: &Path, meta: &Metadata, limit: u64) -> Result<Vec<u8>, &'static str> {
    if !meta.is_file() || linked(meta) || meta.len() > limit {
        return Err("入口标记或数据位置配置不是受支持的普通文件。");
    }
    let mut bytes = Vec::new();
    open_file(path,false)?.take(limit+1).read_to_end(&mut bytes)
        .map_err(|_| "无法读取入口标记或数据位置配置。")?;
    if bytes.len() as u64 > limit {
        return Err("入口标记或数据位置配置超出大小限制。");
    }
    Ok(bytes)
}

/// Absence leaves the existing qualification guard in charge. A present but
/// invalid normal marker, or a mixture of package markers, is an error.
pub fn detect(program: &Path, portable_flag: bool) -> Result<Option<NormalPackage>, &'static str> {
    layout_path_on(program,true)?;
    let marker = program.join(NORMAL_MARKER);
    let Some(meta) = metadata(&marker)? else { return Ok(None) };
    for qualification in ["V86-INSTALLED.marker","V86-PORTABLE.marker","V90-INSTALLED.marker","V90-PORTABLE.marker"] {
        if metadata(&program.join(qualification))?.is_some() {
            return Err("不能混用正常版和资格版入口标记。");
        }
    }
    match read_small(&marker,&meta,128)?.as_slice() {
        INSTALLED_MARKER if !portable_flag => Ok(Some(NormalPackage::Installed)),
        PORTABLE_MARKER => Ok(Some(NormalPackage::Portable)),
        INSTALLED_MARKER => Err("随身启动参数需要正常便携包标记。"),
        _ => Err("正常版入口标记无法验证。"),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CustomLocation { path: PathBuf }

fn read_custom(base: &Path) -> Result<Option<PathBuf>, &'static str> {
    let config = base.join(CUSTOM_FILE);
    let Some(meta) = metadata(&config)? else { return Ok(None) };
    let value: CustomLocation = serde_json::from_slice(&read_small(&config,&meta,MAX_CONFIG)?)
        .map_err(|_| "自定义数据位置配置无法识别，未选择其他数据目录。")?;
    Ok(Some(value.path))
}

fn require_directory_write(path: &Path) -> Result<(), &'static str> {
    let meta = fs::symlink_metadata(path).map_err(|_| "数据目录当前不可用。")?;
    if !meta.is_dir() || linked(&meta) {
        return Err("数据目录必须是普通本机目录。");
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        // Request creation rights on the existing directory handle without
        // creating a file or directory. On Windows the readonly attribute
        // of a directory is not an effective ACL check.
        const FILE_ADD_FILE: u32 = 0x0002;
        const FILE_ADD_SUBDIRECTORY: u32 = 0x0004;
        const FILE_READ_ATTRIBUTES: u32 = 0x0080;
        const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
        let directory = open_options().access_mode(FILE_ADD_FILE | FILE_ADD_SUBDIRECTORY | FILE_READ_ATTRIBUTES)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
            .open(path).map_err(|_| "数据目录当前不可写，未选择其他数据目录。")?;
        let opened=directory.metadata().map_err(|_| "无法核对已打开的数据目录。")?;
        if !opened.is_dir() || linked(&opened) {
            return Err("数据目录必须是普通本机目录。");
        }
    }
    #[cfg(not(windows))]
    if meta.permissions().readonly() {
        return Err("数据目录当前不可写，未选择其他数据目录。");
    }
    Ok(())
}

fn require_prospective_write(path: &Path) -> Result<(), &'static str> {
    for ancestor in path.ancestors() {
        if metadata(ancestor)?.is_some() {
            return require_directory_write(ancestor);
        }
    }
    Err("待创建位置没有可核对的父目录。")
}

/// Only a missing app-owned default can be created by the existing explicit
/// first-run initializer. A present empty directory is also explicit first run.
pub fn preflight_catalog(path: &Path, source: DataSource) -> Result<(), &'static str> {
    layout_path_on(path,true)?;
    match metadata(path)? {
        None if source == DataSource::LocalAppData => return require_prospective_write(path),
        None => return Err("指定的数据目录缺失或离线，未选择其他数据目录。"),
        Some(_) => require_directory_write(path)?,
    }
    let db = path.join(CATALOG);
    if let Some(meta) = metadata(&db)? {
        if !meta.is_file() || linked(&meta) {
            return Err("已存在的台账不是可核对的普通文件。");
        }
        // No create/truncate/write. The startup migration gate will validate
        // the native format and version before opening the first window.
        open_file(&db,true)?;
    } else if fs::read_dir(path).map_err(|_| "无法读取指定数据目录。")?.next().is_some() {
        return Err("指定目录已有内容但没有可识别的原生台账。请保留原目录并核对历史版本或数据位置。");
    }
    Ok(())
}

fn disjoint(a: &str, b: &str) -> bool {
    !same_or_child(a,b) && !same_or_child(b,a)
}

/// Resolve exactly one source: environment, marked portable, custom, default.
/// Lower-priority configuration is not opened if another source wins.
pub fn resolve(
    program: &Path,
    package: NormalPackage,
    env: Option<&OsStr>,
    local_data: impl FnOnce() -> Result<PathBuf, &'static str>,
) -> Result<NormalPaths, &'static str> {
    let program_key = location_key(&layout_path_on(program,true)?);
    let portable_base = program.join("portable-data");
    let portable_selected = env.is_none() && package == NormalPackage::Portable;
    let base = if portable_selected { portable_base.clone() } else { local_data()?.join("Pandian") };
    let base_key = location_key(&layout_path_on(&base,true)?);
    if !portable_selected && !disjoint(&program_key,&base_key) {
        return Err("正常版的本机配置目录不能与程序重叠。");
    }
    let (data,source) = if let Some(raw) = env {
        (PathBuf::from(raw),DataSource::Environment)
    } else if portable_selected {
        (base.join("m0-catalog"),DataSource::Portable)
    } else if let Some(path) = read_custom(&base)? {
        (path,DataSource::Custom)
    } else {
        (base.join("m0-catalog"),DataSource::LocalAppData)
    };
    let profile = base.join("webview2");
    let dk = location_key(&layout_path_on(&data,true)?);
    let wk = location_key(&layout_path_on(&profile,true)?);
    if !disjoint(&dk,&wk) {
        return Err("WebView 缓存、配置和台账目录不能重叠。");
    }
    if !disjoint(&dk,&program_key) &&
        (package!=NormalPackage::Portable ||
         dk!=location_key(&layout_path_on(&portable_base.join("m0-catalog"),true)?))
    {
        return Err("程序和台账目录必须分开，便携版只接受专用数据目录。");
    }
    if !portable_selected && !disjoint(&wk,&program_key) {
        return Err("程序和 WebView 缓存目录必须分开。");
    }
    preflight_catalog(&data,source)?;
    require_prospective_write(&profile)?;
    Ok(NormalPaths{data,profile,source})
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use tempfile::tempdir;

    fn mkdir(path: &Path) -> PathBuf {
        fs::create_dir_all(path).unwrap();
        path.to_path_buf()
    }

    fn init_state(paths: &NormalPaths) -> Value {
        crate::simple_inventory::SimpleInventory::new_normal(
            paths.data.clone(), paths.source==DataSource::LocalAppData,
        ).dispatch(json!({"jsonrpc":"2.0","id":1,"method":"scope.simple_status","params":{}}))
    }

    use serde_json::Value;

    #[test]
    fn normal_accepts_removable_drive_type_but_qualification_stays_fixed_only() {
        for kind in 0..=6 {
            assert_eq!(crate::local_data_drive_type(kind,true), matches!(kind,2|3));
            assert_eq!(crate::local_data_drive_type(kind,false), kind==3);
        }
        let fixture=tempdir().unwrap();
        let program=mkdir(&fixture.path().join("program"));
        let portable=mkdir(&program.join("portable-data/m0-catalog"));
        let paths=resolve(&program,NormalPackage::Portable,None,||panic!("unused LocalAppData")).unwrap();
        assert_eq!(paths.data,portable);
        assert_eq!(init_state(&paths)["result"]["state"],"needs_initialization");
        assert_eq!(fs::read_dir(&portable).unwrap().count(),0);
    }

    #[test]
    fn marker_contents_select_normal_without_guessing_and_reject_mixed_qualification() {
        let fixture=tempdir().unwrap();
        let program=mkdir(&fixture.path().join("looks portable"));
        assert_eq!(detect(&program,false),Ok(None));
        let marker=program.join(NORMAL_MARKER);
        fs::write(&marker,INSTALLED_MARKER).unwrap();
        assert_eq!(detect(&program,false),Ok(Some(NormalPackage::Installed)));
        assert!(detect(&program,true).is_err());
        fs::write(&marker,PORTABLE_MARKER).unwrap();
        assert_eq!(detect(&program,false),Ok(Some(NormalPackage::Portable)));
        assert_eq!(detect(&program,true),Ok(Some(NormalPackage::Portable)));
        let qualification=program.join("V90-PORTABLE.marker");
        fs::write(&qualification,b"PandianV90PortablePreview\n").unwrap();
        assert!(detect(&program,false).is_err());
        fs::remove_file(&marker).unwrap();
        assert_eq!(detect(&program,true),Ok(None));
        fs::remove_file(&qualification).unwrap();
        fs::write(&marker,b"PandianNormalPortableV2\n").unwrap();
        assert!(detect(&program,false).is_err());
    }

    #[test]
    fn resolves_four_sources_in_order_without_creating_or_loading_losing_paths() {
        let fixture=tempdir().unwrap();
        let program=mkdir(&fixture.path().join("program"));
        let local=fixture.path().join("local");
        let expected=local.join("Pandian/m0-catalog");
        let paths=resolve(&program,NormalPackage::Installed,None,||Ok(local.clone())).unwrap();
        assert_eq!(paths.source,DataSource::LocalAppData);
        assert_eq!(paths.data,expected);
        assert_eq!(paths.profile,local.join("Pandian/webview2"));
        assert!(!local.exists());
        assert_eq!(init_state(&paths)["result"]["state"],"needs_initialization");
        assert!(!local.exists());

        let custom=mkdir(&fixture.path().join("custom-catalog"));
        let config=mkdir(&local.join("Pandian")).join(CUSTOM_FILE);
        fs::write(&config,json!({"path":custom}).to_string()).unwrap();
        let paths=resolve(&program,NormalPackage::Installed,None,||Ok(local.clone())).unwrap();
        assert_eq!(paths.source,DataSource::Custom);
        assert_eq!(paths.data,custom);
        assert!(!paths.profile.exists());

        // A valid portable double click doesn't need LocalAppData or the custom setting.
        let portable=mkdir(&program.join("portable-data/m0-catalog"));
        fs::write(&config,b"broken configuration").unwrap();
        let paths=resolve(&program,NormalPackage::Portable,None,||panic!("unused LocalAppData")).unwrap();
        assert_eq!(paths.source,DataSource::Portable);
        assert_eq!(paths.data,portable);
        assert_eq!(paths.profile,program.join("portable-data/webview2"));
        assert!(!paths.profile.exists());

        let env=mkdir(&fixture.path().join("environment-catalog"));
        fs::remove_dir(&portable).unwrap();
        let paths=resolve(&program,NormalPackage::Portable,Some(env.as_os_str()),||Ok(local.clone())).unwrap();
        assert_eq!(paths.source,DataSource::Environment);
        assert_eq!(paths.data,env);
        assert!(!paths.profile.exists());
        assert!(!portable.exists());
    }

    #[test]
    fn selected_missing_paths_and_invalid_custom_file_do_not_fall_back() {
        let fixture=tempdir().unwrap();
        let program=mkdir(&fixture.path().join("program"));
        let local=fixture.path().join("local");
        let missing=fixture.path().join("unavailable");
        let base=mkdir(&local.join("Pandian"));
        let config=base.join(CUSTOM_FILE);
        fs::write(&config,json!({"path":missing}).to_string()).unwrap();
        let portable=mkdir(&program.join("portable-data/m0-catalog"));
        for source in [Some(missing.as_os_str()),Some(OsStr::new("relative")),Some(OsStr::new(""))] {
            assert!(resolve(&program,NormalPackage::Portable,source,||Ok(local.clone())).is_err());
        }
        assert!(resolve(&program,NormalPackage::Installed,None,||Ok(local.clone())).is_err());
        fs::write(&config,br#"{"path":"x","unknown":true}"#).unwrap();
        assert!(resolve(&program,NormalPackage::Installed,None,||Ok(local.clone())).is_err());
        fs::remove_dir(&portable).unwrap();
        assert!(resolve(&program,NormalPackage::Portable,None,||panic!("unused LocalAppData")).is_err());
        assert!(!missing.exists());
        assert!(!base.join("m0-catalog").exists());
        assert!(!base.join("webview2").exists());
    }

    #[test]
    fn preserves_unknown_legacy_keeps_future_schema_read_only_and_uses_existing_upgrade_gate() {
        let fixture=tempdir().unwrap();
        let program=mkdir(&fixture.path().join("program"));
        let local=fixture.path().join("local");
        let legacy=mkdir(&fixture.path().join("old"));
        let old_file=legacy.join("legacy-state.json");
        fs::write(&old_file,b"unclassified historic data").unwrap();
        assert!(resolve(&program,NormalPackage::Installed,Some(legacy.as_os_str()),||Ok(local.clone())).is_err());
        assert_eq!(fs::read(&old_file).unwrap(),b"unclassified historic data");
        assert!(!legacy.join(CATALOG).exists());
        assert!(!local.exists());

        let future=mkdir(&fixture.path().join("future"));
        let db=future.join(CATALOG);
        let conn=rusqlite::Connection::open(&db).unwrap();
        conn.pragma_update(None,"user_version",999).unwrap();
        drop(conn);
        let paths=resolve(&program,NormalPackage::Installed,Some(future.as_os_str()),||Ok(local.clone())).unwrap();
        let before=fs::read(&db).unwrap();
        let failed=crate::prepare_catalog_with_confirmation(&paths.data,|_|panic!("future schema cannot prompt")).unwrap_err();
        assert_eq!(failed.code,"ERR_DB_INCOMPATIBLE");
        assert_eq!(fs::read(&db).unwrap(),before);
        assert!(!future.join("backups").exists());

        let old=mkdir(&fixture.path().join("known-native"));
        let db=old.join(CATALOG);
        let conn=rusqlite::Connection::open(&db).unwrap();
        conn.execute_batch(include_str!("../../../migrations/001.sql")).unwrap();
        drop(conn);
        let paths=resolve(&program,NormalPackage::Installed,Some(old.as_os_str()),||Ok(local.clone())).unwrap();
        let before=fs::read(&db).unwrap();
        assert!(!crate::prepare_catalog_with_confirmation(&paths.data,|plan|{assert_eq!(plan.from,1);false}).unwrap());
        assert_eq!(fs::read(&db).unwrap(),before);
        assert!(!old.join("backups").exists());
        assert!(!paths.profile.exists());
    }

    #[cfg(unix)]
    #[test]
    fn rejects_links_read_only_directories_and_writes_inside_program() {
        use std::os::unix::fs::{symlink,PermissionsExt};
        let fixture=tempdir().unwrap();
        let program=mkdir(&fixture.path().join("program"));
        let local=fixture.path().join("local");
        let external=mkdir(&fixture.path().join("external"));
        let link=fixture.path().join("linked-data");
        symlink(&external,&link).unwrap();
        let child=mkdir(&program.join("arbitrary"));
        let readonly=mkdir(&fixture.path().join("readonly"));
        fs::set_permissions(&readonly,fs::Permissions::from_mode(0o555)).unwrap();
        for invalid in [&link,&child,&readonly,&program] {
            assert!(resolve(&program,NormalPackage::Installed,Some(invalid.as_os_str()),||Ok(local.clone())).is_err());
        }
        let catalog=mkdir(&fixture.path().join("readonly-catalog"));
        let file=catalog.join(CATALOG);
        fs::write(&file,b"must remain unchanged").unwrap();
        fs::set_permissions(&file,fs::Permissions::from_mode(0o444)).unwrap();
        assert!(resolve(&program,NormalPackage::Installed,Some(catalog.as_os_str()),||Ok(local.clone())).is_err());
        assert_eq!(fs::read(&file).unwrap(),b"must remain unchanged");
        assert!(!local.exists());
        assert_eq!(fs::read_dir(&external).unwrap().count(),0);
        let base=mkdir(&local.join("Pandian"));
        fs::write(external.join("path.json"),json!({"path":external}).to_string()).unwrap();
        symlink(external.join("path.json"),base.join(CUSTOM_FILE)).unwrap();
        assert!(resolve(&program,NormalPackage::Installed,None,||Ok(local)).is_err());
        fs::set_permissions(readonly,fs::Permissions::from_mode(0o755)).unwrap();
    }
}
