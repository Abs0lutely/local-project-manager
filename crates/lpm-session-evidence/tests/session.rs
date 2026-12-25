use std::path::Path;
use pandian_m1_session_evidence::{collect_session,collect_one,ScannedRoot,Includes,Error};
use serde_json::{json,Value};
fn snapshot(v:&str,f:&str)->Value{
    json!({"schema_version":"1.0","run":{"status":"completed","incomplete":false},"coverage":[{"path":".","status":"visited"}],
        "observations":[{"kind":"directory","path":".","identity":{"volume_id":v,"file_id":f}},
        {"path":"package.json","kind":"file","size_bytes":72,"text":"{\"name\":\"synthetic\",\"scripts\":{\"start\":\"node server.js\"}}"},
        {"path":"server.js","kind":"file","size_bytes":17}]})
}
fn scope<'a>(id:&'a str,path:&'a str,v:&'a str,s:&'a Value)->ScannedRoot<'a>{
    ScannedRoot{root_id:id,root:Path::new(path),expected_volume:v,snapshot:s}
}
#[test]
#[cfg(unix)]
fn actual_recognition_same_root_ids_and_no_implicit_os_source(){
    let a=snapshot("dev-1","101");let b=snapshot("dev-1","102");
    let expected=pandian_recognize_m1_dev::recognize(&serde_json::from_value(a.clone()).unwrap(),&pandian_recognize_m1_dev::Rules::compile(None).unwrap()).unwrap();
    let roots=collect_session(&[scope("alpha","/qa-one","dev-1",&a),scope("beta","/qa-two","dev-1",&b)],Includes::default()).unwrap();
    assert_eq!(roots.roots.iter().map(|r|r.root_id.as_str()).collect::<Vec<_>>(),["alpha","beta"]);
    let mut latest=roots.roots[0].recognition.clone();
    assert_eq!(latest["provider_policy_v1"]["sources"]["registry"]["status"],"not_requested");
    latest.as_object_mut().unwrap().remove("provider_policy_v1");
    latest.as_object_mut().unwrap().remove("source_coverage");
    assert_eq!(latest.as_object_mut().unwrap().remove("native_observation_states_v55"),Some(serde_json::json!([])));
    assert_eq!(latest,serde_json::to_value(expected).unwrap());
    assert_eq!(roots.roots[0].sources["windows_installation"],"not_selected");
    assert_eq!(roots.session_sources["start_menu"],"not_selected");
    assert!(roots.roots.iter().all(|p|p.normal_entries.is_empty()));
}
#[test]
#[cfg(unix)]
fn explicit_offline_or_linux_does_not_guess_windows_or_a_covered_baseline(){
    let a=snapshot("dev-1","101");
    let on=Includes{windows_installation_evidence:true,windows_start_menu:true};
    let r=collect_one(scope("alpha","/qa-one","dev-1",&a),on).unwrap();
    assert_eq!(r.sources["windows_installation"],"unsupported_platform");
    assert_eq!(r.sources["provider_coverage_complete"],Value::Null);
    let mut b=a;b["run"]=json!({"status":"offline","incomplete":true});b["observations"]=json!([]);
    let r=collect_one(scope("alpha","/qa-one","dev-1",&b),on).unwrap();
    assert_eq!(r.sources["windows_installation"],"not_run_filesystem_incomplete");
    assert_eq!(r.recognition["candidates"],json!([]));
}
#[test]
#[cfg(unix)]
fn overlapping_or_same_physical_roots_and_mismatched_volume_rejected(){
    let a=snapshot("dev-1","101");let b=snapshot("dev-1","102");
    assert_eq!(collect_session(&[scope("a","/qa","dev-1",&a),scope("b","/qa/child","dev-1",&b)],Includes::default()).err(),Some(Error::InvalidRoots));
    assert_eq!(collect_session(&[scope("a","/qa-one","dev-1",&a),scope("b","/qa-two","dev-1",&a)],Includes::default()).err(),Some(Error::InvalidRoots));
    assert_eq!(collect_one(scope("a","/qa","dev-2",&a),Includes::default()).err(),Some(Error::InvalidRootIdentity));
}
#[test]
#[cfg(unix)]
fn nested_scopes_only_shared_if_actual_exact_exclusion_and_physics_disjoint(){
    let mut a=snapshot("dev-1","101");let mut b=snapshot("dev-1","102");
    for (rows,base) in [(&mut a["observations"],400),(&mut b["observations"],500)]{
        for (n,row) in rows.as_array_mut().unwrap().iter_mut().enumerate().skip(1){
            row["identity"]=json!({"volume_id":"dev-1","file_id":format!("{}",base+n)});
        }
    }
    let includes=Includes::default();
    a["coverage"].as_array_mut().unwrap().push(json!({"path":"child","status":"excluded","reason":"explicit_user_exclusion"}));
    let r=collect_session(&[scope("a","/qa","dev-1",&a),scope("b","/qa/child","dev-1",&b)],includes).unwrap();
    assert_eq!(r.roots.len(),2);
    b["observations"][1]["identity"]=a["observations"][1]["identity"].clone();
    assert_eq!(collect_session(&[scope("a","/qa","dev-1",&a),scope("b","/qa/child","dev-1",&b)],includes).err(),Some(Error::InvalidRoots));
}
#[test]
#[cfg(unix)]
fn stop_marks_requested_sources_without_rewriting_file_coverage(){
    let a=snapshot("dev-1","101");
    let r=pandian_m1_session_evidence::collect_session_paged(&[scope("a","/qa","dev-1",&a)],Includes{windows_installation_evidence:true,windows_start_menu:true},
        Default::default(),||true).unwrap();
    assert!(r.roots[0].filesystem_complete);
    assert_eq!(r.roots[0].recognition["provider_policy_v1"]["sources"]["registry"]["status"],"canceled");
    assert_eq!(r.roots[0].recognition["provider_policy_v1"]["sources"]["path"]["status"],"not_requested");
    assert_eq!(r.roots[0].recognition["candidates"],json!([]));
}
