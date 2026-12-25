use pandian_m1_library_query::search;
use rusqlite::{params,Connection};
use serde_json::{json,Value};
fn fixture()->Connection{
 let c=Connection::open_in_memory().unwrap();
 c.execute_batch(include_str!("schema/001.sql")).unwrap();
 c.execute_batch(include_str!("schema/002.sql")).unwrap();
 c.execute_batch("PRAGMA foreign_keys=ON").unwrap();
 c
}
fn asset(c:&Connection,id:&str,n:&str,k:&str,pin:i32){
 c.execute("INSERT INTO assets(id,slug,display_name,kind,is_pinned,created_at,updated_at)VALUES(?1,?1,?2,?3,?4,'t','t')",params![id,n,k,pin]).unwrap();
}
fn edge(c:&Connection,p:&str,t:&str,typ:&str){
 c.execute("INSERT INTO asset_relations(id,source_asset_id,target_asset_id,relation_type,created_by,created_at)VALUES(?1,?2,?3,?4,'user','t')",params![format!("{p}-{t}-{typ}"),p,t,typ]).unwrap();
}
fn dep(c:&Connection,id:&str,a:&str,path:&str,form:&str,h:&str,vol:&str,when:Option<&str>){
 c.execute("INSERT INTO deployments(id,asset_id,label,root_path,canonical_path,delivery_form,health_status,volume_id,last_verified_run_at,created_at,updated_at)VALUES(?1,?2,?1,?3,?3,?4,?5,?6,?7,'t','t')",params![id,a,path,form,h,vol,when]).unwrap();
}
#[test]
fn four_children_three_envs_twelve_entries_dont_inflate() {
 let c=fixture();
 asset(&c,"top","学习合集","learning_collection",0);
 for i in 0..4 {
  let id=format!("kid{i}");
  asset(&c,&id,if i<2{"课程练习"}else{"别的"}, "project",(i<2) as i32);
  edge(&c, if i==1{"kid0"}else{"top"}, &id,"parent_child");
  c.execute("UPDATE assets SET tags_json='[\"题目\",\"温习\"]',primary_purpose='跟练' WHERE id=?1",[&id]).unwrap();
 }
 dep(&c,"v1","kid0",r"C:\研习\题目","dev_repo","user_verified","v",None);
 dep(&c,"v2","kid0","D:/研习/题目","portable","offline","w",None);
 for i in 0..3 {
  c.execute("INSERT INTO environments(id,name,env_type,root_path,managed_by,created_at,updated_at)VALUES(?1,?1,'venv','/env','user','t','t')",[format!("env{i}")]).unwrap();
 }
 for i in 0..12 {
  c.execute("INSERT INTO entrypoints(id,deployment_id,name,role,kind,program_path,env_id,created_at,updated_at)VALUES(?1,'v1','课程练习','primary','executable','/inert',?2,'t','t')",params![format!("e{i}"),format!("env{}",i%3)]).unwrap();
 }
 let out=search(&c,&json!({"query":"课程练习"})).unwrap();
 assert_eq!(out["total_assets"],1);assert_eq!(out["total_child_matches"],2);
 assert_eq!(out["items"][0]["id"],"top");assert_eq!(out["items"][0]["child_match_count"],2);
 assert_eq!(out["items"][0]["child_matches"][1]["top_id"],"top");
 assert_eq!(out["items"][0]["child_matches"][1]["match_types"],json!(["name"]));
 assert_eq!(search(&c,&json!({"query":"C:/研习/题目"})).unwrap()["items"][0]["child_matches"][0]["match_types"],json!(["deployment_path"]));
 assert_eq!(search(&c,&json!({"query":"题目","tags":["题目"],"purpose":"跟练"})).unwrap()["total_child_matches"],4);
}
#[test]
fn unrelated_edges_duplicate_names_archive_and_multi_parent() {
 let c=fixture();
 for (id,name) in [("topA","Twin"),("topB","Twin"),("maybe","nested"),("dep","Twin"),("a","Cycle"),("b","Cycle")] {asset(&c,id,name,"project",0);}
 edge(&c,"topA","maybe","parent_child");edge(&c,"topB","maybe","bundled_component");
 edge(&c,"topA","dep","shared_dependency");edge(&c,"a","b","parent_child");edge(&c,"b","a","parent_child");
 assert_eq!(search(&c,&json!({"query":"Twin"})).unwrap()["total_assets"],3);
 let multi=search(&c,&json!({"query":"nested"})).unwrap();
 assert_eq!(multi["total_assets"],2);assert_eq!(multi["total_child_matches"],1);
 assert_eq!(multi["items"][1]["child_matches"][0]["possible_top_count"],2);
 assert_eq!(multi["unresolved_ownership_assets"],2);
 c.execute("UPDATE assets SET archive_status='archived' WHERE id='topB'",[]).unwrap();
 assert_eq!(search(&c,&json!({"query":"nested"})).unwrap()["total_assets"],1);
 assert_eq!(search(&c,&json!({"query":"nested","archive_status":"archived"})).unwrap()["items"][0]["id"],"topB");
}
#[test]
fn strict_combination_and_idle_saved_view() {
 let c=fixture();
 for id in ["old","unknown","future","partial","mix","none"] {asset(&c,id,id,"package",0);}
 dep(&c,"old1","old","/locations/old main","portable","user_verified","x",Some("2000-01-01T00:00:00Z"));
 dep(&c,"unknown1","unknown","/locations/null","portable","user_verified","x",None);
 dep(&c,"future1","future","/locations/future","portable","user_verified","x",Some("9999-01-01"));
 dep(&c,"part1","partial","/locations/part","portable","user_verified","x",None);
 dep(&c,"part2","partial","/locations/part2","portable","user_verified","x",Some("2000-01-01"));
 dep(&c,"mix1","mix","/locations/mix","portable","offline","x",Some("2000-01-01"));
 dep(&c,"mix2","mix","/locations/mix2","repack","user_verified","y",Some("2000-01-01"));
 let f=json!({"kinds":["package"],"volumes":["x"],"delivery_forms":["portable"],"health_statuses":["user_verified"],"idle_days":180});
 c.execute("INSERT INTO saved_views(id,name,filter_json,created_at)VALUES('idle','Idle',?1,'t')",[f.to_string()]).unwrap();
 let o=search(&c,&json!({"saved_view_id":"idle","page_size":2})).unwrap();
 assert_eq!(o["total_assets"],1);assert_eq!(o["items"][0]["id"],"old");
 assert_eq!(o["unknown_usage_assets"],3);
 assert_eq!(search(&c,&json!({"usage_status":"unknown"})).unwrap()["total_assets"],4);
 // A large observed file alone never authenticates the deployment's complete size.
 c.execute("INSERT INTO deployment_files(id,deployment_id,volume_id,file_index,relative_path,size_bytes,category)VALUES('large-file','unknown1','x','1','synthetic.bin',25000000000,'binary')",[]).unwrap();
 assert_eq!(search(&c,&json!({"saved_view_id":"idle"})).unwrap()["items"][0]["id"],"old");
 assert_eq!(search(&c,&json!({"saved_view_id":"idle","query":"patched"})).unwrap_err(),"ERR_VALIDATION");
 c.execute("UPDATE saved_views SET filter_json=?1 WHERE id='idle'",[json!({"min_size_bytes":10_000_000_000i64,"idle_days":180}).to_string()]).unwrap();
 assert_eq!(search(&c,&json!({"saved_view_id":"idle"})).unwrap_err(),"ERR_LIBRARY_SIZE_SOURCE_UNAVAILABLE");
}
#[test]
fn read_only_output_doesnt_include_path_source_or_secrets() {
 let c=fixture();
 asset(&c,"top","One","project",0);
 dep(&c,"installation","top","/private/opaque-filename","installed","user_verified","opaque-volume",None);
 c.execute("UPDATE deployments SET source_origin_json=?1",["{\"token\":\"unrelated-source-credential\"}"]).unwrap();
 c.execute("UPDATE assets SET tags_json='not JSON',quick_note='private note',is_favorite=1,purpose_source='user_confirmed'",[]).unwrap();
 let before=c.total_changes();c.execute_batch("PRAGMA query_only=ON").unwrap();
 let r=search(&c,&json!({"query":"opaque-filename","favorites_only":true,"verified_purpose":true})).unwrap();
 assert_eq!(r["items"][0]["match_types"],json!(["deployment_path"]));assert_eq!(c.total_changes(),before);
 let b=r.to_string();
 for s in ["private","opaque-filename","opaque-volume","credential","private note"] {assert!(!b.contains(s));}
 for bad in [
 json!({"page":0}),json!({"page_size":101}),json!({"kinds":["exe"]}),
 json!({"query":true}),json!({"zzz":null}),json!({"idle_days":180,"usage_status":"unknown"}),
 json!({"delivery_forms":["invented"]}),json!({"archive_status":["archived"]})
 ] {assert_eq!(search(&c,&bad).unwrap_err(),"ERR_VALIDATION");}
}
#[test]
fn page_contract_and_child_excerpt_are_bounded(){
 let c=fixture();
 for i in 0..121 {let s=format!("A{i:03}");asset(&c,&s,&s,"project",0);}
 let r=search(&c,&json!({"page":2,"page_size":100})).unwrap();
 assert_eq!(r["total_assets"],121);assert_eq!(r["items"].as_array().unwrap().len(),21);
 for i in 1..26 {edge(&c,"A000",&format!("A{i:03}"),"parent_child");}
 let r:Value=search(&c,&json!({"query":"A","page_size":1})).unwrap();
 assert_eq!(r["total_assets"],96);assert_eq!(r["items"][0]["child_matches"].as_array().unwrap().len(),20);
 assert_eq!(r["items"][0]["child_match_count"],25);assert_eq!(r["items"][0]["child_matches_truncated"],1);
}
