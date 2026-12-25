use pandian_native_catalog_bridge::*;use serde_json::{json,Value};use rusqlite::Connection;
const H:&str="0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
fn scope()->Scope<'static>{Scope{root_id:"R",canonical_root:"X:/Synthetic",volume_id:"v-test",depth:3,resource_tier:"balanced",rule_hash:H}}
fn document()->Value{json!({"candidates":[{"path":"tool","kind":"app","delivery_form":"installed","primary_purpose":"application","confidence":0.9,"tier":"auto_recommended","identity":{"file_id":"a","volume_id":"v-test"},"evidence":[{"rule":"installed.observed","source":"builtin","private":"SENTINEL"}],"entries":[{"path":"tool/normal.exe","role":"primary","arguments":"SENTINEL"}]}]})}
fn coverage()->Vec<Value>{vec![json!({"path":".","status":"completed","reason":"directory_finished"})]}
fn count(c:&Connection,table:&str)->i64{c.query_row(&format!("select count(*) from {table}"),[],|r|r.get(0)).unwrap()}
#[test]fn no_live_asset_and_new_filename_identity_conflicts(){let mut c=synthetic_memory_catalog().unwrap();let mut v=document();
 let x=publish(&mut c,scope(),"s01","completed",&coverage(),&v,1).unwrap();assert_eq!(x["published_candidates"],1);
 assert_eq!(page(&c,"s01",0,20).unwrap()["items"][0]["entry_count"],1);assert_eq!(count(&c,"assets"),0);assert_eq!(count(&c,"deployments"),0);
 let raw:String=c.query_row("SELECT proposed_asset_json||evidence_json FROM discovery_candidates",[],|r|r.get(0)).unwrap();assert!(!raw.contains("SENTINEL"));
 v["candidates"][0]["identity"]["file_id"]=json!("b");publish(&mut c,scope(),"s02","completed",&coverage(),&v,2).unwrap();
 assert_eq!(page(&c,"s02",0,100).unwrap()["items"][0]["change_type"],"conflict");assert_eq!(page(&c,"s02",0,100).unwrap()["items"][0]["tier"],"pending_review");
}
#[test]fn partial_and_cancel_baseline_isolation(){let mut c=synthetic_memory_catalog().unwrap();let v=document();publish(&mut c,scope(),"first","completed",&coverage(),&v,1).unwrap();
 let x=publish(&mut c,scope(),"cut","canceled",&[json!({"path":".","status":"canceled","reason":"user_stop"})],&v,2).unwrap();
 assert_eq!(x["baseline_advanced"],false);let mut cv=coverage();cv.push(json!({"path":"a","status":"failed","reason":"permission_denied"}));
 assert_eq!(publish(&mut c,scope(),"partial","completed",&cv,&v,3).unwrap()["published_candidates"],0);
 assert_eq!(c.query_row("SELECT last_baseline_scan_id FROM scan_roots",[],|r|r.get::<_,String>(0)).unwrap(),"first");
 assert_eq!(count(&c,"scan_sessions"),3);assert_eq!(count(&c,"discovery_candidates"),1);assert_eq!(count(&c,"scan_coverage"),4);
}
#[test]fn stale_and_invalid_batch_no_mutation(){let mut c=synthetic_memory_catalog().unwrap();let mut v=document();
 assert!(publish(&mut c,scope(),"one","completed",&coverage(),&v,2).is_err());v["candidates"][0]["entries"][0]["path"]=json!("../not-allowed");
 assert!(publish(&mut c,scope(),"one","completed",&coverage(),&v,1).is_err());assert_eq!(count(&c,"scan_sessions"),0);
 assert_eq!(count(&c,"tasks"),0);assert_eq!(c.query_row("SELECT global_revision FROM catalog_meta",[],|r|r.get::<_,i64>(0)).unwrap(),1);assert!(page(&c,"missing",0,501).is_err());
}
#[test]fn native_and_history_commit_together_and_reopen(){use pandian_history_lab::view;let temp=tempfile::tempdir().unwrap();
 let path=temp.path().join("synthetic-evidence.sqlite");let mut c=Connection::open(&path).unwrap();init_combined(&mut c).unwrap();assert!(init_combined(&mut c).is_err());
 let rec=document();let scan=json!({"schema_version":"1.0","coverage":coverage(),"observations":[{"path":".","kind":"directory","identity":{"file_id":"root","volume_id":"v-test"}},{"path":"tool","kind":"directory","identity":{"file_id":"a","volume_id":"v-test"}}],"run":{"status":"completed"}});
 let mut rec=rec;rec["schema_version"]=json!("1.0");
 ingest_combined(&mut c,scope(),"first",&scan,&rec,1).unwrap();let old=view(&c,"R").unwrap();drop(c);
 let mut c=Connection::open(&path).unwrap();c.pragma_update(None,"foreign_keys",1).unwrap();assert_eq!(page(&c,"first",0,20).unwrap()["total_pending"],1);assert_eq!(view(&c,"R").unwrap(),old);
 let attempt=ingest_combined(&mut c,scope(),"second",&scan,&rec,999);assert!(attempt.is_err());assert_eq!(view(&c,"R").unwrap(),old);assert_eq!(count(&c,"scan_sessions"),1);
 let mut cancel=scan.clone();cancel["run"]["status"]=json!("canceled");
 ingest_combined(&mut c,scope(),"cancel",&cancel,&rec,2).unwrap();assert_eq!(view(&c,"R").unwrap()["baseline_seq"],1);assert_eq!(count(&c,"scan_sessions"),2);assert_eq!(count(&c,"assets"),0);
}
fn provider_record(menu:&str)->Value{
 let mut s=json!({});for k in ["registry","pe_version","app_paths","start_menu","path"]{s[k]=json!({"status":if k=="start_menu"{menu}else{"complete"},"reason":if k=="start_menu"&&menu=="partial"{"page_budget_reached"}else{"observed"}})}
 json!({"sources":s})
}
#[test]fn safe_same_scan_staging_and_baseline_are_not_the_same_fact(){
 let mut c=synthetic_memory_catalog().unwrap();let mut doc=document();doc["provider_policy_v1"]=provider_record("complete");
 publish(&mut c,scope(),"prior","completed",&coverage(),&doc,1).unwrap();
 doc["provider_policy_v1"]=provider_record("partial");
 let got=publish(&mut c,scope(),"current","completed",&coverage(),&doc,2).unwrap();
 assert_eq!(got["published_candidates"],1);assert_eq!(got["baseline_advanced"],false);assert_eq!(got["filesystem_staging_eligible"],true);
 assert_eq!(c.query_row("SELECT last_baseline_scan_id FROM scan_roots WHERE id='R'",[],|r|r.get::<_,String>(0)).unwrap(),"prior");
 assert_eq!(count(&c,"assets"),0);
 assert_eq!(c.query_row("SELECT count(*) FROM scan_coverage WHERE scan_id='current' AND status='failed'",[],|r|r.get::<_,i64>(0)).unwrap(),0);
 assert_eq!(c.query_row("SELECT json_extract(summary_json,'$.provider_policy.sources.start_menu.status') FROM scan_sessions WHERE id='current'",[],|r|r.get::<_,String>(0)).unwrap(),"partial");
 doc["provider_policy_v1"]["sources"].as_object_mut().unwrap().remove("registry");assert!(publish(&mut c,scope(),"invalid","completed",&coverage(),&doc,3).is_err());assert_eq!(count(&c,"scan_sessions"),2);
 doc["provider_policy_v1"]=provider_record("complete");let failed=publish(&mut c,scope(),"badroot","failed",&[json!({"path":".","status":"failed","reason":"access_denied"})],&doc,3).unwrap();assert_eq!(failed["published_candidates"],0);assert_eq!(failed["baseline_advanced"],false);
}
#[test]fn private_combined_ledger_retains_prior_both_baselines_without_fabricated_fs_failure(){
 let mut c=Connection::open_in_memory().unwrap();init_combined(&mut c).unwrap();let mut d=document();d["schema_version"]=json!("1.0");
 let scan=json!({"schema_version":"1.0","coverage":coverage(),"observations":[{"path":".","kind":"directory","identity":{"file_id":"root","volume_id":"v-test"}},{"path":"tool","kind":"directory","identity":{"file_id":"a","volume_id":"v-test"}}],"run":{"status":"completed"}});
 d["provider_policy_v1"]=provider_record("complete");ingest_combined(&mut c,scope(),"full",&scan,&d,1).unwrap();
 d["provider_policy_v1"]=provider_record("partial");let r=ingest_combined(&mut c,scope(),"menu-limit",&scan,&d,2).unwrap();
 assert_eq!(r["history"]["advanced"],false);assert_eq!(r["history"]["reason"],"requested_provider_incomplete");assert_eq!(r["native"]["published_candidates"],1);assert_eq!(r["native"]["baseline_advanced"],false);assert_eq!(pandian_history_lab::view(&c,"R").unwrap()["baseline_seq"],1);assert_eq!(page(&c,"menu-limit",0,100).unwrap()["total_pending"],1);
}
#[test]fn same_scan_entry_proof_positive_only_without_promoting_baseline_or_leaking_args(){
 let mut c=synthetic_memory_catalog().unwrap();let mut d=document();d["provider_policy_v1"]=provider_record("partial");
 d["candidates"][0]["entries"]=json!([
 {"path":"tool/main.exe","role":"primary","identity":{"volume_id":"v-test","file_id":"f001","private":"NO_SECRET"},"source_basis":"app_paths_exact","arguments":"NO_SECRET"},
 {"path":"tool/helper.exe","role":"secondary","identity":{"volume_id":"v-test","file_id":"f002"},"source_basis":"app_paths_exact"},
 {"path":"tool/foreign.exe","role":"primary","identity":{"volume_id":"other","file_id":"f003"},"source_basis":"app_paths_exact"},
 {"path":"tool/bare.exe","role":"primary","identity":{"volume_id":"v-test","file_id":"f004"},"source_basis":"unverified_hint"}]);
 let out=publish(&mut c,scope(),"proof","completed",&coverage(),&d,1).unwrap();assert_eq!(out["baseline_advanced"],false);assert_eq!(out["published_candidates"],1);
 let row:String=c.query_row("SELECT proposed_asset_json FROM discovery_candidates WHERE scan_id='proof'",[],|r|r.get(0)).unwrap();
 assert!(!row.contains("NO_SECRET"));let j:Value=serde_json::from_str(&row).unwrap();let eps=j["entries"].as_array().unwrap();assert_eq!(eps.len(),4);assert_eq!(eps[0]["identity"]["file_id"],"f001");assert_eq!(eps[0]["source_basis"],"app_paths_exact");assert!(eps[1..].iter().all(|p|p.get("identity").is_none()&&p.get("source_basis").is_none()));assert!(eps.iter().all(|p|p["requires_review"]==true));
}

#[test]fn sole_registered_entry_basis_requires_every_requested_source_and_fs_to_be_complete(){
 let mut c=synthetic_memory_catalog().unwrap();let mut d=document();d["candidates"][0]["entries"][0]["identity"]=json!({"volume_id":"v-test","file_id":"f-one"});d["candidates"][0]["entries"][0]["source_basis"]=json!("registry_pe_unique_under_complete_scope");
 let proof=|c:&Connection,s:&str|c.query_row("SELECT json_extract(proposed_asset_json,'$.entries[0].source_basis') FROM discovery_candidates WHERE scan_id=?",[s],|r|r.get::<_,Option<String>>(0)).unwrap();
 d["provider_policy_v1"]=provider_record("partial");publish(&mut c,scope(),"part","completed",&coverage(),&d,1).unwrap();assert_eq!(proof(&c,"part"),None);
 d["provider_policy_v1"]=provider_record("complete");publish(&mut c,scope(),"good","completed",&coverage(),&d,2).unwrap();assert_eq!(proof(&c,"good").as_deref(),Some("registry_pe_unique_under_complete_scope"));
 let mut cov=coverage();cov.push(json!({"path":"nested","status":"depth_limited","reason":"depth"}));publish(&mut c,scope(),"depth","completed",&cov,&d,3).unwrap();assert_eq!(proof(&c,"depth"),None);
}

#[test]fn denied_sibling_never_erases_independent_observations_or_overwrites_reference(){
 let mut c=synthetic_memory_catalog().unwrap();let mut doc=document();
 publish(&mut c,scope(),"anchor","completed",&coverage(),&doc,1).unwrap();
 let first=doc["candidates"][0].clone();let mk=|p:&str|{
    let mut r=first.clone();r["path"]=json!(p);r["entries"]=json!([{"path":format!("{p}/main.exe"),"role":"primary"}]);r
 };
 doc["candidates"]=json!([mk("bad"),mk("good"),mk("bad/child"),mk("good-ish"),mk("parent"),mk("opaque"),mk(".")]);
 let mut cv=coverage();
 for n in ["good","bad/child","parent","opaque"] {cv.push(json!({"path":n,"status":"completed","reason":"finished"}));}
 for n in ["bad","parent/missing"] {cv.push(json!({"path":n,"status":"failed","reason":"access_denied"}));}
 cv.push(json!({"path":"opaque","status":"excluded","reason":"protected"}));
 let out=publish(&mut c,scope(),"split","completed",&cv,&doc,2).unwrap();
 assert_eq!(out["published_candidates"],1);assert_eq!(out["deferred_unknown_coverage"],6);
 assert_eq!(out["partial_filesystem_preview"],true);assert_eq!(out["baseline_advanced"],false);
 assert_eq!(c.query_row("SELECT json_extract(proposed_asset_json,'$.path')||':'||tier FROM discovery_candidates WHERE scan_id='split'",[],|r|r.get::<_,String>(0)).unwrap(),"good:pending_review");
 assert_eq!(c.query_row("SELECT last_baseline_scan_id FROM scan_roots",[],|r|r.get::<_,String>(0)).unwrap(),"anchor");
 assert_eq!(count(&c,"assets"),0);
 cv.push(json!({"path":".","status":"failed","reason":"root_replaced"}));assert_eq!(publish(&mut c,scope(),"no","completed",&cv,&doc,3).unwrap()["published_candidates"],0);
}
