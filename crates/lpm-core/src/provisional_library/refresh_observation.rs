//! Ordinary refresh observations are derived from saved reports only.
//! A candidate that was not recognised again is not proof that its file was
//! deleted. Unobserved or partially covered scope never resets prior records.
use super::{manual_category,resource_collections};
use serde_json::{json,Value};
use std::collections::BTreeMap;

#[derive(Clone,Debug,Eq,PartialEq,Ord,PartialOrd)]
struct Scope { volume:String,root_file:String,instance:String }
struct Report { scope:Scope,path:String }
struct Latest {
    digest:String,path:String,revision:i64,seen:String,complete:Option<bool>,
    boundaries:Vec<String>,
}
#[derive(Default)]
pub(super) struct Basis {
    reports:BTreeMap<String,Report>,
    latest:BTreeMap<Scope,Latest>,
}

// All available physical volume witnesses must agree. A legacy report lacking
// the volume instance is deliberately not linked to another observation.
fn scope(root:&Value,original:&Value)->Option<Scope>{
    if original["inventory"]["root_identity"]!=*root{return None}
    let volume=root["volume_id"].as_str().filter(|s|!s.is_empty())?.to_owned();
    let root_file=root["file_id"].as_str().filter(|s|!s.is_empty())?.to_owned();
    let mut instance=None;
    for value in [
        &original["automatic_installed_classification"]["root_volume_instance"],
        &original["manual_category_directory_identities"]["volume_instance"],
        &original["archive_files"]["volume_instance"],
        &original["model_files"]["volume_instance"],
        &original["resource_collections"]["volume_instance"],
        &original["bundle_collections"]["volume_instance"],
    ]{
        if value.is_null(){continue}
        let candidate=manual_category::canonical_instance(value.as_str()?)?;
        if instance.as_ref().is_some_and(|prior|prior!=&candidate){return None}
        instance=Some(candidate);
    }
    Some(Scope{volume,root_file,instance:instance?})
}
fn same_path(a:&str,b:&str)->bool{
    #[cfg(windows)]
    {a.replace('\\',"/").trim_end_matches('/').eq_ignore_ascii_case(b.replace('\\',"/").trim_end_matches('/'))}
    #[cfg(not(windows))]
    {a==b}
}
fn descendant_or_same(path:&str,parent:&str)->bool{
    if parent=="."{return true}
    if same_path(path,parent){return true}
    // Relative scanner paths are slash separated; match components, not a
    // string prefix (e.g. root/Tool must not affect root/Tools).
    let Some(prefix)=path.get(..parent.len())else{return false};
    same_path(prefix,parent)&&path.as_bytes().get(parent.len())==Some(&b'/')
}
impl Basis{
    pub(super) fn collect(&mut self,digest:&str,root:&Value,path:&str,original:&Value,seen:&str,revision:i64){
        if !same_path(original["root_path"].as_str().unwrap_or(""),path)||revision<1||seen.is_empty(){return}
        let Some(key)=scope(root,original)else{return};
        self.reports.insert(digest.to_owned(),Report{scope:key.clone(),path:path.to_owned()});
        if self.latest.get(&key).is_some_and(|r|r.revision>=revision){return}
        // Only retain boundaries of the most recent report per physical root,
        // never the full historical file trees or a second filesystem scan.
        let boundaries=original["coverage"].as_array().into_iter().flatten()
            .filter(|c|c["status"]=="planned_boundary")
            .filter_map(|c|c["relative_path"].as_str().filter(|p|resource_collections::relative(p)).map(str::to_owned)).collect();
        self.latest.insert(key,Latest{digest:digest.into(),path:path.into(),revision,seen:seen.into(),complete:original["inventory"]["scope_complete"].as_bool(),boundaries});
    }
    pub(super) fn observation(&self,row:&Value)->Value{
        let last=row["last_seen"].as_str().filter(|s|!s.is_empty());
        let first=row["first_seen"].as_str().filter(|s|!s.is_empty());
        let unknown=||json!({"state":"identity_unconfirmed","first_observed_at":first,"last_observed_at":last,"root_last_saved_at":null,"root_partial":null});
        let Some(prior)=row["last_report_digest"].as_str().and_then(|d|self.reports.get(d))else{return unknown()};
        if row["root_identity"]["volume_id"].as_str()!=Some(prior.scope.volume.as_str())||
           row["root_identity"]["file_id"].as_str()!=Some(prior.scope.root_file.as_str()){return unknown()}
        let Some(latest)=self.latest.get(&prior.scope)else{return unknown()};
        let Some(revision)=row["last_seen_revision"].as_i64().filter(|r|*r>0&&*r<=latest.revision)else{return unknown()};
        let Some(complete)=latest.complete else{return unknown()};
        let relative=row["relative_group_path"].as_str().or_else(||row["relative_file_path"].as_str());
        let state=if revision==latest.revision&&row["last_report_digest"]==latest.digest{
            "observed"
        }else if revision>=latest.revision{
            return unknown()
        }else if !same_path(&prior.path,&latest.path){
            "not_covered"
        }else if !complete{
            "partial"
        }else if relative.is_none_or(|p|!resource_collections::relative(p)){
            return unknown()
        }else if latest.boundaries.iter().any(|p|descendant_or_same(relative.unwrap(),p)){
            "not_covered"
        }else{
            // The scanner currently records candidate recognition and bounded
            // coverage, not every prior path's existence. This is absence of
            // new recognition, NOT proof of deletion or a broken resource.
            "not_seen"
        };
        json!({"state":state,"first_observed_at":first,"last_observed_at":last,"root_last_saved_at":latest.seen,"root_partial":!complete})
    }
    pub(super) fn project(&self,items:&mut [Value]){
        for row in items{
            if row["source_family"]=="manual_items"{
                if let Some(matches)=row.get_mut("manual_automatic_matches").and_then(Value::as_array_mut){self.project(matches)}
                continue
            }
            let observation=self.observation(row);
            row["normal_observation"]=observation;
            if let Some(collection)=row.get_mut("manual_category_current_collection"){
                let observation=self.observation(collection);collection["normal_observation"]=observation;
            }
        }
    }
}

#[cfg(test)]
mod tests{
    use super::*;
    const GUID:&str="148038b6-1901-434c-bb5f-f44b25754002";
    const OTHER:&str="24c48994-bb85-4332-b1ef-2ede65fc15b0";
    fn root()->Value{json!({"volume_id":"test-volume","file_id":"test-root"})}
    fn report(r:&Value,path:&str,guid:Option<&str>,complete:bool,coverage:Value)->Value{
        json!({"root_path":path,"inventory":{"root_identity":r,"scope_complete":complete},
               "archive_files":{"volume_instance":guid},"coverage":coverage})
    }
    fn row(r:&Value,digest:&str,revision:i64,family:&str,path:&str)->Value{
        let mut v=json!({"root_identity":r,"source_family":family,"last_report_digest":digest,
          "first_seen":"2026-12-28T01:00:00Z","last_seen":"2026-12-28T01:00:00Z","last_seen_revision":revision});
        if matches!(family,"archive_files"|"model_files"){v["relative_file_path"]=json!(path)}
        else{v["relative_group_path"]=json!(path)}
        v
    }
    #[test]
    fn complete_partial_boundary_and_unrelated_physical_root_are_distinguished(){
        let mut b=Basis::default();let root=root();let other=json!({"volume_id":"other-volume","file_id":"root"});
        let old=report(&root,"G:\\",Some(GUID),true,json!([]));
        let latest=report(&root,"G:\\",Some(GUID),true,json!([{"relative_path":"Tools","status":"planned_boundary","reason":"configured_depth"}]));
        b.collect("old",&root,"G:\\",&old,"2026-12-28T01:00:00Z",1);
        b.collect("new",&root,"G:\\",&latest,"2026-12-28T02:00:00Z",2);
        b.collect("another",&other,"H:\\",&report(&other,"H:\\",Some(OTHER),true,json!([])),"2026-12-28T03:00:00Z",3);
        for family in ["archive_files","model_files","bundle_collections","resource_collections","project_names","software_names"]{
            let old=row(&root,"old",1,family,"Tool/Old");
            assert_eq!(b.observation(&old)["state"],"not_seen");
            assert_eq!(b.observation(&old)["last_observed_at"],"2026-12-28T01:00:00Z");
            assert_eq!(b.observation(&old)["root_last_saved_at"],"2026-12-28T02:00:00Z");
            let current=row(&root,"new",2,family,"Tool/Current");
            assert_eq!(b.observation(&current)["state"],"observed");
            let covered_not=row(&root,"old",1,family,"Tools/Old");
            assert_eq!(b.observation(&covered_not)["state"],"not_covered");
        }
        // A separate physical volume with colliding serial/root ID is not
        // the same saved root; a different drive does not refresh this row.
        b.collect("collision",&root,"G:\\",&report(&root,"G:\\",Some(OTHER),true,json!([])),"2026-12-28T04:00:00Z",4);
        assert_eq!(b.observation(&row(&root,"new",2,"model_files","a.gguf"))["root_last_saved_at"],"2026-12-28T02:00:00Z");
        assert_eq!(b.observation(&row(&other,"another",3,"model_files","b.gguf"))["state"],"observed");
        b.collect("partial",&root,"G:\\",&report(&root,"G:\\",Some(GUID),false,json!([{"relative_path":"Denied","status":"gap","reason":"permission_denied"}])),"2026-12-28T05:00:00Z",5);
        assert_eq!(b.observation(&row(&root,"new",2,"resource_collections","Denied"))["state"],"partial");
        assert_eq!(b.observation(&row(&root,"new",2,"model_files","Elsewhere"))["state"],"partial");
        let visible=b.observation(&row(&root,"partial",5,"archive_files","Live.zip"));assert_eq!(visible["state"],"observed");assert_eq!(visible["root_partial"],true);
        b.collect("move",&root,"J:\\",&report(&root,"J:\\",Some(GUID),true,json!([])),"2026-12-28T06:00:00Z",6);
        assert_eq!(b.observation(&row(&root,"partial",5,"archive_files","Live.zip"))["state"],"not_covered");
        let legacy=report(&root,"J:\\",None,true,json!([]));b.collect("legacy",&root,"J:\\",&legacy,"old",7);
        assert_eq!(b.observation(&row(&root,"legacy",7,"project_names","Legacy"))["state"],"identity_unconfirmed");
        assert_eq!(b.observation(&row(&root,"move",6,"archive_files","Live.zip"))["state"],"observed");
    }
    #[test]
    fn nested_automatic_receipts_get_observation_without_mutating_manual_decisions(){
        let root=root();let mut b=Basis::default();
        b.collect("old",&root,"G:\\",&report(&root,"G:\\",Some(GUID),true,json!([])),"old",1);
        b.collect("new",&root,"G:\\",&report(&root,"G:\\",Some(GUID),true,json!([])),"new",2);
        let mut auto=row(&root,"old",1,"project_names","Old");auto["manual_category"]=json!("resource");auto["manual_ignored"]=json!(true);
        auto["manual_category_current_collection"]=row(&root,"new",2,"resource_collections","Old");
        let mut manual=json!({"source_family":"manual_items","manual_category":"model","manual_ignored":false,
          "manual_automatic_matches":[row(&root,"old",1,"model_files","a.gguf")]});
        let mut items=vec![auto.clone(),manual.clone()];b.project(&mut items);
        assert_eq!(items[0]["normal_observation"]["state"],"not_seen");
        assert_eq!(items[0]["manual_category_current_collection"]["normal_observation"]["state"],"observed");
        assert_eq!(items[0]["manual_category"],"resource");assert_eq!(items[0]["manual_ignored"],true);
        assert!(items[1].get("normal_observation").is_none());
        assert_eq!(items[1]["manual_category"],"model");assert_eq!(items[1]["manual_ignored"],false);
        assert_eq!(items[1]["manual_automatic_matches"][0]["normal_observation"]["state"],"not_seen");
        // Remove projection-only fields; input evidence/decisions are unchanged.
        items[0].as_object_mut().unwrap().remove("normal_observation");
        items[0]["manual_category_current_collection"].as_object_mut().unwrap().remove("normal_observation");
        items[1]["manual_automatic_matches"][0].as_object_mut().unwrap().remove("normal_observation");
        assert_eq!(items,vec![auto,manual]);
    }

    #[cfg(windows)]
    mod windows_real{
        use super::*;use super::super::super::{QualificationCatalog,current_catalog};
        use std::{fs,path::Path};
        fn zip(comment:&[u8])->Vec<u8>{
            let hex="504b03041400000000000000215cee40e505070000000700000005000000612e74787466697874757265504b0102140314000000000000215cee40e5050700000007000000050000000000000000000000800100000000612e747874504b05060000000001000100330000002a0000000000";
            let mut v:Vec<u8>=(0..hex.len()).step_by(2).map(|p|u8::from_str_radix(&hex[p..p+2],16).unwrap()).collect();
            let n=v.len();v[n-2..].copy_from_slice(&(comment.len() as u16).to_le_bytes());v.extend(comment);v
        }
        fn save(c:&QualificationCatalog,root:&Path)->Value{
            let id=pandian_scanner::observe_item_identity(root).unwrap();
            let drive=root.components().next().unwrap().as_os_str().to_string_lossy();
            let out=std::process::Command::new("mountvol.exe").arg(format!("{drive}\\")).arg("/L").output().unwrap();
            assert!(out.status.success());
            let instance=String::from_utf8_lossy(&out.stdout).trim().to_owned();
            c.save(&crate::shallow_project_preview::observe_expected_root_with_archives(root,&id,&instance,&mut |_,_|{}).unwrap()).unwrap()
        }
        fn rows(c:&QualificationCatalog)->Vec<Value>{c.list_normal_roles().unwrap()["items"].as_array().unwrap().clone()}
        fn at<'a>(rows:&'a[Value],path:&str)->&'a Value{
            rows.iter().find(|r|r["relative_file_path"]==path||r["relative_group_path"]==path).unwrap()
        }
        #[test]
        fn real_ntfs_repeat_new_change_disappear_replace_and_untouched_root(){
            let t=tempfile::tempdir().unwrap();let root=t.path().join("root");let other=t.path().join("other");let catalog=t.path().join("catalog");
            for dir in [&root,&other,&catalog]{fs::create_dir(dir).unwrap()}
            for name in ["Keep.zip","Change.zip","Gone.zip","Swap.zip"]{fs::write(root.join(name),zip(&[])).unwrap()}
            fs::write(other.join("Other.zip"),zip(&[])).unwrap();crate::initialize(&catalog).unwrap();
            let c=QualificationCatalog::open(&catalog).unwrap();save(&c,&root);save(&c,&other);
            let before=rows(&c);
            let other_before=at(&before,"Other.zip")["normal_observation"].clone();
            let keep_id=at(&before,"Keep.zip")["provisional_id"].clone();let change_id=at(&before,"Change.zip")["provisional_id"].clone();
            let swap_id=at(&before,"Swap.zip")["provisional_id"].clone();let gone_id=at(&before,"Gone.zip")["provisional_id"].clone();
            assert_eq!(at(&before,"Change.zip")["normal_observation"]["state"],"observed");
            let repeat=save(&c,&root);assert_eq!(repeat["inserted"],0);
            let still=rows(&c);assert_eq!(at(&still,"Other.zip")["normal_observation"],other_before);
            let old_bytes=zip(&[]).len();fs::write(root.join("Change.zip"),zip(b"longer comment")).unwrap();
            fs::remove_file(root.join("Gone.zip")).unwrap(); // only this test's own generated file
            fs::rename(root.join("Swap.zip"),t.path().join("old-swap.zip")).unwrap();
            fs::write(root.join("Swap.zip"),zip(b"replacement")).unwrap();fs::write(root.join("New.zip"),zip(&[])).unwrap();
            let saved=save(&c,&root);assert_eq!(saved["inserted"],2);
            let after=rows(&c);assert_eq!(at(&after,"Keep.zip")["provisional_id"],keep_id);
            assert_eq!(at(&after,"Change.zip")["provisional_id"],change_id);
            assert_eq!(at(&after,"Change.zip")["file_evidence"]["proof"]["size_bytes"],old_bytes+b"longer comment".len());
            assert_eq!(at(&after,"New.zip")["normal_observation"]["state"],"observed");
            let old=after.iter().find(|r|r["provisional_id"]==gone_id).unwrap();assert_eq!(old["normal_observation"]["state"],"not_seen");
            let old_swap=after.iter().find(|r|r["provisional_id"]==swap_id).unwrap();assert_eq!(old_swap["normal_observation"]["state"],"not_seen");
            let new_swap=after.iter().find(|r|r["relative_file_path"]=="Swap.zip"&&r["provisional_id"]!=swap_id).unwrap();
            assert_eq!(new_swap["normal_observation"]["state"],"observed");
            assert_eq!(at(&after,"Other.zip")["normal_observation"],other_before);
            assert_eq!(after.iter().map(|r|r["provisional_id"].to_string()).collect::<std::collections::BTreeSet<_>>().len(),after.len());
            let db=current_catalog(&catalog,false).unwrap();assert_eq!(db.query_row("SELECT count(*) FROM provisional_undo_events",[],|r|r.get::<_,i64>(0)).unwrap(),0);drop(db);
            drop(c);let c=QualificationCatalog::open(&catalog).unwrap();assert_eq!(rows(&c),after);
        }
    }
}
