use pandian_scanner::{scan,scan_with_observer,Config};
use serde_json::Value;
use std::{collections::BTreeSet,fs,path::Path,process::Command};
fn w(path:&Path,s:&str){fs::create_dir_all(path.parent().unwrap()).unwrap();fs::write(path,s).unwrap();}
fn read(v:&Value,path:&str)->Option<Value>{v["observations"].as_array().unwrap().iter().find(|x|x["path"]==path).cloned()}
fn cov(v:&Value,path:&str,status:&str)->bool{v["coverage"].as_array().unwrap().iter().any(|x|x["path"]==path&&x["status"]==status)}
fn configured(root:&Path,stage:&Path)->Config{
    Config{root:root.into(),stage:stage.into(),depth:6,exclude:BTreeSet::new(),cancel_file:None}
}

#[test]
fn external_command_reads_deep_selected_root_without_execution() {
    let custody=tempfile::tempdir().unwrap();
    let root=custody.path().join("选定范围");
    let stage=custody.path().join("out");fs::create_dir(&stage).unwrap();
    let mut leaf=root.clone();let component="中文 空格 长度受控";
    for _ in 0..14{leaf.push(component)}
    w(&leaf.join("package.json"),r#"{"scripts":{"start":"never-run","build":"do-not-print"},"dependencies":{"example":"private-url"}}"#);
    w(&leaf.join("main.py"),"from pathlib import Path\nPath('executed').touch()\n");
    w(&leaf.join("README.md"),&format!("项目说明\n{}","用".repeat(4096)));
    w(&leaf.join("prepare-update.exe"),"not a native image");
    w(&root.join("untouched/proof"),"opaque");
    w(&custody.path().join("outside/README.md"),"private unrelated");
    #[cfg(unix)] std::os::unix::fs::symlink(custody.path().join("outside"),root.join("link")).unwrap();
    let out=Command::new(env!("CARGO_BIN_EXE_pandian-scanner")).args(["--root",root.to_str().unwrap(),"--stage",stage.to_str().unwrap(),"--depth","20","--exclude","untouched"]).current_dir(&leaf).output().unwrap();
    assert!(out.status.success(),"{:?}",out);
    let v:Value=serde_json::from_slice(&out.stdout).unwrap();
    let prefix=std::iter::repeat_n(component,14).collect::<Vec<_>>().join("/");
    let find=|f:&str|read(&v,&format!("{prefix}/{f}")).unwrap();
    assert_eq!(find("main.py")["details"]["launcher_role"],"startup_name_hint");
    assert_eq!(find("prepare-update.exe")["details"]["launcher_role"],"maintenance_name_hint");
    assert_eq!(find("package.json")["details"]["script_keys"][1],"start");
    assert_eq!(find("package.json")["details"]["manifest"],"node");
    assert!(find("README.md")["text"].as_str().unwrap().len()<=8192);
    assert_eq!(find("README.md")["details"]["content_truncated"],true);
    assert!(!String::from_utf8_lossy(&out.stdout).contains("do-not-print"));
    assert!(!String::from_utf8_lossy(&out.stdout).contains("private unrelated"));
    assert!(!leaf.join("executed").exists());
    assert!(cov(&v,"untouched","excluded"));
    #[cfg(unix)] assert!(cov(&v,"link","skipped"));
    let staged=Path::new(v["run"]["stage_file"].as_str().unwrap());
    assert!(staged.is_file());
    assert_eq!(serde_json::from_slice::<Value>(&fs::read(staged).unwrap()).unwrap(),v);
}

#[test]
fn real_enumeration_cancel_boundary_and_previous_stage_preserved() {
    let t=tempfile::tempdir().unwrap();
    let root=t.path().join("input");let stage=t.path().join("stage");
    fs::create_dir(&root).unwrap();fs::create_dir(&stage).unwrap();
    for i in 0..15_000{fs::File::create(root.join(format!("{i:05}.txt"))).unwrap();}
    let c=configured(&root,&stage);
    let old=scan(&c,|_|false).unwrap();
    let old_path=old["run"]["stage_file"].as_str().unwrap();
    let bytes=fs::read(old_path).unwrap();
    let cancel_at=500;
    let signal=std::cell::Cell::new(false);
    let observed=scan_with_observer(&c,|_|signal.get(),|count|if count==cancel_at{signal.set(true)}).unwrap();
    let n=observed["run"]["entries_enumerated"].as_u64().unwrap();
    assert!((500..=564).contains(&n),"{n}");
    assert_eq!(observed["run"]["status"],"canceled");
    assert_eq!(observed["observations"].as_array().unwrap().len(),0);
    assert!(cov(&observed,".","canceled"));
    assert_eq!(fs::read(old_path).unwrap(),bytes);
    for d in fs::read_dir(stage).unwrap(){
       assert!(!d.unwrap().path().join("pending.json").exists());
    }
}

#[test]
fn synthetic_git_worktree_requires_in_root_bidirectional_metadata() {
    let t=tempfile::tempdir().unwrap();
    let root=t.path().join("input");let stage=t.path().join("stage");fs::create_dir(&stage).unwrap();
    let main=root.join("clone");let branch=root.join("checkout");
    w(&main.join(".git/HEAD"),"ref: refs/heads/main\n");
    w(&main.join("main.py"),"inert");
    let metadata=main.join(".git/worktrees/checkout");
    w(&metadata.join("HEAD"),"ref: refs/heads/feature\n");
    w(&metadata.join("commondir"),"../..\n");
    w(&metadata.join("gitdir"),&format!("{}\n",branch.join(".git").display()));
    w(&branch.join(".git"),&format!("gitdir: {}\n",metadata.display()));
    w(&root.join("false/.git"),"gitdir: ../clone/.git/worktrees/checkout\n");
    w(&root.join("external/.git"),"gitdir: ../../unapproved/.git/worktrees/checkout\n");
    let v=scan(&configured(&root,&stage),|_|false).unwrap();
    assert_eq!(read(&v,"clone").unwrap()["signals"][0],"git_repo");
    assert_eq!(read(&v,"checkout").unwrap()["references"][0]["target"],"clone");
    assert_eq!(read(&v,"checkout").unwrap()["details"]["git"]["dirty"],"unknown");
    assert!(read(&v,"false").unwrap().get("references").is_none());
    assert!(read(&v,"external").unwrap().get("references").is_none());
    let mut c=configured(&root,&stage);
    c.exclude.insert("clone/.git".into());
    let v=scan(&c,|_|false).unwrap();
    assert!(read(&v,"clone").unwrap().get("signals").is_none());
    assert!(read(&v,"checkout").unwrap().get("references").is_none());
}

#[test]
fn explicit_depth_and_offline_and_stage_boundaries() {
    let t=tempfile::tempdir().unwrap();
    let root=t.path().join("input");let stage=t.path().join("stage");fs::create_dir(&stage).unwrap();
    w(&root.join("deep/.env"),"not a selected metadata file");
    let mut c=configured(&root,&stage);
    c.depth=0;
    let v=scan(&c,|_|false).unwrap();
    assert!(cov(&v,"deep","depth_limited"));
    assert!(read(&v,"deep/.env").is_none());
    c.stage=root.join("deep");
    assert!(scan(&c,|_|false).is_err());
    c.stage=stage;c.root=t.path().join("nonexistent");
    let v=scan(&c,|_|false).unwrap();
    assert_eq!(v["run"]["status"],"offline");
    assert!(v["observations"].as_array().unwrap().is_empty());
    assert!(!c.root.exists());
}

#[test]
fn only_confirmed_scoped_interpreter_gives_local_runtime_signal(){
    let t=tempfile::tempdir().unwrap();
    let root=t.path().join("input");let stage=t.path().join("stage");fs::create_dir(&stage).unwrap();
    w(&root.join("start.cmd"),"python main.py some-discarded-secret
");
    w(&root.join("run_local.cmd"),"\"%~dp0runtime\\python.exe\" main.py another-discarded-secret
");
    w(&root.join("run_other.cmd"),"\"%~dp0nothing\\python.exe\" main.py
");
    w(&root.join("runtime/python.exe"),"inert");
    let v=scan(&configured(&root,&stage),|_|false).unwrap();
    assert_eq!(read(&v,"start.cmd").unwrap()["details"]["entry_mode"],"bare_interpreter");
    assert_eq!(read(&v,"run_local.cmd").unwrap()["signals"][0],"invokes_local_runtime");
    assert_eq!(read(&v,"run_other.cmd").unwrap()["details"]["entry_mode"],"local_interpreter_unverified");
    assert!(!v.to_string().contains("discarded-secret"));
    assert!(v["observations"][0]["identity"]["volume_id"].is_string());
}

#[test]
fn resources_workspaces_and_static_sublibraries_require_literal_observed_targets() {
    let t=tempfile::tempdir().unwrap();
    let root=t.path().join("input");let stage=t.path().join("stage");fs::create_dir(&stage).unwrap();
    w(&root.join("tool/settings.json"),r#"{"model":"../model/share.gguf","environment":"../absent"}"#);
    w(&root.join("model/share.gguf"),"data");
    w(&root.join("go/go.work"),"use (\n ./actual\n ./missing\n)\n");
    w(&root.join("go/actual/go.mod"),"module app");
    w(&root.join("dotnet/project.sln"),"Project(\"{type}\") = \"Core\", \"Core\\Core.csproj\", \"{id}\"\n");
    w(&root.join("dotnet/Core/Core.csproj"),"<Project />");
    w(&root.join("cpp/CMakeLists.txt"),"add_subdirectory(lib)\nadd_subdirectory(unused)\nadd_executable(App main.cpp)\ntarget_link_libraries(App PRIVATE Lib)\n");
    w(&root.join("cpp/lib/CMakeLists.txt"),"add_library(Lib STATIC data.cpp)\n");
    w(&root.join("cpp/unused/CMakeLists.txt"),"add_library(Other STATIC data.cpp)\n");
    // The declared source files must actually exist in the observed scope.
    w(&root.join("cpp/main.cpp"),"int main() {return 0;}");
    w(&root.join("cpp/lib/data.cpp"),"// inert source");
    w(&root.join("cpp/unused/data.cpp"),"// inert source");
    let v=scan(&configured(&root,&stage),|_|false).unwrap();
    assert_eq!(read(&v,"tool").unwrap()["references"],serde_json::json!([{"target":"model/share.gguf","relation":"uses_resource"}]));
    assert_eq!(read(&v,"go/actual").unwrap()["references"][0]["relation"],"workspace_member");
    assert_eq!(read(&v,"dotnet/Core").unwrap()["references"][0]["target"],"dotnet");
    assert_eq!(read(&v,"cpp/lib").unwrap()["references"][0]["target"],"cpp");
    assert!(read(&v,"cpp/unused").unwrap().get("references").is_none());
    assert!(read(&v,"absent").is_none());
}
