use pandian_discovery_panel_read::query;
use pandian_native_catalog_bridge::{init_combined,ingest_combined,Scope};
use rusqlite::Connection;
use serde_json::{json,Value};
use std::{collections::BTreeSet,io::Write,process::{Command,Stdio}};

const COUNT:usize=57;
const ROOT:&str="root-one";
const SAFE_URI:&str="pandian-local-anonymous://cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc";
const RULE:&str="ffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff";
fn setup(c:&mut Connection){init_combined(c).unwrap();}
fn revision(c:&Connection)->i64{c.query_row("SELECT global_revision FROM catalog_meta WHERE id=1",[],|r|r.get(0)).unwrap()}
fn conf()->Scope<'static>{Scope{root_id:ROOT,canonical_root:SAFE_URI,volume_id:"fixture-volume",
    depth:7,resource_tier:"balanced",rule_hash:RULE}}
fn add(c:&mut Connection,session:&str,mode:&str){
    let ident=|i:&str|json!({"volume_id":"fixture-volume","file_id":i});
    let mut observations=vec![json!({"path":".","kind":"directory","identity":ident("root-id")})];
    let mut proposed=vec![];
    for i in 0..COUNT{
        let p=format!("PLANTED-PRIVATE-ITEM-{i:03}");let ep=format!("{p}/PLANTED-ARG.exe");
        observations.push(json!({"path":p,"kind":"directory","identity":ident(&format!("dir-{i:03}"))}));
        observations.push(json!({"path":ep,"kind":"file","identity":ident(&format!("file-{i:03}"))}));
        let mut item=json!({"path":p,"kind":if i%4==0{"project"}else{"app"},"primary_purpose":"application",
            "delivery_form":"installed","confidence":if i<5{0.60}else{0.95},
            "tier":if i<5{"pending_review"}else{"auto_recommended"},"evidence":[{"rule":"installed.evidence","source":"builtin"}],
            "identity":ident(&format!("dir-{i:03}")),"entries":[{"path":ep,"role":"primary","requires_review":true}]});
        if i==1{item["owner"]=json!("PLANTED-PRIVATE-ITEM-000");}
        proposed.push(item);
    }
    let coverage=match mode{
        "offline"=>vec![json!({"path":".","status":"offline","reason":"volume_not_available"})],
        "partial"=>vec![json!({"path":".","status":"completed","reason":"enumerated"}),
            json!({"path":"NOT-SCANNED", "status":"partial","reason":"access_denied"})],
        _=>vec![json!({"path":".","status":"completed","reason":"enumerated"})]
    };
    let scan=json!({"schema_version":"1.0","run":{"status":if mode=="offline"{"offline"}else{"completed"}},
        "coverage":coverage,"observations":observations});
    let result=json!({"schema_version":"1.0","candidates":proposed,"relations":[],"exclusions":[],"resources":[],
        "deployments":[],"deployment_groups":[],"resource_identities":[]});
    let rev=revision(c);
    ingest_combined(c,conf(),session,&scan,&result,rev).unwrap();
}
fn call(c:&Connection,method:&str,p:Value)->Value{query(c,json!({"method":method,"params":p})).unwrap()["data"].clone()}
fn ids(v:&Value)->BTreeSet<String>{v["items"].as_array().unwrap().iter().map(|x|x["id"].as_str().unwrap().to_owned()).collect()}

#[test]
fn real_rows_paged_and_select_all_has_revision_and_no_writes(){
    let mut c=Connection::open_in_memory().unwrap();setup(&mut c);add(&mut c,"complete-1","complete");
    let baseline=revision(&c);
    let all=call(&c,"discovery.list",json!({"session_id":"complete-1","page_size":100,"expected_revision":baseline}));
    assert_eq!(all["total_matches"],COUNT);
    assert_eq!(all["summary"]["child"],1);
    assert_eq!(all["summary"]["independent_candidate"],56);
    assert_eq!(all["summary"]["pending_review"],5);
    assert_eq!(all["items"][0]["tier"],"pending_review");
    assert!(!all.to_string().contains("PLANTED"));
    let child=all["items"].as_array().unwrap().iter().find(|x|x["membership"]=="child").unwrap();
    assert_eq!(child["membership_basis"],"rule_inferred_not_physical_ownership");
    assert_eq!(child["entries"][0]["source_kind"],"not_recorded_per_entry");
    assert!(all["items"].as_array().unwrap().iter().any(|x|x["location_ref"]==child["parent_location_ref"]));
    assert_eq!(child["candidate_evidence"][0]["rule_code"],"installed.evidence");
    let first=call(&c,"discovery.list",json!({"session_id":"complete-1","page":1,"page_size":20}));
    let second=call(&c,"discovery.list",json!({"session_id":"complete-1","page":2,"page_size":20}));
    let third=call(&c,"discovery.list",json!({"session_id":"complete-1","page":3,"page_size":20}));
    assert_eq!(ids(&first).len(),20);assert_eq!(ids(&second).len(),20);assert_eq!(ids(&third).len(),17);
    assert!(ids(&first).is_disjoint(&ids(&second))&&ids(&second).is_disjoint(&ids(&third)));
    assert_eq!(ids(&first).union(&ids(&second)).cloned().collect::<BTreeSet<_>>().union(&ids(&third)).cloned().collect::<BTreeSet<_>>(),ids(&all));
    let target=third["items"][0]["id"].as_str().unwrap().to_owned();
    let exclude=first["items"][0]["id"].as_str().unwrap().to_owned();
    c.execute("UPDATE discovery_candidates SET review_state='accepted' WHERE id=?1",[&target]).unwrap();
    let before=c.total_changes();let req=json!({"session_id":"complete-1","expected_revision":baseline,"exclude_ids":[exclude]});
    let one=call(&c,"discovery.selection_preview",req.clone());
    let two=call(&c,"discovery.selection_preview",req);
    assert_eq!(one["selected_count"],55);
    assert_eq!(one["non_reviewable_not_selected"],1);
    assert_eq!(one["excluded_matching_reviewable"],1);
    assert_eq!(one["sample"].as_array().unwrap().len(),25);
    assert_eq!(one["digest"],two["digest"]);
    assert_eq!(one["changed_rows"],0);assert_eq!(one["can_apply"],false);
    assert_eq!(c.total_changes(),before);assert_eq!(revision(&c),baseline);
    let filtered=call(&c,"discovery.list",json!({"session_id":"complete-1","filter":{"tier":"pending_review","role":"primary","kind":"app"}}));
    assert_eq!(filtered["total_matches"],3);
    c.execute("UPDATE catalog_meta SET global_revision=global_revision+1 WHERE id=1",[]).unwrap();
    assert_eq!(query(&c,json!({"method":"discovery.selection_preview","params":{"session_id":"complete-1","expected_revision":baseline}})).unwrap_err().code,"ERR_STALE_REVISION");
    assert_eq!(query(&c,json!({"method":"discovery.apply","params":{}})).unwrap_err().code,"ERR_METHOD_NOT_ALLOWED");
}
#[test]
fn partial_offline_and_historical_sessions_never_substitute_prior_observations(){
    let mut c=Connection::open_in_memory().unwrap();setup(&mut c);add(&mut c,"complete-1","complete");
    add(&mut c,"partial","partial");add(&mut c,"offline","offline");
    for (session,status) in [("partial","partly_observed"),("offline","offline")]{
        let v=call(&c,"discovery.overview",json!({"session_id":session,"root_id":ROOT}));
        let item=&v["selected_session"];
        assert_eq!(item["coverage"]["interpretation"],status);
        assert_eq!(item["baseline_advanced"],false);
        assert_eq!(item["staged_count"],0);
        assert_eq!(item["retained_baselines_not_mixed_into_current"][0]["session_id"],"complete-1");
        assert_eq!(item["coverage"]["file_count"],Value::Null);
        assert!(item["coverage"]["segments_not_fully_covered"].as_i64().unwrap()>=1);
        let list=call(&c,"discovery.list",json!({"session_id":session}));
        assert_eq!(list["total_matches"],0);
        assert!(list["items"].as_array().unwrap().is_empty());
    }
    add(&mut c,"complete-2","complete");
    let old=call(&c,"discovery.list",json!({"session_id":"complete-1","page_size":100}));
    assert_eq!(old["summary"]["unknown"],COUNT);
    assert_eq!(old["summary"].get("child"),None);
    let current=call(&c,"discovery.list",json!({"session_id":"complete-2","filter":{"relationship":"child"}}));
    assert_eq!(current["total_matches"],1);
}
#[test]
fn cli_readonly_snapshot_contract_and_no_wal_creation(){
    let dir=tempfile::tempdir().unwrap();let p=dir.path().join("catalog.sqlite3");
    let mut c=Connection::open(&p).unwrap();setup(&mut c);add(&mut c,"single","complete");drop(c);
    let old=std::fs::read(&p).unwrap();
    let request=json!({"method":"discovery.list","params":{"session_id":"single","page":2,"page_size":20}}).to_string();
    let cli=|db:&std::path::Path|{
        let mut proc=Command::new(env!("CARGO_BIN_EXE_pandian-discovery-panel-read")).arg("--db").arg(db)
            .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
        proc.stdin.take().unwrap().write_all(request.as_bytes()).unwrap();
        let out=proc.wait_with_output().unwrap();
        assert!(out.stderr.is_empty());
        (out.status.success(),serde_json::from_slice::<Value>(&out.stdout).unwrap())
    };
    let (ok,v)=cli(&p);
    assert!(ok,"{v}");
    assert_eq!(v["data"]["items"].as_array().unwrap().len(),20);
    assert_eq!(std::fs::read(&p).unwrap(),old);
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(),1);
    let suspicious=p.with_file_name("catalog.sqlite3-wal");std::fs::write(&suspicious,b"not a live source").unwrap();
    let (ok,v)=cli(&p);assert!(!ok);assert_eq!(v["error"]["code"],"ERR_SNAPSHOT_MUST_BE_CLOSED");
    assert_eq!(std::fs::read(&p).unwrap(),old);
}

#[test]fn relationship_reader_is_explicitly_local_scoped_paged_and_read_only(){
 let mut c=Connection::open_in_memory().unwrap();setup(&mut c);add(&mut c,"test-rel","complete");
 let request=|params:Value|json!({"method":"discovery.relations","params":params});
 let call=|p:Value|query(&c,request(p)).unwrap()["data"].clone();
 let p=json!({"root_id":ROOT,"session_id":"test-rel"});
 assert_eq!(call(p.clone())["state"],"not_recorded");
 let edges=(0..120).map(|k|json!({"from":format!("directory-{k}/PLANTED-PRIVATE-FILE"),"to":"sub/PLANTED-SECRET-RESOURCE","kind":"uses_resource","from_identity":{"file_id":format!("e{k}"),"volume_id":"fixture-volume"},"to_identity":{"file_id":"f0","volume_id":"fixture-volume"}})).collect::<Vec<_>>();
 let val=json!({"version":1,"producer":"same_scan_observed","state":"complete","total_recognized":120,"withheld":0,"edges":edges});
 c.execute("UPDATE scan_sessions SET summary_json=json_set(summary_json,'$.relation_evidence_v1',json(?)) WHERE id='test-rel'",[val.to_string()]).unwrap();
 let mut pg=p.clone();pg["page_size"]=json!(10);pg["include_local_labels"]=json!(true);
 let first=call(pg.clone());assert_eq!(first["total_matches"],120);assert_eq!(first["items"].as_array().unwrap().len(),10);assert_eq!(first["can_act"],false);
 // The fixture uses a redacted root, so even an opted-in local UI cannot disclose its names.
 assert!(!first.to_string().contains("PLANTED"));assert!(!first.to_string().contains("fixture-volume"));
 pg["location_ref"]=first["items"][0]["to_ref"].clone();pg["page"]=json!(12);
 let last=call(pg.clone());assert_eq!(last["total_matches"],120);assert_ne!(last["items"][0]["from_ref"],first["items"][0]["from_ref"]);
 pg["location_ref"]=first["items"][0]["from_ref"].clone();pg["page"]=json!(1);assert_eq!(call(pg.clone())["total_matches"],1);
 let mut wrong=p.clone();wrong["root_id"]=json!("root-bad");assert!(query(&c,request(wrong)).is_err());
 let invalid=json!({"root_id":ROOT,"session_id":"test-rel","location_ref":"../out"});assert!(query(&c,request(invalid)).is_err());
 let a=revision(&c);let normal=query(&c,json!({"method":"discovery.overview","params":{"session_id":"test-rel","root_id":ROOT}})).unwrap();assert_eq!(normal["data"]["selected_session"]["id"],"test-rel");assert_eq!(a,revision(&c));
}
