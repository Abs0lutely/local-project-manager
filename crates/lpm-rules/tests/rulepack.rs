use pandian_recognize_m1_dev::{recognize,Input,Rules};
use serde_json::{json,Value};
const Y:&str=include_str!("../examples/qualified.yaml");
fn fixture()->Value{serde_json::from_slice(include_bytes!("../examples/observations.json")).unwrap()}
fn result(s:&str,v:Value)->Value{
 let rules=Rules::compile(Some(s.as_bytes())).unwrap();
 let i:Input=serde_json::from_value(v).unwrap();serde_json::to_value(recognize(&i,&rules).unwrap()).unwrap()
}
fn found(o:&Value)->Option<&Value>{o["candidates"].as_array().unwrap().iter().find(|c|c["path"]=="Workshop"&&c["evidence"].as_array().unwrap().iter().any(|e|e["rule"]=="compound-three-independent-signals"))}
#[test]fn three_inputs_exact_claims_and_approved_roles_only(){
 let out=result(Y,fixture());let c=found(&out).unwrap();assert_eq!(c["kind"],"package");
 let es=c["entries"].as_array().unwrap();assert_eq!(es.len(),3);
 assert!(es.iter().all(|e|e["requires_review"]==true));
 assert!(es.iter().any(|e|e["path"]=="Workshop/Repair.exe"&&e["role"]=="maintenance"));
 assert!(es.iter().any(|e|e["path"]=="Workshop/Main.exe"&&e["role"]=="primary"));
 assert!(es.iter().any(|e|e["path"]=="Workshop/Support.exe"&&e["role"]=="secondary"));
 assert_eq!(c["extraction_resource_hints"][0]["path"],"Workshop/kits/first.gguf");
 assert!(!out["relations"].as_array().unwrap().iter().any(|r|r["to"]=="Workshop/kits/first.gguf"));
}
#[test]fn input_sources_and_boundaries_do_not_substitute(){
 for (idx,k,v) in [(2,"text",json!("nope = 1")),(3,"text",json!("not_entries: [main]")),(4,"product",json!({"name":"Example Suite","publisher":"Neutral Publisher","version":"4.0","origin":"registry"})),(4,"product",json!({"name":"Example Suite","publisher":"Different","version":"4.0","origin":"pe"}))]{
  let mut p=fixture();p["observations"][idx][k]=v;assert!(found(&result(Y,p)).is_none())
 }
}
#[test]fn malformed_duplicate_multidoc_and_unknowns_refused(){
 for y in [format!("{}\npack_id: other",Y),format!("{}\n---\nname: second",Y),Y.replace("resource_type: model","resource_type: arbitrary_unknown"),Y.replace("exclude_names:","unrecognized_field:"),Y.replace("priority_tier: pack","priority_tier: not-a-tier"),Y.replace("[\"**/*.exe\"]","[\"../*.exe\"]")]{
  assert!(Rules::compile(Some(y.as_bytes())).is_err())
 }
}
#[test]fn no_source_privilege_and_manual_decision_preserved(){
 let out=result(&Y.replace("priority_tier: pack","priority_tier: personal"),fixture());assert_eq!(found(&out).unwrap()["evidence"][0]["source"],"pack");
 let mut v=fixture();let identity=json!({"volume_id":"v","file_id":"f"});v["observations"][1]["identity"]=identity.clone();v["manual_decisions"]=json!([{"path":"Workshop","identity":identity,"kind":"cli_tool"}]);let out=result(Y,v);let c=found(&out).unwrap();assert_eq!(c["kind"],"cli_tool");assert_eq!(c["reason"],"manual_exact_identity");
}
#[test]fn genuine_command_line_compiles_yaml_and_reports_same_observations(){
 let mut child=std::process::Command::new(env!("CARGO_BIN_EXE_pandian-recognize-m1-dev")).args(["--rules","examples/qualified.yaml"]).stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::piped()).spawn().unwrap();
 {use std::io::Write;child.stdin.take().unwrap().write_all(include_bytes!("../examples/observations.json")).unwrap();}
 let res=child.wait_with_output().unwrap();assert!(res.status.success());let out:Value=serde_json::from_slice(&res.stdout).unwrap();assert_eq!(out,result(Y,fixture()));
}
#[test]fn parent_match_only_on_exact_observed_immediate_parent(){
 let y=format!("{}\n  - id: parent-positive\n    priority_tier: pack\n    target_kind: project\n    target_delivery: unknown\n    confidence: 0.83\n    when:\n      all:\n        - parent_has_rule_match: compound-three-independent-signals\n        - file_exists_any: [Marker.x]\n",Y);
 let mut v=fixture();v["observations"].as_array_mut().unwrap().extend([
   json!({"path":"Workshop/Nested/Marker.x","kind":"file"}),json!({"path":"Elsewhere/Marker.x","kind":"file"})]);
 let out=result(&y,v);let cs=out["candidates"].as_array().unwrap();
 assert!(cs.iter().any(|c|c["path"]=="Workshop/Nested"&&c["evidence"][0]["rule"]=="parent-positive"));
 assert!(!cs.iter().any(|c|c["path"]=="Elsewhere"&&c["evidence"][0]["rule"]=="parent-positive"));
 assert!(Rules::compile(Some(y.replace("parent_has_rule_match: compound-three-independent-signals","parent_has_rule_match: absent").as_bytes())).is_err())
}
#[test]fn simulations_explain_diffs_and_keep_personal_layers_explicit(){
 let personal=Y.replace("compound-three-independent-signals","personal.known").replace("target_kind: package","target_kind: cli_tool");
 let i:Input=serde_json::from_value(fixture()).unwrap();let a=Rules::compile(None).unwrap();let b=Rules::compile_layers(Some(Y.as_bytes()),Some(personal.as_bytes())).unwrap();
 let r=pandian_recognize_m1_dev::simulation::simulate(&i,&a,&b).unwrap();
 assert_eq!(r["read_only"],true);assert_eq!(r["applied"],false);assert_eq!(r["recommended_top_level_delta"],1);
 assert!(r["changed"].as_array().unwrap().iter().any(|c|c["path"]=="Workshop"&&c["after"]["kind"]=="cli_tool"));
 let mut v=fixture();v["observations"][1]["identity"]=json!({"volume_id":"a","file_id":"b"});
 v["manual_decisions"]=json!([{"path":"Workshop","kind":"app","identity":{"volume_id":"a","file_id":"b"}}]);
 let i:Input=serde_json::from_value(v).unwrap();let r=pandian_recognize_m1_dev::simulation::simulate(&i,&a,&b).unwrap();assert_eq!(r["protected_manual"],json!(["Workshop"]));
}
