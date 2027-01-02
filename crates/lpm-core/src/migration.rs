//! Forward-only native schema upgrade. No implicit writes from reads.
use super::*;
use rusqlite::{backup::{Backup,StepResult},ErrorCode};
use std::{io::Write,path::PathBuf,time::Instant};

#[cfg(test)]
#[path = "assign_parent_upgrade.rs"]
mod assign_parent_upgrade;
#[cfg(test)]
#[path = "remove_catalog_upgrade.rs"]
mod remove_catalog_upgrade;
#[cfg(test)]
#[path = "migration_expected_schema_cache_tests.rs"]
mod expected_schema_cache_tests;
pub(super) const CURRENT:i64=25;
pub(super) const DDL2:&str=include_str!("../../../migrations/002.sql");
pub(super) const DDL3:&str=include_str!("../../../migrations/003.sql");
pub(super) const DDL4:&str=include_str!("../../../migrations/004.sql");
pub(super) const DDL5:&str=include_str!("../../../migrations/005.sql");
pub(super) const DDL6:&str=include_str!("../../../migrations/006.sql");
pub(super) const DDL7:&str=include_str!("../../../migrations/007.sql");
pub(super) const DDL8:&str=include_str!("../../../migrations/008.sql");
pub(super) const DDL9:&str=include_str!("../../../migrations/009.sql");
pub(super) const DDL10:&str=include_str!("../../../migrations/010.sql");
pub(super) const DDL11:&str=include_str!("../../../migrations/011.sql");
pub(super) const DDL12:&str=include_str!("../../../migrations/012.sql");
pub(super) const DDL13:&str=include_str!("../../../migrations/013.sql");
pub(super) const DDL14:&str=include_str!("../../../migrations/014.sql");
pub(super) const DDL15:&str=include_str!("../../../migrations/015.sql");
pub(super) const DDL16:&str=include_str!("../../../migrations/016.sql");
pub(super) const DDL17:&str=include_str!("../../../migrations/017.sql");
pub(super) const DDL18:&str=include_str!("../../../migrations/018.sql");
pub(super) const DDL19:&str=include_str!("../../../migrations/019.sql");
pub(super) const DDL20:&str=include_str!("../../../migrations/020.sql");
pub(super) const DDL21:&str=include_str!("../../../migrations/021.sql");
pub(super) const DDL22:&str=include_str!("../../../migrations/022.sql");
pub(super) const DDL25:&str=include_str!("../../../migrations/025.sql");
pub(super) const DDL24:&str=include_str!("../../../migrations/024.sql");
pub(super) const DDL23:&str=include_str!("../../../migrations/023.sql");

fn db_error(e:rusqlite::Error)->CoreError{
    match e.sqlite_error_code(){
        Some(ErrorCode::DatabaseBusy|ErrorCode::DatabaseLocked|ErrorCode::ReadOnly|
             ErrorCode::PermissionDenied|ErrorCode::DiskFull|ErrorCode::SystemIoFailure|ErrorCode::CannotOpen)=>
            err("ERR_IO_PERMISSION","台账被占用、磁盘空间不足或不可读写；未完成迁移。"),
        _=>err("ERR_DB_INCOMPATIBLE","台账结构或迁移事务无法验证。"),
    }
}
fn io_error(_:std::io::Error)->CoreError{err("ERR_IO_PERMISSION","无法安全生成或封存迁移前备份。")}
fn schema_error(text:&str)->CoreError{err("ERR_DB_INCOMPATIBLE",text)}
pub(super) fn version(c:&Connection)->R<i64>{
    let v:i64=c.pragma_query_value(None,"user_version",|r|r.get(0)).map_err(db_error)?;
    if v>CURRENT{return Err(schema_error("此台账版本高于当前程序；请升级软件，严禁降级或写入。"))}
    if !(1..=CURRENT).contains(&v){return Err(schema_error("未知或未初始化的台账版本；不会补建或修改。"))}
    Ok(v)
}
pub(super) fn validate_header(c:&Connection)->R<i64>{
    let v=version(c)?;
    let mut q=c.prepare("SELECT version,name,applied_at FROM schema_migrations ORDER BY version").map_err(db_error)?;
    let rows=q.query_map([],|r|Ok((r.get::<_,i64>(0)?,r.get::<_,String>(1)?,r.get::<_,String>(2)?)))
        .map_err(db_error)?.collect::<rusqlite::Result<Vec<_>>>().map_err(db_error)?;
    let expected=vec![(1,"initial"),(2,"active_asset_search_index"),(3,"physical_resource_identity"),(4,"archive_package_health"),(5,"deployment_size_observations"),(6,"entry_runtime_intent"),(7,"user_output_backup_token"),(8,"asset_merge_token"),(9,"deployment_split_token"),(10,"provisional_shallow_library"),(11,"provisional_shallow_file_candidates"),(12,"provisional_category_decisions"),(13,"provisional_visibility_decisions"),(14,"provisional_manual_items"),(15,"provisional_undo_events"),(16,"provisional_manual_entrypoints"),(17,"provisional_active_launch_entries"),(18,"provisional_launch_cwd_events"),(19,"provisional_exclusive_component_events"),(20,"provisional_shared_resource_events"),(21,"provisional_project_delivery_events"),(22,"provisional_same_software_merge_events"),(23,"provisional_independent_pin_events"),(24,"assign_parent_tokens"),(25,"remove_catalog_tokens")].into_iter().take(v as usize).collect::<Vec<_>>();
    if rows.len()!=expected.len() || rows.iter().zip(expected).any(|(a,b)|a.0!=b.0||a.1!=b.1||a.2.trim().is_empty()){
        return Err(schema_error("迁移版本日志与库版本不一致；不会补写。"));
    }
    if v>=2 {
        let index:Option<String>=c.query_row("SELECT sql FROM sqlite_schema WHERE type='index' AND name='idx_assets_active_display_name'",[],|r|r.get(0)).optional().map_err(db_error)?;
        if index.as_deref()!=Some("CREATE INDEX idx_assets_active_display_name ON assets(display_name,id) WHERE archive_status='active'"){
            return Err(schema_error("目标版查询索引缺失或不符；不会修补受损库。"));
        }
    }
    if v>=3 {
        let comparison=expected_schema(3)?;
        for table in ["resource_file_identities","resource_file_aliases"] {
            let expected=comparison.iter().find(|r|r.0=="table"&&r.1==table).ok_or_else(||schema_error("缺少资源迁移定义"))?;
            let found:Option<String>=c.query_row("SELECT sql FROM sqlite_schema WHERE type='table' AND name=?",[table],|r|r.get(0)).optional().map_err(db_error)?;
            if !known_ddl(found.as_deref(),&expected.3){return Err(schema_error("资源身份表缺失或不符；不会修补受损库。"))}
        }
    }
    if v>=4 {
        let comparison=expected_schema(4)?;
        let expected=comparison.iter().find(|r|r.0=="table"&&r.1=="archive_package_details").ok_or_else(||schema_error("缺少归档迁移定义"))?;
        let found:Option<String>=c.query_row("SELECT sql FROM sqlite_schema WHERE type='table' AND name='archive_package_details'",[],|r|r.get(0)).optional().map_err(db_error)?;
        if !known_ddl(found.as_deref(),&expected.3){return Err(schema_error("归档状态表缺失或不符；不会修补受损库。"))}
    }
    if v>=5{
        let comparison=expected_schema(5)?;
        for table in ["deployment_size_observations","deployment_size_members"]{
          let expected=comparison.iter().find(|r|r.0=="table"&&r.1==table).ok_or_else(||schema_error("缺少体积测量迁移定义"))?;
          let found:Option<String>=c.query_row("SELECT sql FROM sqlite_schema WHERE type='table' AND name=?",[table],|r|r.get(0)).optional().map_err(db_error)?;
          if !known_ddl(found.as_deref(),&expected.3){return Err(schema_error("体积测量表缺失或不符；不会修补受损库。"))}
        }
    }
    if v>=6{
        let comparison=expected_schema(6)?;
        for name in ["entry_runtime_intent","retain_runtime_binding_before_fk_null","retain_runtime_binding_on_insert","retain_runtime_binding_on_assign"] {
            let expected=comparison.iter().find(|r|r.1==name).ok_or_else(||schema_error("缺少运行绑定定义"))?;
            let found:Option<String>=c.query_row("SELECT sql FROM sqlite_schema WHERE name=?",[name],|r|r.get(0)).optional().map_err(db_error)?;
            if !known_ddl(found.as_deref(),&expected.3){return Err(schema_error("运行绑定表或保护触发器不符；不会修补受损库。"))}
        }
    }
    if v>=7{let expected=expected_schema(v)?.into_iter().find(|r|r.0=="table"&&r.1=="confirm_tokens").ok_or_else(||schema_error("缺少确认令牌定义"))?;let actual:Option<String>=c.query_row("SELECT sql FROM sqlite_schema WHERE name='confirm_tokens' AND type='table'",[],|r|r.get(0)).optional().map_err(db_error)?;if !known_ddl(actual.as_deref(),&expected.3){return Err(schema_error("确认令牌结构不符；不修补"))}}
    if v>=10 {
        let comparison=expected_schema(10)?;
        for name in ["provisional_shallow_reports","provisional_shallow_candidates","idx_provisional_shallow_reports_root"] {
            let expected=comparison.iter().find(|r|r.1==name).ok_or_else(||schema_error("缺少暂定库迁移定义"))?;
            let found:Option<String>=c.query_row("SELECT sql FROM sqlite_schema WHERE name=?",[name],|r|r.get(0)).optional().map_err(db_error)?;
            if !known_ddl(found.as_deref(),&expected.3){return Err(schema_error("暂定库结构缺失或不符；不会修补受损库。"))}
        }
    }
    if v>=11 {
        let comparison=expected_schema(11)?;
        let name="provisional_shallow_file_candidates";
        let expected=comparison.iter().find(|r|r.1==name).ok_or_else(||schema_error("缺少文件候选迁移定义"))?;
        let found:Option<String>=c.query_row("SELECT sql FROM sqlite_schema WHERE name=?",[name],|r|r.get(0)).optional().map_err(db_error)?;
        if !known_ddl(found.as_deref(),&expected.3){return Err(schema_error("文件候选结构缺失或不符；不会修补受损库。"))}
    }
    if v>=12 {
        let comparison=expected_schema(12)?;
        for name in ["provisional_category_decisions","idx_provisional_category_decisions_object"] {
            let expected=comparison.iter().find(|r|r.1==name).ok_or_else(||schema_error("缺少人工类别决定定义"))?;
            let found:Option<String>=c.query_row("SELECT sql FROM sqlite_schema WHERE name=?",[name],|r|r.get(0)).optional().map_err(db_error)?;
            if !known_ddl(found.as_deref(),&expected.3){return Err(schema_error("人工类别决定结构缺失或不符；不会修补受损库。"))}
        }
    }
    if v>=13 {
        let comparison=expected_schema(13)?;
        for name in ["provisional_visibility_decisions","idx_provisional_visibility_decisions_object"] {
            let expected=comparison.iter().find(|r|r.1==name).ok_or_else(||schema_error("缺少人工忽略决定定义"))?;
            let found:Option<String>=c.query_row("SELECT sql FROM sqlite_schema WHERE name=?",[name],|r|r.get(0)).optional().map_err(db_error)?;
            if !known_ddl(found.as_deref(),&expected.3){return Err(schema_error("人工忽略决定结构缺失或不符；不会修补受损库。"))}
        }
    }
    if v>=25 {
        let expected=expected_schema(25)?.into_iter().find(|r|r.1=="remove_catalog_tokens").ok_or_else(||schema_error("缺少移出台账确认令牌定义"))?;
        let actual:Option<String>=c.query_row("SELECT sql FROM sqlite_schema WHERE type='table' AND name='remove_catalog_tokens'",[],|r|r.get(0)).optional().map_err(db_error)?;
        if !known_ddl(actual.as_deref(),&expected.3){return Err(schema_error("移出台账确认令牌结构不符，不修补数据库。"));}
    }
    if v>=24 {
        let expected=expected_schema(24)?.into_iter().find(|r|r.1=="assign_parent_tokens")
            .ok_or_else(||schema_error("缺少合集确认令牌定义"))?;
        let actual:Option<String>=c.query_row("SELECT sql FROM sqlite_schema WHERE type='table' AND name='assign_parent_tokens'",[],|r|r.get(0)).optional().map_err(db_error)?;
        if !known_ddl(actual.as_deref(),&expected.3){return Err(schema_error("合集确认令牌结构不符，不修补数据库。"));}
    }
    if v>=23 {
        let comparison=expected_schema(23)?;
        for name in ["provisional_independent_pin_events","idx_provisional_independent_pin_object"] {
            let expected=comparison.iter().find(|row|row.1==name).ok_or_else(||schema_error("缺少保持独立的记录定义"))?;
            let found:Option<String>=c.query_row("SELECT sql FROM sqlite_schema WHERE name=?",[name],|row|row.get(0)).optional().map_err(db_error)?;
            if !known_ddl(found.as_deref(),&expected.3){return Err(schema_error("保持独立记录结构不符，不修补数据库。"));}
        }
    }
    if v>=22 {
        let comparison=expected_schema(22)?;
        for name in ["provisional_same_software_merge_events","idx_provisional_same_software_pair"] {
            let expected=comparison.iter().find(|row|row.1==name).ok_or_else(||schema_error("缺少人工软件版本合并定义"))?;
            let found:Option<String>=c.query_row("SELECT sql FROM sqlite_schema WHERE name=?",[name],|row|row.get(0)).optional().map_err(db_error)?;
            if !known_ddl(found.as_deref(),&expected.3){return Err(schema_error("人工软件版本合并结构不符，不修补数据库。"));}
        }
    }
    if v>=21 {
        let comparison=expected_schema(21)?;
        for name in ["provisional_project_delivery_events","idx_provisional_project_delivery_pair"] {
            let expected=comparison.iter().find(|row|row.1==name).ok_or_else(||schema_error("缺少人工交付物关系定义"))?;
            let found:Option<String>=c.query_row("SELECT sql FROM sqlite_schema WHERE name=?",[name],|row|row.get(0)).optional().map_err(db_error)?;
            if !known_ddl(found.as_deref(),&expected.3){return Err(schema_error("人工交付物关系结构不符，不修补数据库。"));}
        }
    }
    if v>=20 {
        let comparison=expected_schema(20)?;
        for name in ["provisional_shared_resource_events","idx_provisional_shared_resource_pair"] {
            let expected=comparison.iter().find(|row|row.1==name).ok_or_else(||schema_error("缺少人工模型引用关系定义"))?;
            let found:Option<String>=c.query_row("SELECT sql FROM sqlite_schema WHERE name=?",[name],|row|row.get(0)).optional().map_err(db_error)?;
            if !known_ddl(found.as_deref(),&expected.3){return Err(schema_error("人工模型引用关系结构不符，不修补数据库。"));}
        }
    }
    if v>=19 {
        let comparison=expected_schema(19)?;
        for name in ["provisional_exclusive_component_events","idx_provisional_exclusive_component_child"] {
            let expected=comparison.iter().find(|row|row.1==name).ok_or_else(||schema_error("缺少人工专属配套关系定义"))?;
            let found:Option<String>=c.query_row("SELECT sql FROM sqlite_schema WHERE name=?",[name],|row|row.get(0)).optional().map_err(db_error)?;
            if !known_ddl(found.as_deref(),&expected.3){return Err(schema_error("人工专属配套关系结构不符，不修补数据库。"));}
        }
    }
    if v>=18 {
        let comparison=expected_schema(18)?;
        for name in ["provisional_launch_cwd_events","idx_provisional_launch_cwd_entry"] {
            let expected=comparison.iter().find(|row|row.1==name)
                .ok_or_else(||schema_error("缺少入口工作目录配置定义"))?;
            let found:Option<String>=c.query_row("SELECT sql FROM sqlite_schema WHERE name=?",[name],|row|row.get(0)).optional().map_err(db_error)?;
            if !known_ddl(found.as_deref(),&expected.3) {
                return Err(schema_error("入口工作目录配置结构不符，暂不修补数据库。"));
            }
        }
    }
    if v>=17 {
        let name = "provisional_active_launch_entries";
        let expected = expected_schema(17)?.into_iter().find(|r|r.1==name)
            .ok_or_else(||schema_error("缺少当前启动入口定义"))?;
        let found: Option<String> = c.query_row("SELECT sql FROM sqlite_schema WHERE type='table' AND name=?",[name],|r|r.get(0)).optional().map_err(db_error)?;
        if !known_ddl(found.as_deref(),&expected.3) {
            return Err(schema_error("当前启动入口结构缺失或不符，暂不修补数据库。"));
        }
    }
    if v>=16 {
        let comparison=expected_schema(16)?;
        for name in ["provisional_manual_entrypoints","idx_provisional_manual_entrypoints_object"] {
            let expected=comparison.iter().find(|r|r.1==name).ok_or_else(||schema_error("缺少人工入口记录结构"))?;
            let found:Option<String>=c.query_row("SELECT sql FROM sqlite_schema WHERE name=?",[name],|r|r.get(0)).optional().map_err(db_error)?;
            if !known_ddl(found.as_deref(),&expected.3){return Err(schema_error("人工入口记录结构缺失或不符，暂不修补数据库。"))}
        }
    }
    if v>=15 {
        let comparison=expected_schema(15)?;
        let expected=comparison.iter().find(|r|r.1=="provisional_undo_events").ok_or_else(||schema_error("缺少撤销历史结构"))?;
        let found:Option<String>=c.query_row("SELECT sql FROM sqlite_schema WHERE name='provisional_undo_events'",[],|r|r.get(0)).optional().map_err(db_error)?;
        if !known_ddl(found.as_deref(),&expected.3){return Err(schema_error("撤销历史结构缺失或不符；请勿修补数据库。"))}
    }
    if v>=14 {
        let comparison=expected_schema(14)?;
        for name in ["provisional_manual_items","provisional_manual_item_decisions","idx_provisional_manual_item_decisions_object"] {
            let expected=comparison.iter().find(|r|r.1==name).ok_or_else(||schema_error("缺少人工补录对象定义"))?;
            let found:Option<String>=c.query_row("SELECT sql FROM sqlite_schema WHERE name=?",[name],|r|r.get(0)).optional().map_err(db_error)?;
            if !known_ddl(found.as_deref(),&expected.3){return Err(schema_error("人工补录对象结构缺失或不符；不会修补受损库。"))}
        }
    }
    revision(c)?;
    Ok(v)
}
fn revision(c:&Connection)->R<i64>{
    let rev:i64=c.query_row("SELECT global_revision FROM catalog_meta WHERE id=1",[],|r|r.get(0)).map_err(db_error)?;
    if rev<1{return Err(schema_error("台账元数据无效"))}
    Ok(rev)
}
fn verify_integrity(c:&Connection)->R<()>{
    let check:String=c.pragma_query_value(None,"quick_check",|r|r.get(0)).map_err(db_error)?;
    if check!="ok"{return Err(schema_error("台账完整性检查未通过。"))}
    let mut q=c.prepare("PRAGMA foreign_key_check").map_err(db_error)?;
    if q.exists([]).map_err(db_error)?{return Err(schema_error("台账存在无效外键；升级已阻止。"))}
    Ok(())
}
type Schema=Vec<(String,String,String,String)>;
// Git checkouts on Windows may introduce CRLF into the exact same release
// scripts. Accept only this line-ending representation difference when
// comparing against the known DDL, never arbitrary whitespace or SQL edits.
fn known_ddl(actual:Option<&str>,expected:&str)->bool{
    actual.is_some_and(|sql|sql==expected||sql.replace("\r\n","\n")==expected.replace("\r\n","\n"))
}
fn known_schema(actual:&Schema,expected:&Schema)->bool{
    actual.len()==expected.len()&&actual.iter().zip(expected).all(|(a,e)|a.0==e.0&&a.1==e.1&&a.2==e.2&&known_ddl(Some(&a.3),&e.3))
}
fn schema(c:&Connection)->R<Schema>{
    let mut q=c.prepare("SELECT type,name,tbl_name,coalesce(sql,'') FROM sqlite_schema ORDER BY type,name").map_err(db_error)?;
    let out=q.query_map([],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?))).map_err(db_error)?
        .collect::<rusqlite::Result<Schema>>().map_err(db_error)?;
    Ok(out)
}
fn expected_schema(v:i64)->R<&'static Schema>{expected_schema_with_picker(v,false)}
fn expected_schema_with_picker(v:i64,picker:bool)->R<&'static Schema>{
    use std::sync::{Mutex,OnceLock};
    // The expected rows come only from this executable's immutable DDL.
    // Cache by BOTH schema version and optional scope-picker-table shape.
    // Never cache a real catalog, its validation result, or a connection.
    const KEYS:usize=CURRENT as usize*2;
    static CACHE:[OnceLock<Schema>;KEYS]=[const{OnceLock::new()};KEYS];
    static BUILD:Mutex<()>=Mutex::new(());
    if !(1..=CURRENT).contains(&v){return Err(schema_error("未知期望台账版本"))}
    let slot=&CACHE[(v as usize-1)*2+if picker{1}else{0}];
    if let Some(rows)=slot.get(){return Ok(rows)}
    // Serialize only cold misses, so parallel scans cannot rebuild the
    // same immutable DDL. Construction errors do not populate a slot.
    let _guard=BUILD.lock().map_err(|_|schema_error("期望台账结构无法核验"))?;
    if let Some(rows)=slot.get(){return Ok(rows)}
    let rows=build_expected_schema_with_picker(v,picker)?;
    slot.set(rows).map_err(|_|schema_error("期望台账结构无法核验"))?;
    slot.get().ok_or_else(||schema_error("期望台账结构无法核验"))
}
fn build_expected_schema_with_picker(v:i64,picker:bool)->R<Schema>{
    #[cfg(test)] let _test_probe=expected_schema_cache_tests::BuildProbe::start();
    let mut c=Connection::open_in_memory().map_err(db_error)?;
    c.execute_batch(DDL).map_err(db_error)?;
    if v>=2{c.execute_batch(DDL2).map_err(db_error)?}
    if v>=3{c.execute_batch(DDL3).map_err(db_error)?}
    if v>=4{c.execute_batch(DDL4).map_err(db_error)?}
    if v>=5{c.execute_batch(DDL5).map_err(db_error)?}
    if v>=6{c.execute_batch(DDL6).map_err(db_error)?}
    if v>=7{c.execute_batch(DDL7).map_err(db_error)?}
    if v>=8{c.execute_batch(DDL8).map_err(db_error)?}
    if v>=9{c.execute_batch(DDL9).map_err(db_error)?}
    if v>=10{c.execute_batch(DDL10).map_err(db_error)?}
    if v>=11{c.execute_batch(DDL11).map_err(db_error)?}
    if v>=12{c.execute_batch(DDL12).map_err(db_error)?}
    if v>=13{c.execute_batch(DDL13).map_err(db_error)?}
    if v>=14{c.execute_batch(DDL14).map_err(db_error)?}
    if v>=15{c.execute_batch(DDL15).map_err(db_error)?}
    if v>=16{c.execute_batch(DDL16).map_err(db_error)?}
    if v>=17{c.execute_batch(DDL17).map_err(db_error)?}
    if v>=18{c.execute_batch(DDL18).map_err(db_error)?}
    if v>=19{c.execute_batch(DDL19).map_err(db_error)?}
    if v>=20{c.execute_batch(DDL20).map_err(db_error)?}
    if v>=21{c.execute_batch(DDL21).map_err(db_error)?}
    if v>=22{c.execute_batch(DDL22).map_err(db_error)?}
    if v>=23{c.execute_batch(DDL23).map_err(db_error)?}
    if v>=24{c.execute_batch(DDL24).map_err(db_error)?}
    if v>=25{c.execute_batch(DDL25).map_err(db_error)?}
    if picker{pandian_m1_scopes::install_schema(&mut c).map_err(|_|schema_error("扫描范围辅助表定义无法核验"))?;}
    schema(&c)
}
pub(super) fn fresh_id()->R<String>{
    let mut b=[0u8;16];getrandom::getrandom(&mut b).map_err(|_|err("ERR_IO_PERMISSION","系统随机数不可用"))?;
    Ok(b.iter().map(|n|format!("{n:02x}")).collect())
}
pub(super) fn live_guard(path:&Path)->R<fs::File>{
    if link_like(path){return Err(err("ERR_IO_PERMISSION","拒绝链接台账。"))}
    let mut options=fs::OpenOptions::new();
    // Hold the existing file, not its content. Windows allows SQLite write/read
    // sharing but denies delete sharing while this handle is alive.
    options.read(true);
    #[cfg(windows)]{
        use std::os::windows::fs::OpenOptionsExt;
        options.access_mode(0x80).share_mode(3).custom_flags(0x00200000);
    }
    #[cfg(unix)]{
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW|libc::O_NONBLOCK);
    }
    let f=options.open(path).map_err(io_error)?;
    let md=f.metadata().map_err(io_error)?;
    if !md.is_file(){return Err(err("ERR_IO_PERMISSION","台账不是普通文件。"))}
    #[cfg(unix)]{
        use std::os::unix::fs::MetadataExt;
        if md.nlink()!=1{return Err(err("ERR_IO_PERMISSION","拒绝通过硬链接迁移台账。"))}
    }
    #[cfg(windows)]{
        let identity=lpm_os_win::open_identity(&f).map_err(|_|err("ERR_IO_PERMISSION","台账物理身份不可验证。"))?;
        if identity.hard_link_count!=1||identity.is_reparse_point||identity.is_directory{return Err(err("ERR_IO_PERMISSION","拒绝迁移硬链接或重解析台账。"))}
    }
    Ok(f)
}
fn physical(f:&fs::File)->R<(Value,Value)>{
    let stamp=recovery::file_stamp(f)?;
    Ok((stamp["volume"].clone(),stamp["id"].clone()))
}
pub(super) fn verify_path(dir:&Path,guard:&fs::File)->R<()>{
    valid_dir(dir)?;
    if physical(guard)?!=physical(&live_guard(&dir.join(DB))?)?{
        return Err(err("ERR_STALE_REVISION","台账物理路径在迁移期间改变。"))
    }
    for name in ["catalog.sqlite3-wal","catalog.sqlite3-shm","catalog.sqlite3-journal"]{
        if link_like(&dir.join(name)){return Err(err("ERR_IO_PERMISSION","拒绝链接台账日志。"))}
    }
    Ok(())
}
struct Snapshot{relative:String,file:PathBuf,bytes:u64,sha256:String,identity:Value}
fn reverify(s:&Snapshot)->R<()> {
    let (bytes,digest,_)=recovery::digest_bound(&s.file,None,Some(&s.identity))?;
    if bytes!=s.bytes||digest!=s.sha256{return Err(err("ERR_STALE_REVISION","已封存的迁移快照在升级过程中改变。"))}
    Ok(())
}
fn backup(dir:&Path,source:&Connection,source_version:i64,expected_revision:i64,expected:&Schema,id:&str)->R<Snapshot>{
    let root=dir.join("backups");
    if link_like(&root){return Err(err("ERR_IO_PERMISSION","迁移备份目录不能为链接。"))}
    if !root.exists(){fs::create_dir(&root).map_err(io_error)?;}
    if !root.is_dir(){return Err(err("ERR_IO_PERMISSION","迁移备份目录不可用。"))}
    let attempt= root.join(format!("migration-{id}"));
    fs::create_dir(&attempt).map_err(io_error)?; // exclusive new location
    valid_dir(&attempt)?;
    let file=attempt.join(DB);
    fs::OpenOptions::new().create_new(true).write(true).open(&file).map_err(io_error)?;
    let mut dst=Connection::open_with_flags(&file,OpenFlags::SQLITE_OPEN_READ_WRITE|OpenFlags::SQLITE_OPEN_NOFOLLOW).map_err(db_error)?;
    configure(&dst)?;
    dst.pragma_update(None,"synchronous","FULL").map_err(db_error)?;
    {
        let b=Backup::new(source,&mut dst).map_err(db_error)?;
        let start=Instant::now();
        loop{
            if start.elapsed()>Duration::from_secs(120){return Err(err("ERR_IO_PERMISSION","迁移前备份超过安全等待时限。"))}
            match b.step(256).map_err(db_error)?{
                StepResult::Done=>break,
                StepResult::More=>{},
                _=>std::thread::sleep(Duration::from_millis(20)),
            }
        }
    }
    // Make the snapshot self-contained; never rely on a companion WAL.
    let mode:String=dst.pragma_update_and_check(None,"journal_mode","DELETE",|r|r.get(0)).map_err(db_error)?;
    if !mode.eq_ignore_ascii_case("delete"){return Err(schema_error("迁移快照未封存为独立文件。"))}
    verify_integrity(&dst)?;
    if validate_header(&dst)?!=source_version||revision(&dst)?!=expected_revision||schema(&dst)?!=*expected{
        return Err(schema_error("迁移前快照与锁定源库不一致。"));
    }
    drop(dst);
    for s in ["catalog.sqlite3-wal","catalog.sqlite3-shm","catalog.sqlite3-journal"]{
        if fs::symlink_metadata(attempt.join(s)).is_ok(){return Err(schema_error("迁移备份存在未封存日志。"))}
    }
    fs::OpenOptions::new().write(true).open(&file).map_err(io_error)?.sync_all().map_err(io_error)?;
    let (bytes,sha256,identity)=recovery::digest_bound(&file,None,None)?;
    let relative=format!("backups/migration-{id}/{DB}");
    // Receipt exists ONLY after an independently verified, synced backup.
    let mut receipt=fs::OpenOptions::new().create_new(true).write(true).open(attempt.join("verified-backup.json")).map_err(io_error)?;
    receipt.write_all(json!({"migration_id":id,"state":"verified_pre_migration","from":source_version,"to":CURRENT,
        "revision":expected_revision,"bytes":bytes,"sha256":sha256,"identity":identity,
        "catalog":DB,"standalone":true,"not_a_success_receipt":true}).to_string().as_bytes()).map_err(io_error)?;
    receipt.sync_all().map_err(io_error)?;
    #[cfg(unix)]{
        fs::File::open(&attempt).map_err(io_error)?.sync_all().map_err(io_error)?;
        fs::File::open(&root).map_err(io_error)?.sync_all().map_err(io_error)?;
        fs::File::open(dir).map_err(io_error)?.sync_all().map_err(io_error)?;
    }
    Ok(Snapshot{relative,file,bytes,sha256,identity})
}

/// Error messages carry a bounded attempt ID, never raw paths or source content.
fn attempted(e:CoreError,id:&str)->CoreError{
    err(e.code,&format!("{} 迁移编号：{id}；升级未成功确认，请先检查 health，不要继续写入或自动恢复。若备份目录有 verified-backup.json，可独立核验该备份；否则不要使用残留文件。",e.message))
}
fn migrate_impl(dir:&Path,after_ddl:impl FnOnce(&rusqlite::Transaction<'_>)->R<()>)->R<Value>{
    migrate_bound_impl(dir,None,after_ddl)
}
fn migrate_bound_impl(dir:&Path,bound:Option<&StartupMigrationPlan>,after_ddl:impl FnOnce(&rusqlite::Transaction<'_>)->R<()>)->R<Value>{
    // Refuse unknown/future/corrupt version before opening a writable handle.
    let read=raw_connection(dir,false)?;
    let v=validate_header(&read)?;
    if let Some(p)=bound {
        if p.from!=v||p.to!=CURRENT||p.revision!=revision(&read)?{return Err(startup_stale())}
    }
    if v==CURRENT{return Ok(json!({"schema_version":CURRENT,"migrated":false}))}
    drop(read);
    let guard=live_guard(&dir.join(DB))?;
    verify_path(dir,&guard)?;
    if let Some(p)=bound {if physical(&guard)?!=p.identity{return Err(startup_stale())}}
    let mut c=raw_connection(dir,true)?;
    c.pragma_update(None,"synchronous","FULL").map_err(db_error)?;
    let tx=c.transaction_with_behavior(TransactionBehavior::Immediate).map_err(db_error)?;
    let v=validate_header(&tx)?;
    let old_revision=revision(&tx)?;
    if let Some(p)=bound{if p.from!=v||p.to!=CURRENT||p.revision!=old_revision||physical(&guard)?!=p.identity{return Err(startup_stale())}}
    if v==CURRENT {return Ok(json!({"schema_version":CURRENT,"migrated":false}))}
    if old_revision==i64::MAX{return Err(schema_error("台账修订号越界；拒绝升级。"))}
    verify_integrity(&tx)?;
    let source_schema=schema(&tx)?;
    // The app lazily persists two known scope-picker tables, outside versioned
    // DDL. A valid existing picker must survive the upgrade, not be treated as
    // arbitrary extra schema. Partial/modified tables still fail exact equality.
    let picker=source_schema.iter().any(|r|r.0=="table"&&["scope_picker_meta","scope_picker_root"].contains(&r.1.as_str()));
    let expected=expected_schema_with_picker(v,picker)?;
    if !known_schema(&source_schema,expected){return Err(schema_error("台账原版结构与已知发行版不符；拒绝迁移。"))}
    verify_path(dir,&guard)?;
    let id=fresh_id()?;
    // BEGIN IMMEDIATE reserves the writer; this separate read transaction
    // sees the committed WAL view and cannot race with cooperating SQLite writes.
    let source=raw_connection(dir,false).map_err(|e|attempted(e,&id))?;
    source.execute_batch("BEGIN").map_err(|e|attempted(db_error(e),&id))?;
    let out=(||->R<Value>{
        if validate_header(&source)?!=v||revision(&source)?!=old_revision||schema(&source)?!=source_schema{
            return Err(schema_error("迁移前读取视图和写锁源不一致。"))
        }
        let snapshot=backup(dir,&source,v,old_revision,&source_schema,&id)?;
        drop(source); // finish reader before upgrading, including rollback-journal catalogs
        verify_path(dir,&guard)?;
        if v==1{tx.execute_batch(DDL2).map_err(db_error)?;}
        if v<3{tx.execute_batch(DDL3).map_err(db_error)?;}
        if v<4{tx.execute_batch(DDL4).map_err(db_error)?;}
        if v<5{tx.execute_batch(DDL5).map_err(db_error)?;}
        if v<6{tx.execute_batch(DDL6).map_err(db_error)?;}
        if v<7{tx.execute_batch(DDL7).map_err(db_error)?;}
        if v<8{tx.execute_batch(DDL8).map_err(db_error)?;}
        if v<9{tx.execute_batch(DDL9).map_err(db_error)?;}
        if v<10{tx.execute_batch(DDL10).map_err(db_error)?;}
        if v<11{tx.execute_batch(DDL11).map_err(db_error)?;}
        if v<12{tx.execute_batch(DDL12).map_err(db_error)?;}
        if v<13{tx.execute_batch(DDL13).map_err(db_error)?;}
        if v<14{tx.execute_batch(DDL14).map_err(db_error)?;}
        if v<15{tx.execute_batch(DDL15).map_err(db_error)?;}
        if v<16{tx.execute_batch(DDL16).map_err(db_error)?;}
        if v<17{tx.execute_batch(DDL17).map_err(db_error)?;}
        if v<18{tx.execute_batch(DDL18).map_err(db_error)?;}
        if v<19{tx.execute_batch(DDL19).map_err(db_error)?;}
        if v<20{tx.execute_batch(DDL20).map_err(db_error)?;}
        if v<21{tx.execute_batch(DDL21).map_err(db_error)?;}
        if v<22{tx.execute_batch(DDL22).map_err(db_error)?;}
        if v<23{tx.execute_batch(DDL23).map_err(db_error)?;}
        if v<24{tx.execute_batch(DDL24).map_err(db_error)?;}
        tx.execute_batch(DDL25).map_err(db_error)?;
        after_ddl(&tx)?;
        if tx.execute("UPDATE catalog_meta SET global_revision=global_revision+1,updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE id=1 AND global_revision=?",[old_revision]).map_err(db_error)?!=1{
            return Err(schema_error("迁移修订号异常。"))
        }
        let detail=json!({"from":v,"to":CURRENT,"previous_revision":old_revision,"backup_relative_path":snapshot.relative,
            "sha256":snapshot.sha256,"bytes":snapshot.bytes});
        tx.execute("INSERT INTO operation_journal(id,operation_type,step_index,status,detail_json,created_at,updated_at)
            VALUES(?,'schema_upgrade',1,'completed',?,datetime('now'),datetime('now'))",params![id,detail.to_string()]).map_err(db_error)?;
        let upgraded_schema=schema(&tx)?;
        if validate_header(&tx)?!=CURRENT||!known_schema(&upgraded_schema,expected_schema_with_picker(CURRENT,picker)?)
            ||(v>=13&&!source_schema.iter().all(|entry|upgraded_schema.contains(entry))){
            return Err(schema_error("升级后结构校验失败。"))
        }
        verify_integrity(&tx)?;
        verify_path(dir,&guard)?;
        reverify(&snapshot)?;
        Ok(json!({"schema_version":CURRENT,"migrated":true,"migration_id":id,"backup":detail,"global_revision":old_revision+1}))
    })();
    match out {
        Ok(value)=>{tx.commit().map_err(|e|attempted(db_error(e),&id))?;Ok(value)},
        Err(e)=>match tx.rollback(){
            Ok(())=>Err(attempted(e,&id)),
            Err(_)=>Err(attempted(err("ERR_IO_PERMISSION","迁移失败且无法确认事务回滚，请停止使用当前台账。"),&id)),
        }
    }
}
pub fn upgrade(dir:&Path)->R<Value>{migrate_impl(dir,|_|Ok(()))}

/// Read-only exact desktop migration proposal. Existing automatic compatibility
/// stays available to core callers and CLI; the desktop shell can wait for
/// explicit human consent before requesting the existing verified upgrade.
#[derive(Debug,Clone)]
pub struct StartupMigrationPlan{pub from:i64,pub to:i64,pub revision:i64,identity:(Value,Value)}
fn startup_stale()->CoreError{err("ERR_STALE_REVISION","台账版本、修订号或物理身份已改变；请重新打开软件并核对迁移。")}
pub fn startup_migration_plan(dir:&Path)->R<Option<StartupMigrationPlan>>{
    if !dir.exists(){return Ok(None)}
    valid_dir(dir)?;
    if link_like(&dir.join(DB)){return Err(err("ERR_IO_PERMISSION","拒绝链接台账。"))}
    if !dir.join(DB).exists(){return Ok(None)}
    let guard=live_guard(&dir.join(DB))?;
    verify_path(dir,&guard)?;
    let c=raw_connection(dir,false)?;
    let from=validate_header(&c)?;
    let rev=revision(&c)?;
    verify_path(dir,&guard)?;
    if from==CURRENT{return Ok(None)}
    Ok(Some(StartupMigrationPlan{from,to:CURRENT,revision:rev,identity:physical(&guard)?}))
}
pub fn apply_startup_migration(dir:&Path,plan:&StartupMigrationPlan)->R<Value>{
    migrate_bound_impl(dir,Some(plan),|_|Ok(()))
}

/// Desktop startup only: existing native database can upgrade automatically.
/// Empty/unavailable directory never creates a database. Future schema errors
/// propagate before the first window, not via an application write operation.
pub fn prepare_catalog_on_startup(dir:&Path)->R<Option<Value>>{
    if !dir.exists(){return Ok(None)}
    valid_dir(dir)?;
    if link_like(&dir.join(DB)){return Err(err("ERR_IO_PERMISSION","拒绝链接台账。"))}
    if !dir.join(DB).exists(){return Ok(None)}
    let c=raw_connection(dir,false)?;
    let v=validate_header(&c)?;
    drop(c);
    if v<CURRENT {upgrade(dir).map(Some)} else {Ok(None)}
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]
    fn v11_category_upgrade_backup_and_transaction_rollback(){
        let d=tempfile::tempdir().unwrap();
        let c=Connection::open(d.path().join(DB)).unwrap();
        for ddl in [DDL,DDL2,DDL3,DDL4,DDL5,DDL6,DDL7,DDL8,DDL9,DDL10,DDL11] {
            c.execute_batch(ddl).unwrap();
        }
        c.execute("INSERT INTO app_settings VALUES('v11-fixture','{}','t')",[]).unwrap();
        c.execute("INSERT INTO user_overrides VALUES('old-manual','canonical_path','C:/Fixture','never_merge','{}','t')",[]).unwrap();
        c.execute("INSERT INTO provisional_shallow_reports VALUES('old-report','volume','root','C:/Fixture','{}','t','t',1)",[]).unwrap();
        c.execute("INSERT INTO provisional_shallow_candidates VALUES('old-item','volume','root','project_names','saved','unclassified','{}','old-report','t','t',1)",[]).unwrap();
        let original_schema=schema(&c).unwrap();
        drop(c);
        assert!(migrate_impl(d.path(),|tx|{
            assert_eq!(validate_header(tx).unwrap(),CURRENT);
            assert!(tx.prepare("SELECT count(*) FROM provisional_category_decisions").is_ok());
            Err(err("ERR_DB_INCOMPATIBLE","synthetic v12 post-DDL failure"))
        }).unwrap_err().message.contains("synthetic v12"));
        let rolled_back=raw_connection(d.path(),false).unwrap();
        assert_eq!(validate_header(&rolled_back).unwrap(),11);
        assert_eq!(schema(&rolled_back).unwrap(),original_schema);
        assert_eq!(revision(&rolled_back).unwrap(),1);
        drop(rolled_back);
        let result=upgrade(d.path()).unwrap();
        let backup_path=d.path().join(result["backup"]["backup_relative_path"].as_str().unwrap());
        let old=Connection::open_with_flags(&backup_path,OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
        let live=raw_connection(d.path(),false).unwrap();
        assert_eq!(validate_header(&old).unwrap(),11);
        assert_eq!(schema(&old).unwrap(),original_schema);
        assert_eq!(validate_header(&live).unwrap(),CURRENT);
        assert_eq!(revision(&live).unwrap(),2);
        assert_eq!(live.query_row("SELECT count(*) FROM provisional_category_decisions",[],|r|r.get::<_,i64>(0)).unwrap(),0);
        assert_eq!(live.query_row("SELECT value_json FROM app_settings WHERE key='v11-fixture'",[],|r|r.get::<_,String>(0)).unwrap(),"{}");
        for catalog in [&old,&live] {
            assert_eq!(catalog.query_row("SELECT override_kind FROM user_overrides WHERE id='old-manual'",[],|r|r.get::<_,String>(0)).unwrap(),"never_merge");
            assert_eq!(catalog.query_row("SELECT group_evidence_json FROM provisional_shallow_candidates WHERE provisional_id='old-item'",[],|r|r.get::<_,String>(0)).unwrap(),"{}");
        }
        assert!(original_schema.iter().all(|entry|schema(&live).unwrap().contains(entry)));
    }
    #[test]
    fn v12_visibility_upgrade_backup_and_transaction_rollback(){
        let d=tempfile::tempdir().unwrap();
        let c=Connection::open(d.path().join(DB)).unwrap();
        for ddl in [DDL,DDL2,DDL3,DDL4,DDL5,DDL6,DDL7,DDL8,DDL9,DDL10,DDL11,DDL12] {
            c.execute_batch(ddl).unwrap();
        }
        c.execute("INSERT INTO user_overrides VALUES('old-manual','canonical_path','C:/Fixture','never_merge','{}','t')",[]).unwrap();
        c.execute("INSERT INTO provisional_shallow_reports VALUES('old-report','volume','root','C:/Fixture','{}','t','t',1)",[]).unwrap();
        c.execute("INSERT INTO provisional_shallow_candidates VALUES('old-item','volume','root','project_names','saved','unclassified','{}','old-report','t','t',1)",[]).unwrap();
        c.execute("INSERT INTO provisional_category_decisions VALUES(2,?1,?2,'old-report','project',NULL,'t')",params!["a".repeat(64),"b".repeat(64)]).unwrap();
        c.execute("UPDATE catalog_meta SET global_revision=2 WHERE id=1",[]).unwrap();
        let original_schema=schema(&c).unwrap();
        drop(c);
        assert!(migrate_impl(d.path(),|tx|{
            assert_eq!(validate_header(tx).unwrap(),CURRENT);
            assert!(tx.prepare("SELECT count(*) FROM provisional_visibility_decisions").is_ok());
            Err(err("ERR_DB_INCOMPATIBLE","synthetic v13 post-DDL failure"))
        }).unwrap_err().message.contains("synthetic v13"));
        let rolled_back=raw_connection(d.path(),false).unwrap();
        assert_eq!(validate_header(&rolled_back).unwrap(),12);
        assert_eq!(schema(&rolled_back).unwrap(),original_schema);
        assert_eq!(revision(&rolled_back).unwrap(),2);
        drop(rolled_back);
        let result=upgrade(d.path()).unwrap();
        let backup_path=d.path().join(result["backup"]["backup_relative_path"].as_str().unwrap());
        let old=Connection::open_with_flags(&backup_path,OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
        let live=raw_connection(d.path(),false).unwrap();
        assert_eq!(validate_header(&old).unwrap(),12);
        assert_eq!(schema(&old).unwrap(),original_schema);
        assert_eq!(validate_header(&live).unwrap(),CURRENT);
        assert_eq!(revision(&live).unwrap(),3);
        assert_eq!(live.query_row("SELECT count(*) FROM provisional_visibility_decisions",[],|r|r.get::<_,i64>(0)).unwrap(),0);
        for catalog in [&old,&live] {
            assert_eq!(catalog.query_row("SELECT category FROM provisional_category_decisions WHERE revision=2",[],|r|r.get::<_,String>(0)).unwrap(),"project");
            assert_eq!(catalog.query_row("SELECT override_kind FROM user_overrides WHERE id='old-manual'",[],|r|r.get::<_,String>(0)).unwrap(),"never_merge");
            assert_eq!(catalog.query_row("SELECT group_evidence_json FROM provisional_shallow_candidates WHERE provisional_id='old-item'",[],|r|r.get::<_,String>(0)).unwrap(),"{}");
        }
        assert!(original_schema.iter().all(|entry|schema(&live).unwrap().contains(entry)));
    }
    #[test]
    fn v13_manual_items_upgrade_backup_and_transaction_rollback(){
        let d=tempfile::tempdir().unwrap();
        let c=Connection::open(d.path().join(DB)).unwrap();
        for ddl in [DDL,DDL2,DDL3,DDL4,DDL5,DDL6,DDL7,DDL8,DDL9,DDL10,DDL11,DDL12] {
            c.execute_batch(ddl).unwrap();
        }
        let other_line_endings=if DDL13.contains("\r\n"){DDL13.replace("\r\n","\n")}else{DDL13.replace("\n","\r\n")};
        assert_ne!(DDL13,other_line_endings);
        assert!(!known_ddl(Some("CREATE TABLE x(id TEXT)"),"CREATE TABLE x(id INTEGER)"));
        c.execute_batch(&other_line_endings).unwrap();
        c.execute("INSERT INTO user_overrides VALUES('old-manual','canonical_path','C:/Fixture','never_merge','{}','t')",[]).unwrap();
        c.execute("INSERT INTO provisional_shallow_reports VALUES('old-report','volume','root','C:/Fixture','{}','t','t',1)",[]).unwrap();
        c.execute("INSERT INTO provisional_category_decisions VALUES(2,?1,?2,'old-report','project',NULL,'t')",params!["a".repeat(64),"b".repeat(64)]).unwrap();
        c.execute("INSERT INTO provisional_visibility_decisions VALUES(3,?1,?2,'old-report',1,NULL,'t')",params!["a".repeat(64),"b".repeat(64)]).unwrap();
        c.execute("UPDATE catalog_meta SET global_revision=3 WHERE id=1",[]).unwrap();
        let original_schema=schema(&c).unwrap();drop(c);
        assert!(migrate_impl(d.path(),|tx|{
            assert_eq!(validate_header(tx).unwrap(),14);
            assert!(tx.prepare("SELECT count(*) FROM provisional_manual_items").is_ok());
            assert!(tx.prepare("SELECT count(*) FROM provisional_manual_item_decisions").is_ok());
            Err(err("ERR_DB_INCOMPATIBLE","synthetic v14 post-DDL failure"))
        }).unwrap_err().message.contains("synthetic v14"));
        let rolled=raw_connection(d.path(),false).unwrap();assert_eq!(validate_header(&rolled).unwrap(),13);
        assert_eq!(schema(&rolled).unwrap(),original_schema);assert_eq!(revision(&rolled).unwrap(),3);drop(rolled);
        let result=upgrade(d.path()).unwrap();
        let backup_path=d.path().join(result["backup"]["backup_relative_path"].as_str().unwrap());
        let old=Connection::open_with_flags(&backup_path,OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
        let live=raw_connection(d.path(),false).unwrap();assert_eq!(validate_header(&old).unwrap(),13);
        assert_eq!(schema(&old).unwrap(),original_schema);assert_eq!(validate_header(&live).unwrap(),14);
        assert_eq!(revision(&live).unwrap(),4);
        assert_eq!(live.query_row("SELECT count(*) FROM provisional_manual_items",[],|r|r.get::<_,i64>(0)).unwrap(),0);
        assert_eq!(live.query_row("SELECT count(*) FROM provisional_manual_item_decisions",[],|r|r.get::<_,i64>(0)).unwrap(),0);
        for cat in [&old,&live]{
            assert_eq!(cat.query_row("SELECT category FROM provisional_category_decisions WHERE revision=2",[],|r|r.get::<_,String>(0)).unwrap(),"project");
            assert_eq!(cat.query_row("SELECT ignored FROM provisional_visibility_decisions WHERE revision=3",[],|r|r.get::<_,bool>(0)).unwrap(),true);
            assert_eq!(cat.query_row("SELECT override_kind FROM user_overrides WHERE id='old-manual'",[],|r|r.get::<_,String>(0)).unwrap(),"never_merge");
        }
        assert!(original_schema.iter().all(|entry|schema(&live).unwrap().contains(entry)));
    }

    #[test]
    fn v15_manual_entry_upgrade_preserves_history_and_rolls_back(){
        let d=tempfile::tempdir().unwrap();let c=Connection::open(d.path().join(DB)).unwrap();
        for ddl in [DDL,DDL2,DDL3,DDL4,DDL5,DDL6,DDL7,DDL8,DDL9,DDL10,DDL11,DDL12,DDL13,DDL14,DDL15]{c.execute_batch(ddl).unwrap();}
        let a="a".repeat(64);let b="b".repeat(64);
        c.execute("INSERT INTO provisional_shallow_reports VALUES('old-report','volume','root','C:/Fixture','{}','t','t',1)",[]).unwrap();
        c.execute("INSERT INTO provisional_category_decisions VALUES(2,?1,?2,'old-report','project',NULL,'t')",params![a,b]).unwrap();
        c.execute("INSERT INTO provisional_visibility_decisions VALUES(3,?1,?2,'old-report',1,NULL,'t')",params![a,b]).unwrap();
        c.execute("INSERT INTO provisional_undo_events VALUES(4,3,'visibility',?1,?2,'t')",params![a,b]).unwrap();
        c.execute("UPDATE catalog_meta SET global_revision=4 WHERE id=1",[]).unwrap();
        let original=schema(&c).unwrap();drop(c);
        let failed=migrate_impl(d.path(),|tx|{
            assert_eq!(validate_header(tx).unwrap(),16);assert!(tx.prepare("SELECT * FROM provisional_manual_entrypoints").is_ok());
            Err(err("ERR_DB_INCOMPATIBLE","synthetic v16 post-DDL transaction failure"))
        }).unwrap_err();assert!(failed.message.contains("synthetic v16"));
        let rolled=raw_connection(d.path(),false).unwrap();assert_eq!(validate_header(&rolled).unwrap(),15);
        assert_eq!(schema(&rolled).unwrap(),original);assert_eq!(revision(&rolled).unwrap(),4);drop(rolled);
        let result=upgrade(d.path()).unwrap();let old_path=d.path().join(result["backup"]["backup_relative_path"].as_str().unwrap());
        let old=Connection::open_with_flags(&old_path,OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
        let live=raw_connection(d.path(),false).unwrap();assert_eq!(validate_header(&old).unwrap(),15);assert_eq!(validate_header(&live).unwrap(),16);
        assert_eq!(schema(&old).unwrap(),original);assert!(original.iter().all(|r|schema(&live).unwrap().contains(r)));
        assert_eq!(revision(&live).unwrap(),5);
        for db in [&old,&live]{assert_eq!(db.query_row("SELECT count(*) FROM provisional_undo_events",[],|r|r.get::<_,i64>(0)).unwrap(),1);}
        assert_eq!(live.query_row("SELECT count(*) FROM provisional_manual_entrypoints",[],|r|r.get::<_,i64>(0)).unwrap(),0);
    }

    #[test]
    fn v14_undo_upgrade_backup_and_transaction_rollback(){
        let d=tempfile::tempdir().unwrap();let c=Connection::open(d.path().join(DB)).unwrap();
        for ddl in [DDL,DDL2,DDL3,DDL4,DDL5,DDL6,DDL7,DDL8,DDL9,DDL10,DDL11,DDL12,DDL13,DDL14]{c.execute_batch(ddl).unwrap();}
        let a="a".repeat(64);let b="b".repeat(64);
        c.execute("INSERT INTO provisional_shallow_reports VALUES('old-report','volume','root','C:/Fixture','{}','t','t',1)",[]).unwrap();
        c.execute("INSERT INTO provisional_category_decisions VALUES(2,?1,?2,'old-report','project',NULL,'t')",params![a,b]).unwrap();
        c.execute("INSERT INTO provisional_visibility_decisions VALUES(3,?1,?2,'old-report',1,NULL,'t')",params![a,b]).unwrap();
        c.execute("INSERT INTO provisional_manual_items VALUES(?1,'volume','instance','file','C:\\','root','C:\\Fixture',0,'old-manual','model',4,'t')",[&a]).unwrap();
        c.execute("INSERT INTO provisional_manual_item_decisions VALUES(5,?1,'category','project','model','t')",[&a]).unwrap();
        c.execute("UPDATE catalog_meta SET global_revision=5 WHERE id=1",[]).unwrap();
        let original=schema(&c).unwrap();drop(c);
        let failed=migrate_impl(d.path(),|tx|{
            assert_eq!(validate_header(tx).unwrap(),15);assert!(tx.prepare("SELECT * FROM provisional_undo_events").is_ok());
            Err(err("ERR_DB_INCOMPATIBLE","synthetic v15 post-DDL transaction failure"))
        }).unwrap_err();assert!(failed.message.contains("synthetic v15"));
        let rolled=raw_connection(d.path(),false).unwrap();assert_eq!(validate_header(&rolled).unwrap(),14);
        assert_eq!(schema(&rolled).unwrap(),original);assert_eq!(revision(&rolled).unwrap(),5);drop(rolled);
        let result=upgrade(d.path()).unwrap();let backup=d.path().join(result["backup"]["backup_relative_path"].as_str().unwrap());
        let old=Connection::open_with_flags(&backup,OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();let live=raw_connection(d.path(),false).unwrap();
        assert_eq!(validate_header(&old).unwrap(),14);assert_eq!(schema(&old).unwrap(),original);
        assert_eq!(validate_header(&live).unwrap(),15);assert_eq!(revision(&live).unwrap(),6);
        for db in [&old,&live]{
            assert_eq!(db.query_row("SELECT category FROM provisional_category_decisions WHERE revision=2",[],|r|r.get::<_,String>(0)).unwrap(),"project");
            assert_eq!(db.query_row("SELECT ignored FROM provisional_visibility_decisions WHERE revision=3",[],|r|r.get::<_,bool>(0)).unwrap(),true);
            assert_eq!(db.query_row("SELECT display_name FROM provisional_manual_items WHERE created_revision=4",[],|r|r.get::<_,String>(0)).unwrap(),"old-manual");
            assert_eq!(db.query_row("SELECT value FROM provisional_manual_item_decisions WHERE revision=5",[],|r|r.get::<_,String>(0)).unwrap(),"project");
        }
        assert!(original.iter().all(|entry|schema(&live).unwrap().contains(entry)));
        assert_eq!(live.query_row("SELECT count(*) FROM provisional_undo_events",[],|r|r.get::<_,i64>(0)).unwrap(),0);
    }
    #[test]
    fn desktop_v3_proposal_decline_stale_and_confirm(){
        let d=tempfile::tempdir().unwrap();let path=d.path().join(DB);
        let mut c=Connection::open(&path).unwrap();c.execute_batch(DDL).unwrap();c.execute_batch(DDL2).unwrap();c.execute_batch(DDL3).unwrap();pandian_m1_scopes::install_schema(&mut c).unwrap();c.execute("INSERT INTO scope_picker_meta VALUES(1,7,2)",[]).unwrap();c.execute("INSERT INTO scope_picker_root VALUES(0,'scope-1','C:/Existing',8,'win-c','fid',NULL)",[]).unwrap();
        c.execute("INSERT INTO app_settings VALUES('fixture','{\"preexisting\":true}','t')",[]).unwrap();drop(c);
        let original=fs::read(&path).unwrap();
        let plan=startup_migration_plan(d.path()).unwrap().unwrap();
        assert_eq!((plan.from,plan.to,plan.revision),(3,CURRENT,1));
        // Read-only proposal, callback declining would not call apply.
        assert_eq!(fs::read(&path).unwrap(),original);assert!(!d.path().join("backups").exists());
        let c=Connection::open(&path).unwrap();c.execute("UPDATE catalog_meta SET global_revision=2 WHERE id=1",[]).unwrap();drop(c);
        assert_eq!(apply_startup_migration(d.path(),&plan).unwrap_err().code,"ERR_STALE_REVISION");assert!(!d.path().join("backups").exists());
        let confirmed=startup_migration_plan(d.path()).unwrap().unwrap();
        let v=apply_startup_migration(d.path(),&confirmed).unwrap();assert_eq!(v["migrated"],true);assert_eq!(v["global_revision"],3);
        let backup=d.path().join(v["backup"]["backup_relative_path"].as_str().unwrap());
        let receipt:Value=serde_json::from_slice(&fs::read(backup.parent().unwrap().join("verified-backup.json")).unwrap()).unwrap();
        assert_eq!(receipt["sha256"],v["backup"]["sha256"]);
        let old=Connection::open_with_flags(&backup,OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();assert_eq!(validate_header(&old).unwrap(),3);assert_eq!(revision(&old).unwrap(),2);
        let live=raw_connection(d.path(),false).unwrap();assert_eq!(validate_header(&live).unwrap(),CURRENT);assert_eq!(live.query_row("SELECT revision FROM scope_picker_meta",[],|r|r.get::<_,i64>(0)).unwrap(),7);assert_eq!(old.query_row("SELECT revision FROM scope_picker_meta",[],|r|r.get::<_,i64>(0)).unwrap(),7);
        assert_eq!(live.query_row("SELECT value_json FROM app_settings WHERE key='fixture'",[],|r|r.get::<_,String>(0)).unwrap(),"{\"preexisting\":true}");
        assert!(startup_migration_plan(d.path()).unwrap().is_none());
        assert_eq!(fs::read_dir(d.path().join("backups")).unwrap().count(),1);
    }
    #[test]
    fn desktop_proposal_replaced_identity_refused(){
        let d=tempfile::tempdir().unwrap();let path=d.path().join(DB);
        let c=Connection::open(&path).unwrap();c.execute_batch(DDL).unwrap();drop(c);
        let proposal=startup_migration_plan(d.path()).unwrap().unwrap();
        fs::rename(&path,d.path().join("original.sqlite")).unwrap();fs::copy(d.path().join("original.sqlite"),&path).unwrap();
        assert_eq!(apply_startup_migration(d.path(),&proposal).unwrap_err().code,"ERR_STALE_REVISION");
        assert!(!d.path().join("backups").exists());
        let empty=tempfile::tempdir().unwrap();assert!(startup_migration_plan(empty.path()).unwrap().is_none());
    }

    #[test]
    fn fault_after_ddl_rolls_back(){
        let d=tempfile::tempdir().unwrap();
        let c=Connection::open(d.path().join(DB)).unwrap();c.execute_batch(DDL).unwrap();
        c.execute("INSERT INTO app_settings VALUES('fixture','{}','t')",[]).unwrap();drop(c);
        let e=migrate_impl(d.path(),|_|Err(err("ERR_DB_INCOMPATIBLE","synthetic post-DDL fault"))).unwrap_err();
        assert!(e.message.contains("synthetic post-DDL fault")&&e.message.contains("迁移编号"));
        let c=raw_connection(d.path(),false).unwrap();assert_eq!(validate_header(&c).unwrap(),1);
        assert_eq!(revision(&c).unwrap(),1);
        assert_eq!(c.query_row("SELECT count(*) FROM schema_migrations",[],|r|r.get::<_,i64>(0)).unwrap(),1);
        assert_eq!(c.query_row("SELECT count(*) FROM operation_journal",[],|r|r.get::<_,i64>(0)).unwrap(),0);
        assert_eq!(c.query_row("SELECT count(*) FROM sqlite_schema WHERE name='idx_assets_active_display_name'",[],|r|r.get::<_,i64>(0)).unwrap(),0);
        assert_eq!(c.query_row("SELECT value_json FROM app_settings WHERE key='fixture'",[],|r|r.get::<_,String>(0)).unwrap(),"{}");
        let attempt=fs::read_dir(d.path().join("backups")).unwrap().next().unwrap().unwrap().path();
        assert!(attempt.join("verified-backup.json").is_file());
        let saved=Connection::open_with_flags(attempt.join(DB),OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
        assert_eq!(validate_header(&saved).unwrap(),1);
    }
    #[test]
    fn backup_changed_after_ddl_aborts_before_commit(){
        let d=tempfile::tempdir().unwrap();
        let c=Connection::open(d.path().join(DB)).unwrap();c.execute_batch(DDL).unwrap();drop(c);
        let e=migrate_impl(d.path(),|_|{
            let attempt=fs::read_dir(d.path().join("backups")).unwrap().next().unwrap().unwrap().path();
            let path=attempt.join(DB);fs::write(path,b"synthetic replaced backup").unwrap();Ok(())
        }).unwrap_err();
        assert_eq!(e.code,"ERR_STALE_REVISION");assert!(e.message.contains("迁移编号"));
        let c=raw_connection(d.path(),false).unwrap();
        assert_eq!(validate_header(&c).unwrap(),1);assert_eq!(revision(&c).unwrap(),1);
    }

}

#[cfg(test)]
mod archive_upgrade_tests;

#[cfg(test)]
mod active_launch_upgrade_tests {
    use super::*;

    #[test]
    fn v16_upgrade_activates_only_latest_per_owner_and_retains_both_backups() {
        let dir = tempfile::tempdir().unwrap();
        let conn = Connection::open(dir.path().join(DB)).unwrap();
        for ddl in [DDL,DDL2,DDL3,DDL4,DDL5,DDL6,DDL7,DDL8,DDL9,DDL10,DDL11,DDL12,DDL13,DDL14,DDL15,DDL16] {
            conn.execute_batch(ddl).unwrap();
        }
        let candidate = "a".repeat(64);
        let owner = "b".repeat(64);
        let other_owner = "c".repeat(64);
        conn.execute("INSERT INTO provisional_shallow_reports VALUES('old-report','volume','root','D:/Fixture','{}','t','t',1)",[]).unwrap();
        conn.execute("INSERT INTO provisional_category_decisions VALUES(2,?1,?2,'old-report','project',NULL,'t')",params![candidate,owner]).unwrap();
        conn.execute("INSERT INTO provisional_visibility_decisions VALUES(3,?1,?2,'old-report',1,NULL,'t')",params![candidate,owner]).unwrap();
        conn.execute("INSERT INTO provisional_undo_events VALUES(4,3,'visibility',?1,?2,'t')",params![candidate,owner]).unwrap();
        conn.execute("INSERT INTO provisional_manual_items VALUES(?1,'volume','instance','file','D:\\','root','D:\\Fixture',0,'old-manual','model',5,'t')",[&other_owner]).unwrap();
        conn.execute("INSERT INTO provisional_manual_item_decisions VALUES(6,?1,'category','project','model','t')",[&other_owner]).unwrap();
        for (rev,key,name) in [(7,&owner,"old.exe"),(8,&other_owner,"other.exe"),(9,&owner,"latest.exe")] {
            let stamp=json!({"stamp":{"file_identity":{"volume_id":"volume","file_id":rev.to_string()}},"volume_instance":"instance"});
            conn.execute("INSERT INTO provisional_manual_entrypoints VALUES(?1,?2,?3,?4,?5,?6,'t')",
                params![rev,candidate,key,r"D:\Fixture",format!(r"D:\Fixture\{name}"),stamp.to_string()]).unwrap();
        }
        conn.execute("UPDATE catalog_meta SET global_revision=9 WHERE id=1",[]).unwrap();
        let original_schema = schema(&conn).unwrap();
        fn read_history(conn:&Connection)->Vec<(i64,String,String,String,String,String,String)>{
            conn.prepare("SELECT * FROM provisional_manual_entrypoints ORDER BY revision").unwrap().query_map([],|r|
                Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?,r.get(5)?,r.get(6)?)))
                .unwrap().collect::<rusqlite::Result<_>>().unwrap()
        }
        fn read_active(conn:&Connection)->Vec<(i64,bool)>{
            conn.prepare("SELECT * FROM provisional_active_launch_entries ORDER BY confirmation_revision").unwrap().query_map([],|r|
                Ok((r.get(0)?,r.get(1)?))).unwrap().collect::<rusqlite::Result<_>>().unwrap()
        }
        let history = read_history(&conn);
        drop(conn);
        let failure = migrate_impl(dir.path(),|tx|{
            assert_eq!(validate_header(tx).unwrap(),17);
            assert_eq!(read_active(tx),vec![(8,true),(9,true)]);
            assert_eq!(read_history(tx),history);
            Err(err("ERR_DB_INCOMPATIBLE","synthetic v17 failure after DDL"))
        }).unwrap_err();
        assert!(failure.message.contains("synthetic v17"));
        let rolled = raw_connection(dir.path(),false).unwrap();
        assert_eq!(validate_header(&rolled).unwrap(),16);
        assert_eq!(schema(&rolled).unwrap(),original_schema);
        assert_eq!(revision(&rolled).unwrap(),9);
        assert_eq!(read_history(&rolled),history);
        drop(rolled);
        let result = upgrade(dir.path()).unwrap();
        let path = dir.path().join(result["backup"]["backup_relative_path"].as_str().unwrap());
        let live = raw_connection(dir.path(),false).unwrap();
        assert_eq!(validate_header(&live).unwrap(),17);
        assert_eq!(revision(&live).unwrap(),10);
        assert_eq!(read_active(&live),vec![(8,true),(9,true)]);
        assert_eq!(read_history(&live),history);
        let backups: Vec<_> = fs::read_dir(dir.path().join("backups")).unwrap()
            .map(|entry|entry.unwrap().path().join(DB)).collect();
        assert!(backups.contains(&path));
        assert_eq!(backups.len(),2);
        for backup in backups {
            let old = Connection::open_with_flags(backup,OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
            assert_eq!(validate_header(&old).unwrap(),16);
            assert_eq!(schema(&old).unwrap(),original_schema);
            assert_eq!(read_history(&old),history);
        }
        for (table,count) in [("provisional_category_decisions",1),("provisional_visibility_decisions",1),
            ("provisional_manual_items",1),("provisional_manual_item_decisions",1),("provisional_undo_events",1)] {
            let sql = format!("SELECT count(*) FROM {table}");
            assert_eq!(live.query_row(&sql,[],|r|r.get::<_,i64>(0)).unwrap(),count);
        }
        assert!(original_schema.iter().all(|entry|schema(&live).unwrap().contains(entry)));
        assert!(!upgrade(dir.path()).unwrap()["migrated"].as_bool().unwrap());
    }
}

#[cfg(test)]
mod launch_cwd_upgrade_tests {
    use super::*;

    #[test]
    fn v17_upgrade_is_additive_and_rolls_back_after_cwd_ddl() {
        let dir=tempfile::tempdir().unwrap();
        let conn=Connection::open(dir.path().join(DB)).unwrap();
        for ddl in [DDL,DDL2,DDL3,DDL4,DDL5,DDL6,DDL7,DDL8,DDL9,DDL10,DDL11,DDL12,DDL13,DDL14,DDL15,DDL16,DDL17] {
            conn.execute_batch(ddl).unwrap();
        }
        let candidate="a".repeat(64);
        let owner="b".repeat(64);
        conn.execute("INSERT INTO provisional_shallow_reports VALUES('old-report','volume','root','G:/Fixture','{}','t','t',1)",[]).unwrap();
        conn.execute("INSERT INTO provisional_category_decisions VALUES(2,?1,?2,'old-report','project',NULL,'t')",params![candidate,owner]).unwrap();
        conn.execute("INSERT INTO provisional_visibility_decisions VALUES(3,?1,?2,'old-report',1,NULL,'t')",params![candidate,owner]).unwrap();
        conn.execute("INSERT INTO provisional_undo_events VALUES(4,3,'visibility',?1,?2,'t')",params![candidate,owner]).unwrap();
        conn.execute("INSERT INTO provisional_manual_items VALUES(?1,'volume','instance','file','G:\\','root','G:\\Fixture',0,'old-manual','model',5,'t')",[&owner]).unwrap();
        conn.execute("INSERT INTO provisional_manual_item_decisions VALUES(6,?1,'category','project','model','t')",[&owner]).unwrap();
        for rev in 7..=14 {
            conn.execute("INSERT INTO provisional_manual_entrypoints VALUES(?1,?2,?3,?4,?5,'{}','t')",
                params![rev,candidate,owner,r"G:\Fixture",format!(r"G:\Fixture\Fixture{rev}.exe")]).unwrap();
        }
        for (active,preferred) in [(10,true),(12,false),(14,false)] {
            conn.execute("INSERT INTO provisional_active_launch_entries VALUES(?1,?2)",params![active,preferred]).unwrap();
        }
        conn.execute("UPDATE catalog_meta SET global_revision=14 WHERE id=1",[]).unwrap();
        fn legacy_data(c:&Connection)->Vec<Vec<Vec<rusqlite::types::Value>>> {
            [
                ("provisional_category_decisions","revision"),("provisional_visibility_decisions","revision"),
                ("provisional_undo_events","revision"),("provisional_manual_items","created_revision"),
                ("provisional_manual_item_decisions","revision"),("provisional_manual_entrypoints","revision"),
                ("provisional_active_launch_entries","confirmation_revision"),("provisional_shallow_reports","report_digest"),
            ].iter().map(|(table,order)| {
                let mut query=c.prepare(&format!("SELECT * FROM {table} ORDER BY {order}")).unwrap();
                let columns=query.column_count();
                query.query_map([],|row|(0..columns).map(|n|row.get(n)).collect::<rusqlite::Result<Vec<_>>>())
                    .unwrap().collect::<rusqlite::Result<Vec<_>>>().unwrap()
            }).collect()
        }
        let original_schema=schema(&conn).unwrap();
        let original_data=legacy_data(&conn);
        drop(conn);
        let failure=migrate_impl(dir.path(),|tx|{
            assert_eq!(validate_header(tx).unwrap(),18);
            assert_eq!(legacy_data(tx),original_data);
            assert_eq!(tx.query_row("SELECT count(*) FROM provisional_launch_cwd_events",[],|r|r.get::<_,i64>(0)).unwrap(),0);
            Err(err("ERR_DB_INCOMPATIBLE","synthetic post-DDL cwd failure"))
        }).unwrap_err();
        assert!(failure.message.contains("post-DDL cwd failure"));
        let rolled=raw_connection(dir.path(),false).unwrap();
        assert_eq!(validate_header(&rolled).unwrap(),17);
        assert_eq!(schema(&rolled).unwrap(),original_schema);
        assert_eq!(legacy_data(&rolled),original_data);
        assert_eq!(revision(&rolled).unwrap(),14);
        drop(rolled);
        let result=upgrade(dir.path()).unwrap();
        assert_eq!(result["global_revision"],15);
        let live=raw_connection(dir.path(),false).unwrap();
        assert_eq!(validate_header(&live).unwrap(),18);
        assert_eq!(legacy_data(&live),original_data);
        assert_eq!(live.query_row("SELECT count(*) FROM provisional_launch_cwd_events",[],|r|r.get::<_,i64>(0)).unwrap(),0);
        let after=schema(&live).unwrap();
        assert!(original_schema.iter().all(|entry|after.contains(entry)));
        drop(live);
        let backups:Vec<_>=fs::read_dir(dir.path().join("backups")).unwrap()
            .map(|entry|entry.unwrap().path().join(DB)).collect();
        assert_eq!(backups.len(),2);
        assert!(backups.contains(&dir.path().join(result["backup"]["backup_relative_path"].as_str().unwrap())));
        for path in backups {
            let backup=Connection::open_with_flags(path,OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
            assert_eq!(validate_header(&backup).unwrap(),17);
            assert_eq!(schema(&backup).unwrap(),original_schema);
            assert_eq!(legacy_data(&backup),original_data);
            assert_eq!(revision(&backup).unwrap(),14);
        }
    }
}

#[cfg(test)]
mod exclusive_component_upgrade_tests {
    use super::*;
    fn rows(c:&Connection)->Vec<(String,Vec<Vec<rusqlite::types::Value>>)>{
        let mut names=c.prepare("SELECT name FROM sqlite_schema WHERE type='table' AND name NOT LIKE 'sqlite_%' ORDER BY name").unwrap();
        let tables=names.query_map([],|r|r.get::<_,String>(0)).unwrap().collect::<rusqlite::Result<Vec<_>>>().unwrap();
        tables.into_iter().map(|name|{
            let mut q=c.prepare(&format!("SELECT * FROM \"{}\"",name.replace('"',"\"\""))).unwrap();
            let n=q.column_count();let rows=q.query_map([],|r|(0..n).map(|i|r.get(i)).collect::<rusqlite::Result<Vec<_>>>()).unwrap().collect::<rusqlite::Result<Vec<_>>>().unwrap();
            (name,rows)
        }).collect()
    }
    #[test]
    #[ignore="requires caller-created independent real v18 copy, never a user original"]
    fn exclusive_v18_real_copy_post_ddl_rollback_preserves_all_old_rows(){
        let dir=PathBuf::from(std::env::var_os("PANDIAN_SCHEMA18_ROLLBACK_COPY").expect("explicit independent copy"));
        let src=raw_connection(&dir,false).unwrap();
        assert_eq!(validate_header(&src).unwrap(),18);verify_integrity(&src).unwrap();
        let expected_schema=schema(&src).unwrap();let before=rows(&src);let previous=revision(&src).unwrap();drop(src);
        assert_eq!(before.len(),63);
        let fault=migrate_impl(&dir,|tx|{
            assert_eq!(validate_header(tx).unwrap(),19);
            let now=rows(tx);assert!(now.iter().any(|(table,rows)|table=="provisional_exclusive_component_events"&&rows.is_empty()));
            for (name,old_rows) in &before{
                if name!="schema_migrations" {assert!(now.contains(&(name.clone(),old_rows.clone())),"old table changed inside DDL: {name}");}
            }
            Err(err("ERR_DB_INCOMPATIBLE","controlled post-DDL v19 rollback qualification"))
        }).unwrap_err();
        assert!(fault.message.contains("controlled post-DDL v19 rollback qualification"));
        let live=raw_connection(&dir,false).unwrap();assert_eq!(validate_header(&live).unwrap(),18);
        assert_eq!(revision(&live).unwrap(),previous);assert_eq!(schema(&live).unwrap(),expected_schema);assert_eq!(rows(&live),before);
        verify_integrity(&live).unwrap();
        let backups:Vec<_>=std::fs::read_dir(dir.join("backups")).unwrap().map(|e|e.unwrap().path()).collect();assert_eq!(backups.len(),1);
        assert!(backups[0].join("verified-backup.json").is_file());
        let backup=Connection::open_with_flags(backups[0].join(DB),rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
        assert_eq!(validate_header(&backup).unwrap(),18);assert_eq!(rows(&backup),before);assert_eq!(schema(&backup).unwrap(),expected_schema);
        eprintln!("real isolated v18 revision {previous}; actual DDL reached 19; controlled fault rolled back all {} tables; verified backup retained at {:?}",before.len(),backups[0]);
    }
}

#[cfg(test)]
mod shared_resource_migration {
    use super::*;
    #[test]
    fn shared_resource_v19_proposal_rollback_backup_confirm(){
        let d=tempfile::tempdir().unwrap();
        let c=Connection::open(d.path().join(DB)).unwrap();
        for ddl in [DDL,DDL2,DDL3,DDL4,DDL5,DDL6,DDL7,DDL8,DDL9,DDL10,DDL11,DDL12,DDL13,DDL14,DDL15,DDL16,DDL17,DDL18,DDL19] {
            c.execute_batch(ddl).unwrap();
        }
        c.execute("INSERT INTO user_overrides VALUES('old-manual','canonical_path','C:/Fixture','never_merge','{}','t')",[]).unwrap();
        let before=schema(&c).unwrap();drop(c);
        let plan=startup_migration_plan(d.path()).unwrap().unwrap();
        assert_eq!((plan.from,plan.to,plan.revision),(19,20,1));
        assert!(!d.path().join("backups").exists());
        let fault=migrate_bound_impl(d.path(),Some(&plan),|tx|{
            assert_eq!(validate_header(tx).unwrap(),20);
            Err(err("ERR_DB_INCOMPATIBLE","controlled v20 post-DDL rollback"))
        }).unwrap_err();
        assert!(fault.message.contains("controlled v20 post-DDL rollback"));
        let old=raw_connection(d.path(),false).unwrap();
        assert_eq!(schema(&old).unwrap(),before);
        assert_eq!((validate_header(&old).unwrap(),revision(&old).unwrap()),(19,1));
        drop(old);
        let result=apply_startup_migration(d.path(),&plan).unwrap();
        assert_eq!(result["global_revision"],2);
        let backups:Vec<_>=std::fs::read_dir(d.path().join("backups")).unwrap().collect();
        assert_eq!(backups.len(),2);
        for entry in backups {
            let path=entry.unwrap().path();
            assert!(path.join("verified-backup.json").is_file());
            let old=Connection::open_with_flags(path.join(DB),rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
            assert_eq!(schema(&old).unwrap(),before);verify_integrity(&old).unwrap();
            assert_eq!(validate_header(&old).unwrap(),19);
            assert_eq!(old.query_row("SELECT count(*) FROM user_overrides",[],|r|r.get::<_,i64>(0)).unwrap(),1);
        }
        let new=raw_connection(d.path(),false).unwrap();
        assert_eq!(validate_header(&new).unwrap(),20);
        assert_eq!(new.query_row("SELECT count(*) FROM user_overrides",[],|r|r.get::<_,i64>(0)).unwrap(),1);
        verify_integrity(&new).unwrap();
    }
}

#[cfg(test)]
mod project_delivery_upgrade_tests{
    use super::*;
    fn every_table(c:&Connection)->Vec<(String,Vec<Vec<rusqlite::types::Value>>)>{
        let mut q=c.prepare("SELECT name FROM sqlite_schema WHERE type='table' AND name NOT LIKE 'sqlite_%' ORDER BY name").unwrap();
        let names=q.query_map([],|r|r.get::<_,String>(0)).unwrap().collect::<rusqlite::Result<Vec<_>>>().unwrap();
        names.into_iter().map(|name|{
            let mut q=c.prepare(&format!("SELECT * FROM \"{}\"",name.replace('"',"\"\""))).unwrap();
            let n=q.column_count();let values=q.query_map([],|r|(0..n).map(|i|r.get(i)).collect::<rusqlite::Result<Vec<_>>>()).unwrap()
                .collect::<rusqlite::Result<Vec<_>>>().unwrap();(name,values)
        }).collect()
    }
    #[test]
    fn project_delivery_v20_startup_migration_cancel_rollback_and_verified_backup(){
        let d=tempfile::tempdir().unwrap();
        let c=Connection::open(d.path().join(DB)).unwrap();
        for sql in [DDL,DDL2,DDL3,DDL4,DDL5,DDL6,DDL7,DDL8,DDL9,DDL10,DDL11,DDL12,DDL13,DDL14,DDL15,DDL16,DDL17,DDL18,DDL19,DDL20]{c.execute_batch(sql).unwrap();}
        c.execute("INSERT INTO user_overrides VALUES('keep','canonical_path','C:/Fixture','never_merge','{}','t')",[]).unwrap();
        let old=every_table(&c);let before=schema(&c).unwrap();drop(c);
        let plan=startup_migration_plan(d.path()).unwrap().unwrap();
        assert_eq!((plan.from,plan.to,plan.revision),(20,21,1));
        assert!(!d.path().join("backups").exists());
        let failure=migrate_bound_impl(d.path(),Some(&plan),|tx|{
            assert_eq!(validate_header(tx).unwrap(),21);
            assert_eq!(tx.query_row("SELECT count(*) FROM provisional_project_delivery_events",[],|r|r.get::<_,i64>(0)).unwrap(),0);
            Err(err("ERR_DB_INCOMPATIBLE","controlled project delivery v21 rollback"))
        }).unwrap_err();
        assert!(failure.message.contains("controlled project delivery v21 rollback"));
        let live=raw_connection(d.path(),false).unwrap();assert_eq!(schema(&live).unwrap(),before);assert_eq!(every_table(&live),old);drop(live);
        let result=apply_startup_migration(d.path(),&plan).unwrap();assert_eq!(result["schema_version"],21);assert_eq!(result["global_revision"],2);
        for entry in std::fs::read_dir(d.path().join("backups")).unwrap(){
            let path=entry.unwrap().path();assert!(path.join("verified-backup.json").is_file());
            let backup=Connection::open_with_flags(path.join(DB),OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
            assert_eq!(validate_header(&backup).unwrap(),20);assert_eq!(schema(&backup).unwrap(),before);assert_eq!(every_table(&backup),old);
        }
        let live=raw_connection(d.path(),false).unwrap();assert_eq!(validate_header(&live).unwrap(),21);
        assert_eq!(live.query_row("SELECT count(*) FROM user_overrides",[],|r|r.get::<_,i64>(0)).unwrap(),1);
    }
    #[test]
    #[ignore="requires independently copied real schema20 catalog, not the original"]
    fn project_delivery_v20_real_copy_rollback_preserves_all_old_tables(){
        let dir=PathBuf::from(std::env::var_os("PANDIAN_SCHEMA20_ROLLBACK_COPY").expect("caller-created independent copy"));
        let src=raw_connection(&dir,false).unwrap();assert_eq!(validate_header(&src).unwrap(),20);verify_integrity(&src).unwrap();
        let before=every_table(&src);assert_eq!(before.len(),65);let old_schema=schema(&src).unwrap();let old_rev=revision(&src).unwrap();drop(src);
        let failure=migrate_impl(&dir,|tx|{
            assert_eq!(validate_header(tx).unwrap(),21);
            let now=every_table(tx);
            assert!(now.iter().any(|(name,rows)|name=="provisional_project_delivery_events"&&rows.is_empty()));
            for (name,old_rows) in &before{if name!="schema_migrations"{assert!(now.contains(&(name.clone(),old_rows.clone())),"old table changed: {name}")}}
            Err(err("ERR_DB_INCOMPATIBLE","controlled real schema21 post-DDL rollback"))
        }).unwrap_err();
        assert!(failure.message.contains("controlled real schema21 post-DDL rollback"));
        let live=raw_connection(&dir,false).unwrap();assert_eq!(validate_header(&live).unwrap(),20);
        assert_eq!(revision(&live).unwrap(),old_rev);assert_eq!(schema(&live).unwrap(),old_schema);assert_eq!(every_table(&live),before);verify_integrity(&live).unwrap();
        let backups:Vec<_>=std::fs::read_dir(dir.join("backups")).unwrap().map(|e|e.unwrap().path()).collect();assert_eq!(backups.len(),1);
        assert!(backups[0].join("verified-backup.json").is_file());
        let backup=Connection::open_with_flags(backups[0].join(DB),OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
        assert_eq!(validate_header(&backup).unwrap(),20);assert_eq!(schema(&backup).unwrap(),old_schema);assert_eq!(every_table(&backup),before);
        eprintln!("actual v20 revision {old_rev}; DDL reached 21; controlled rollback all {} old tables with verified backup",before.len());
    }
}

#[cfg(test)]
mod same_software_upgrade_tests{
    use super::*;
    fn every_table(c:&Connection)->Vec<(String,Vec<Vec<rusqlite::types::Value>>)>{
        let mut q=c.prepare("SELECT name FROM sqlite_schema WHERE type='table' AND name NOT LIKE 'sqlite_%' ORDER BY name").unwrap();
        let names=q.query_map([],|r|r.get::<_,String>(0)).unwrap().collect::<rusqlite::Result<Vec<_>>>().unwrap();
        names.into_iter().map(|name|{
            let mut q=c.prepare(&format!("SELECT * FROM \"{}\"",name.replace('"',"\"\""))).unwrap();
            let n=q.column_count();let values=q.query_map([],|r|(0..n).map(|i|r.get(i)).collect::<rusqlite::Result<Vec<_>>>()).unwrap()
                .collect::<rusqlite::Result<Vec<_>>>().unwrap();(name,values)
        }).collect()
    }
    #[test]
    fn same_software_v21_startup_migration_cancel_rollback_and_verified_backup(){
        let d=tempfile::tempdir().unwrap();
        let c=Connection::open(d.path().join(DB)).unwrap();
        for sql in [DDL,DDL2,DDL3,DDL4,DDL5,DDL6,DDL7,DDL8,DDL9,DDL10,DDL11,DDL12,DDL13,DDL14,DDL15,DDL16,DDL17,DDL18,DDL19,DDL20,DDL21]{c.execute_batch(sql).unwrap();}
        c.execute("INSERT INTO user_overrides VALUES('keep','canonical_path','C:/Fixture','never_merge','{}','t')",[]).unwrap();
        let old=every_table(&c);let before=schema(&c).unwrap();drop(c);
        let plan=startup_migration_plan(d.path()).unwrap().unwrap();
        assert_eq!((plan.from,plan.to,plan.revision),(21,22,1));
        assert!(!d.path().join("backups").exists());
        let failure=migrate_bound_impl(d.path(),Some(&plan),|tx|{
            assert_eq!(validate_header(tx).unwrap(),22);
            assert_eq!(tx.query_row("SELECT count(*) FROM provisional_same_software_merge_events",[],|r|r.get::<_,i64>(0)).unwrap(),0);
            Err(err("ERR_DB_INCOMPATIBLE","controlled same software v22 rollback"))
        }).unwrap_err();
        assert!(failure.message.contains("controlled same software v22 rollback"));
        let live=raw_connection(d.path(),false).unwrap();assert_eq!(schema(&live).unwrap(),before);assert_eq!(every_table(&live),old);drop(live);
        let result=apply_startup_migration(d.path(),&plan).unwrap();assert_eq!(result["schema_version"],22);assert_eq!(result["global_revision"],2);
        for entry in std::fs::read_dir(d.path().join("backups")).unwrap(){
            let path=entry.unwrap().path();assert!(path.join("verified-backup.json").is_file());
            let backup=Connection::open_with_flags(path.join(DB),OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
            assert_eq!(validate_header(&backup).unwrap(),21);assert_eq!(schema(&backup).unwrap(),before);assert_eq!(every_table(&backup),old);
        }
        let live=raw_connection(d.path(),false).unwrap();assert_eq!(validate_header(&live).unwrap(),22);
        assert_eq!(live.query_row("SELECT count(*) FROM user_overrides",[],|r|r.get::<_,i64>(0)).unwrap(),1);
    }
    #[test]
    #[ignore="requires independently copied real schema21 catalog, not the original"]
    fn same_software_v21_real_copy_rollback_preserves_all_old_tables(){
        let dir=PathBuf::from(std::env::var_os("PANDIAN_SCHEMA21_ROLLBACK_COPY").expect("caller-created independent copy"));
        let src=raw_connection(&dir,false).unwrap();assert_eq!(validate_header(&src).unwrap(),21);verify_integrity(&src).unwrap();
        let before=every_table(&src);assert_eq!(before.len(),66);let old_schema=schema(&src).unwrap();let old_rev=revision(&src).unwrap();drop(src);
        let failure=migrate_impl(&dir,|tx|{
            assert_eq!(validate_header(tx).unwrap(),22);
            let now=every_table(tx);
            assert!(now.iter().any(|(name,rows)|name=="provisional_same_software_merge_events"&&rows.is_empty()));
            for (name,old_rows) in &before{if name!="schema_migrations"{assert!(now.contains(&(name.clone(),old_rows.clone())),"old table changed: {name}")}}
            Err(err("ERR_DB_INCOMPATIBLE","controlled real schema22 post-DDL rollback"))
        }).unwrap_err();
        assert!(failure.message.contains("controlled real schema22 post-DDL rollback"));
        let live=raw_connection(&dir,false).unwrap();assert_eq!(validate_header(&live).unwrap(),21);
        assert_eq!(revision(&live).unwrap(),old_rev);assert_eq!(schema(&live).unwrap(),old_schema);assert_eq!(every_table(&live),before);verify_integrity(&live).unwrap();
        let backups:Vec<_>=std::fs::read_dir(dir.join("backups")).unwrap().map(|e|e.unwrap().path()).collect();assert_eq!(backups.len(),1);
        assert!(backups[0].join("verified-backup.json").is_file());
        let backup=Connection::open_with_flags(backups[0].join(DB),OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
        assert_eq!(validate_header(&backup).unwrap(),21);assert_eq!(schema(&backup).unwrap(),old_schema);assert_eq!(every_table(&backup),before);
        eprintln!("actual v21 revision {old_rev}; DDL reached 22; controlled rollback all {} old tables with verified backup",before.len());
    }
}

#[cfg(test)]
mod independent_pin_upgrade_tests{
    use super::*;
    fn every_table(c:&Connection)->Vec<(String,Vec<Vec<rusqlite::types::Value>>)>{
        let mut q=c.prepare("SELECT name FROM sqlite_schema WHERE type='table' AND name NOT LIKE 'sqlite_%' ORDER BY name").unwrap();
        let names=q.query_map([],|r|r.get::<_,String>(0)).unwrap().collect::<rusqlite::Result<Vec<_>>>().unwrap();
        names.into_iter().map(|name|{
            let mut q=c.prepare(&format!("SELECT * FROM \"{}\"",name.replace('"',"\"\""))).unwrap();
            let n=q.column_count();let values=q.query_map([],|r|(0..n).map(|i|r.get(i)).collect::<rusqlite::Result<Vec<_>>>()).unwrap()
                .collect::<rusqlite::Result<Vec<_>>>().unwrap();(name,values)
        }).collect()
    }
    #[test]
    fn independent_pin_v22_startup_migration_cancel_rollback_and_verified_backup(){
        let d=tempfile::tempdir().unwrap();
        let c=Connection::open(d.path().join(DB)).unwrap();
        for sql in [DDL,DDL2,DDL3,DDL4,DDL5,DDL6,DDL7,DDL8,DDL9,DDL10,DDL11,DDL12,DDL13,DDL14,DDL15,DDL16,DDL17,DDL18,DDL19,DDL20,DDL21,DDL22]{c.execute_batch(sql).unwrap();}
        c.execute("INSERT INTO user_overrides VALUES('keep','canonical_path','C:/Fixture','never_merge','{}','t')",[]).unwrap();
        let old=every_table(&c);let before=schema(&c).unwrap();drop(c);
        let plan=startup_migration_plan(d.path()).unwrap().unwrap();
        assert_eq!((plan.from,plan.to,plan.revision),(22,23,1));
        assert!(!d.path().join("backups").exists());
        let failure=migrate_bound_impl(d.path(),Some(&plan),|tx|{
            assert_eq!(validate_header(tx).unwrap(),23);
            assert_eq!(tx.query_row("SELECT count(*) FROM provisional_independent_pin_events",[],|r|r.get::<_,i64>(0)).unwrap(),0);
            Err(err("ERR_DB_INCOMPATIBLE","controlled independent pin v23 rollback"))
        }).unwrap_err();
        assert!(failure.message.contains("controlled independent pin v23 rollback"));
        let live=raw_connection(d.path(),false).unwrap();assert_eq!(schema(&live).unwrap(),before);assert_eq!(every_table(&live),old);drop(live);
        let result=apply_startup_migration(d.path(),&plan).unwrap();assert_eq!(result["schema_version"],23);assert_eq!(result["global_revision"],2);
        for entry in std::fs::read_dir(d.path().join("backups")).unwrap(){
            let path=entry.unwrap().path();assert!(path.join("verified-backup.json").is_file());
            let backup=Connection::open_with_flags(path.join(DB),OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
            assert_eq!(validate_header(&backup).unwrap(),22);assert_eq!(schema(&backup).unwrap(),before);assert_eq!(every_table(&backup),old);
        }
        let live=raw_connection(d.path(),false).unwrap();assert_eq!(validate_header(&live).unwrap(),23);
        assert_eq!(live.query_row("SELECT count(*) FROM user_overrides",[],|r|r.get::<_,i64>(0)).unwrap(),1);
    }
    #[test]
    #[ignore="requires independently copied real schema22 catalog, not the original"]
    fn independent_pin_v22_real_copy_rollback_preserves_all_old_tables(){
        let dir=PathBuf::from(std::env::var_os("PANDIAN_SCHEMA22_ROLLBACK_COPY").expect("caller-created independent copy"));
        let src=raw_connection(&dir,false).unwrap();assert_eq!(validate_header(&src).unwrap(),22);verify_integrity(&src).unwrap();
        let before=every_table(&src);assert_eq!(before.len(),67);let old_schema=schema(&src).unwrap();let old_rev=revision(&src).unwrap();drop(src);
        let failure=migrate_impl(&dir,|tx|{
            assert_eq!(validate_header(tx).unwrap(),23);
            let now=every_table(tx);
            assert!(now.iter().any(|(name,rows)|name=="provisional_independent_pin_events"&&rows.is_empty()));
            for (name,old_rows) in &before{if name!="schema_migrations"{assert!(now.contains(&(name.clone(),old_rows.clone())),"old table changed: {name}")}}
            Err(err("ERR_DB_INCOMPATIBLE","controlled real schema23 post-DDL rollback"))
        }).unwrap_err();
        assert!(failure.message.contains("controlled real schema23 post-DDL rollback"));
        let live=raw_connection(&dir,false).unwrap();assert_eq!(validate_header(&live).unwrap(),22);
        assert_eq!(revision(&live).unwrap(),old_rev);assert_eq!(schema(&live).unwrap(),old_schema);assert_eq!(every_table(&live),before);verify_integrity(&live).unwrap();
        let backups:Vec<_>=std::fs::read_dir(dir.join("backups")).unwrap().map(|e|e.unwrap().path()).collect();assert_eq!(backups.len(),1);
        assert!(backups[0].join("verified-backup.json").is_file());
        let backup=Connection::open_with_flags(backups[0].join(DB),OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
        assert_eq!(validate_header(&backup).unwrap(),22);assert_eq!(schema(&backup).unwrap(),old_schema);assert_eq!(every_table(&backup),before);
        eprintln!("actual v22 revision {old_rev}; DDL reached 23; controlled rollback all {} old tables with verified backup",before.len());
    }
}
