use pandian_recognize_m1_dev::{recognize, Input, Output, Rules};
use serde_json::{json,Value};

fn o(path:&str,kind:&str,signals:&[&str])->Value{json!({"path":path,"kind":kind,"signals":signals})}
fn d(path:&str,signals:&[&str])->Value{o(path,"directory",signals)}
fn f(path:&str,signals:&[&str])->Value{o(path,"file",signals)}
fn run(observations:Vec<Value>,decisions:Vec<Value>,pack:Option<Value>)->Output{
    let input:Input=serde_json::from_value(json!({"schema_version":"1.0","observations":observations,"manual_decisions":decisions})).unwrap();
    let pack=pack.map(|p|serde_json::to_vec(&p).unwrap());
    recognize(&input,&Rules::compile(pack.as_deref()).unwrap()).unwrap()
}
fn pack(conf:Value)->Value{
    json!({"schema_version":"1.0","min_app_version":"0.1.0","pack_id":"demo","version":"1.0","rules":[
        {"id":"test.declarative","priority_tier":"personal","target_kind":"app","target_delivery":"unknown","primary_purpose":"application","confidence":0.91,"when":conf}
    ]})
}
#[test]
fn relative_unicode_inputs_and_provenance(){
    let out=run(vec![d(".", &[]),d("某个 长目录",&[]),d("某个 长目录/例 项目",&[]),f("某个 长目录/例 项目/package.json",&[]),f("某个 长目录/例 项目/server.js",&[])],vec![],None);
    assert_eq!(out.candidates.len(),1);
    let c=&out.candidates[0];assert_eq!((&*c.kind,&*c.delivery_form,c.tier),("project","unknown","auto_recommended"));
    assert_eq!(c.evidence[0].rule,"project.manifest-and-entry");
}
#[test]
fn suite_requires_both_shared_declarations_and_children(){
    for enabled in [false,true]{
        let sigs=if enabled{vec!["suite_distribution","suite_launcher"]}else{vec!["suite_launcher"]};
        let mut rows=vec![d(".", &sigs),d("models",&["model_resource"])];
        if enabled {
          let mut read=f("README.md",&[]);
          read["identity"]=json!({"file_id":"read","volume_id":"v"});
          read["details"]=json!({"content_truncated":false});
          read["text"]=json!("One integrated suite distributed together by Publisher; use the shared main.cmd to choose one of four tools.");
          let mut main=f("main.cmd",&[]);main["identity"]=json!({"file_id":"main","volume_id":"v"});rows.extend([read,main]);
        }
        for child in ["one","two","three","four"]{
            let mut childrow=d(child,&["service_entry"]);childrow["references"]=json!([{"target":"models","relation":"uses_resource"}]);rows.push(childrow);
            rows.push(f(&format!("{child}/pyproject.toml"),&[]));
        }
        let out=run(rows,vec![],None);
        assert_eq!(out.candidates.iter().filter(|c|c.owner.is_none()).count(),if enabled{1}else{4});
        assert_eq!(out.relations.iter().filter(|r|r.kind=="parent_child").count(),if enabled{4}else{0});
        assert_eq!(out.relations.iter().filter(|r|r.kind=="uses_resource").count(),4);
    }
}
#[test]
fn cache_and_same_name_real_project_do_not_hide_the_real_one(){
    let out=run(vec![d(".", &[]),d("npm",&[]),d("npm/_npx",&[]),d("npm/_npx/same",&["service_entry"]),
        f("npm/_npx/same/package.json",&[]),d("same",&["service_entry"]),f("same/package.json",&[])],vec![],None);
    assert_eq!(out.candidates.iter().map(|c|c.path.as_str()).collect::<Vec<_>>(),vec!["same"]);
    assert_eq!(out.exclusions[0].reason,"npm_temporary_execution_directory");
}
#[test]
fn explicit_component_does_not_delete_independent_same_name(){
    let mut rows=vec![d(".", &[]),f("helper.exe",&["independent_cli"])];
    for p in ["one","two"]{
        rows.extend([d(p,&["installed"]),f(&format!("{p}/main.exe"),&[]),f(&format!("{p}/uninstall.exe"),&[])]);
        let mut member=f(&format!("{p}/helper.exe"),&[]);
        member["references"]=json!([{"target":p,"relation":"bundled_component"}]);rows.push(member);
    }
    let out=run(rows,vec![],None);
    assert_eq!(out.candidates.len(),3);assert_eq!(out.relations.len(),2);
    assert_eq!(out.candidates[1].entries.iter().map(|e|e.role).collect::<Vec<_>>(),vec!["primary","maintenance"]);
}
#[test]
fn same_manual_path_replacement_must_review(){
    let decision=json!({"path":"script.sh","kind":"script","identity":{"file_id":"1","volume_id":"A"}});
    for id in ["1","2"]{
        let mut child=f("script.sh",&[]);child["identity"]=json!({"file_id":id,"volume_id":"A"});
        let out=run(vec![d(".",&[]),child],vec![decision.clone()],None);
        assert_eq!(out.candidates[0].tier,if id=="1"{"auto_recommended"}else{"pending_review"});
    }
}
#[test]
fn conflict_abstains_and_not_alone_never_claims(){
    let out=run(vec![d(".",&["installed","portable_official"])],vec![],None);
    assert_eq!((out.candidates[0].tier,out.candidates[0].reason,&*out.candidates[0].kind),("pending_review","rule_conflict","unknown"));
    let out=run(vec![d(".",&[]),f("open.exe",&[])],vec![],Some(pack(json!({"not":{"file_exists_any":["random.txt"]}}))));
    assert!(out.candidates.is_empty());
    let out=run(vec![d(".",&[]),f("open.exe",&[])],vec![],Some(pack(json!({"file_matches_glob":["*.exe"]}))));
    assert!(out.candidates[0].entries[0].requires_review);
    assert_eq!(out.candidates[0].evidence[0].source,"pack");
}
#[test]
fn ties_do_not_depend_on_row_order_and_incomplete_archive_stays_protected(){
    let rows=vec![d(".",&[]),d("left",&["git_repo","service_entry"]),d("right",&["git_repo","service_entry"]),
        f("left/main.py",&[]),f("right/main.py",&[]),f("item.7z",&["archive_partial"])];
    let out=run(rows.clone(),vec![],None);
    let reversed=run(rows.into_iter().rev().collect(),vec![],None);
    let c=out.candidates.iter().find(|c|c.path=="item.7z").unwrap();
    assert_eq!(c.archive_state,Some("partial_missing"));assert!(c.protected);
    assert!(out.relations.is_empty());
    assert_eq!(serde_json::to_value(out).unwrap(),serde_json::to_value(reversed).unwrap());
}
#[test]
fn rule_schema_and_local_bounds_are_checked(){
    assert!(Rules::compile(Some(&serde_json::to_vec(&pack(json!({"file_exists_any":["../outside"]}))).unwrap())).is_err());
    assert!(Rules::compile(Some(&serde_json::to_vec(&pack(json!({"future_operator":true}))).unwrap())).is_err());
    let checked=Input{schema_version:"1.0".into(),observations:vec![],manual_decisions:vec![]};
    assert!(recognize(&checked,&Rules::compile(None).unwrap()).is_ok());
}

fn text_file(path:&str,text:&str)->Value{
    let mut item=f(path,&[]);item["text"]=json!(text);item
}
#[test]
fn source_and_course_declarations_require_corroborating_context(){
    let out=run(vec![d(".",&[]),d("repack",&[]),
        text_file("repack/README.md","Third-party repack by Test Maintainer. Run start.cmd."),
        f("repack/start.cmd",&[]),d("unproven",&[]),
        text_file("unproven/README.md","Discussion only: Third-party repack. Run start.cmd."),
        f("unproven/run.exe",&[]),f("unproven/start.cmd",&[]),
        d("class",&[]),text_file("class/README.md","Course syllabus; chapters and assignments."),
        d("class/one",&[]),d("class/two",&[]),
        text_file("class/one/exercise.md","Chapter exercise: do it."),
        text_file("class/two/exercise.md","Chapter exercise: try again."),
        d("class/separate",&["git_repo"]),f("class/separate/server.js",&[]),
        f("class/separate/package.json",&[])],vec![],None);
    let find=|p|out.candidates.iter().find(|c|c.path==p).unwrap();
    assert_eq!(find("repack").delivery_form,"repack");
    assert_eq!(find("repack").declared_evidence[0].path,"repack/README.md");
    assert_eq!(find("unproven").tier,"pending_review");
    assert_eq!(find("unproven").delivery_form,"unknown");
    assert_eq!(find("class").kind,"learning_collection");
    assert_eq!(find("class/separate").kind,"project");
    assert_eq!(out.relations.iter().filter(|r|r.kind=="course_chapter").count(),2);
}

#[test]
fn git_worktree_and_workspace_members_need_evidence_not_nesting() {
    let mut worktree=d("work",&["git_repo","service_entry"]);
    worktree["references"]=json!([{"target":"repo","relation":"worktree_of"}]);
    worktree["details"]=json!({"git":{"kind":"in_root_worktree_metadata","branch":"from-head","dirty":false}});
    let mut repo=d("repo",&["git_repo","service_entry"]);
    repo["details"]=json!({"git":{"kind":"local_repository_metadata","branch":"main"}});
    let mut member=d("suite/declared",&["service_entry"]);
    member["references"]=json!([{"target":"suite","relation":"workspace_member"}]);
    let out=run(vec![d(".",&[]),repo,worktree,f("repo/Cargo.toml",&[]),f("work/Cargo.toml",&[]),
                      d("suite",&["go_workspace"]),member,f("suite/declared/go.mod",&[]),
                      d("suite/unrelated",&["service_entry"]),f("suite/unrelated/go.mod",&[])],vec![],None);
    assert_eq!(out.deployments[0].branch.as_deref(),Some("main"));
    assert!(out.deployments[0].independent);
    assert_eq!(serde_json::to_value(out.deployments[1].dirty).unwrap(),"unknown");
    assert!(!out.deployments[1].independent);
    assert_eq!(out.candidates.iter().find(|c|c.path=="suite/declared").unwrap().owner.as_deref(),Some("suite"));
    assert!(out.candidates.iter().find(|c|c.path=="suite/unrelated").unwrap().owner.is_none());
}
#[test]
fn different_install_versions_group_only_with_exact_dual_source() {
    let mut obs=vec![d(".",&[])];
    for (path,vendor,v,pe_vendor) in [
        ("one","Maker A","1.0","Maker A"),
        ("two","Maker A","2.0","Maker A"),
        ("three","Maker B","1.0","Maker B"),
        ("uncorroborated","Maker A","3.0","Other"),
    ]{
        let mut dir=d(path,&["installed"]);
        dir["product"]=json!({"name":"Fixture product","publisher":vendor,"version":v,"origin":"registry"});
        let mut exe=f(&format!("{path}/main.exe"),&[]);
        exe["product"]=json!({"name":"Fixture product","publisher":pe_vendor,"version":v,"origin":"pe"});
        obs.extend([dir,exe]);
    }
    let out=run(obs,vec![],None);
    assert_eq!(out.candidates.len(),4);
    assert_eq!(out.candidates.iter().filter(|c|c.owner.is_none()).count(),3);
    assert_eq!(out.deployment_groups[0].paths,vec!["one","two"]);
    assert_eq!(out.deployment_groups[1].paths,vec!["three"]);
}
#[test]
fn resource_aliases_need_same_volume_and_file_identity_and_size() {
    let mut rows=vec![d(".",&[])];
    for (path,vol,id) in [
        ("one.safetensors","volume-01","file-A"),
        ("linked.safetensors","volume-01","file-A"),
        ("copy.safetensors","volume-01","file-B"),
        ("different-volume.safetensors","volume-02","file-A")
    ]{
        let mut row=f(path,&[]);
        row["details"]=json!({"resource_name_only":"model","bytes":9});
        row["identity"]=json!({"volume_id":vol,"file_id":id});
        rows.push(row);
    }
    let out=run(rows,vec![],None);
    assert_eq!(out.resources.len(),4);
    let groups=&out.resource_identities;
    assert_eq!(groups.len(),1);assert!(groups[0].count_once);assert_eq!(groups[0].physical_bytes,9);
    assert_eq!(groups[0].aliases,vec!["linked.safetensors","one.safetensors"]);
}

#[test]
fn git_dirty_boolean_needs_matching_static_proof_not_merely_claim_or_head() {
    for (value,basis,wanted) in [
        (json!(false),json!("observed_tracked_files_match_index_and_head"),json!(false)),
        (json!(true),json!("tracked_blob_bytes_differ"),json!(true)),
        (json!(true),json!("head_tree_and_validated_index_differ"),json!(true)),
        (json!(true),json!("tracked_executable_mode_differs"),json!(true)),
        (json!(false),json!("future_basis"),json!("unknown")),
        (json!(false),json!("tracked_blob_bytes_differ"),json!("unknown")),
        (json!(true),json!("observed_tracked_files_match_index_and_head"),json!("unknown")),
        (json!("false"),json!("observed_tracked_files_match_index_and_head"),json!("unknown")),
        (json!(true),json!(42),json!("unknown")),
        (json!(true),json!(null),json!("unknown")),
    ] {
        let mut repo=d(".",&["git_repo","service_entry"]);
        repo["details"]=json!({"git":{"kind":"local_repository_metadata","branch":"main","dirty":value,"status_basis":basis}});
        let out=run(vec![repo,f("Cargo.toml",&[])],vec![],None);
        assert_eq!(serde_json::to_value(out.deployments[0].dirty).unwrap(),wanted);
    }
}
#[test]
fn suite_declaration_document_budget_matches_formal_layer(){
 for count in [16usize,17]{
  let mut rows=vec![d(".",&[])];
  for i in 0..count{
   let mut doc=f(&format!("README-{i}.md"),&[]);
   doc["identity"]=json!({"file_id":format!("doc-{i}"),"volume_id":"v"});
   doc["details"]=json!({"content_truncated":false});
   doc["text"]=json!(if i==0{"Suite distributed together; use the shared main.cmd to choose one of two tools."}else{"Neutral documentation."});
   rows.push(doc);
  }
  let mut main=f("main.cmd",&[]);main["identity"]=json!({"file_id":"launcher","volume_id":"v"});rows.push(main);
  for child in ["one","two"]{rows.push(d(child,&["service_entry"]));rows.push(f(&format!("{child}/pyproject.toml"),&[]));}
  let result=run(rows,vec![],None);
  assert_eq!(result.relations.iter().filter(|r|r.kind=="parent_child").count(),if count==16{2}else{0});
 }
}
