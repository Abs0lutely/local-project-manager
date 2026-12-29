//! Ordinary user-confirmed independent status, separate from classification and formal assets.
//! Only the witnessed physical object is protected. No executable runs or path is edited.
use super::*;
const FORMAT:&str="ordinary_independent_pin_v1";
fn corrupt()->crate::CoreError{err("ERR_DB_INCOMPATIBLE","保持独立记录无法核对。")}
fn conflict()->crate::CoreError{err("ERR_VALIDATION","当前条目身份、类别或归属待核；请先解除已有归属、版本合并或共享关系，再选择保持独立。")}
#[derive(Clone)]
pub(in crate::provisional_library) struct Event{revision:i64,object:String,id:String,evidence:Value}

pub(in crate::provisional_library) fn active(tx:&Transaction<'_>)->R<Vec<Event>>{
    let mut q=tx.prepare("SELECT revision,object_key,candidate_id,action,evidence_json FROM provisional_independent_pin_events e
        WHERE NOT EXISTS(SELECT 1 FROM provisional_independent_pin_events n WHERE n.object_key=e.object_key AND n.revision>e.revision) ORDER BY revision")?;
    let mut rs=q.query([])?;let mut events=Vec::new();
    while let Some(r)=rs.next()?{
        let revision:i64=r.get(0)?;let object:String=r.get(1)?;let id:String=r.get(2)?;let action:String=r.get(3)?;
        let raw:String=r.get(4)?;let evidence:Value=serde_json::from_str(&raw).map_err(|_|corrupt())?;
        let saved=&evidence["object"];
        if revision<=0||!open_location::stable_id(&object)||!open_location::stable_id(&id)||evidence["format"]!=FORMAT
            ||evidence["user_confirmed"]!=true||evidence["category_changed"]!=false||evidence["launch_preference_changed"]!=false
            ||!valid_snapshot(saved,&object,&id)||!matches!(saved["source_family"].as_str(),Some("software_names"|"manual_items"|"bundle_collections"))
            ||!(saved["manual_category"].is_null()||saved["manual_category"]=="independent")
            ||(saved["source_family"]=="manual_items"&&saved["manual_category"]!="independent")
        {return Err(corrupt())}
        match action.as_str(){
            "pin"=>events.push(Event{revision,object,id,evidence}),
            "release"=>{},
            _=>return Err(corrupt()),
        }
    }
    Ok(events)
}
fn software(row:&Value)->bool{
    if let Some(c)=row["manual_category"].as_str(){return c=="independent"&&matches!(row["source_family"].as_str(),Some("software_names"|"manual_items"|"bundle_collections"))}
    row["source_family"]=="software_names"||(row["source_family"]=="bundle_collections"&&row["category"]=="independent")
}
fn current(row:&Value)->bool{
    row["source_family"]=="manual_items"||row["normal_observation"]["state"]=="observed"
}
fn relation(row:&Value)->bool{
    ["exclusive_component","exclusive_components","model_consumers","referenced_models","project_deliveries","software_merges"]
        .iter().any(|f|!row[*f].is_null())
}
fn same_path(a:&str,b:&str)->bool{a.replace('\\',"/").trim_end_matches('/').eq_ignore_ascii_case(b.replace('\\',"/").trim_end_matches('/'))}
fn identity_key(tx:&Transaction<'_>,row:&Value,reports:&[Value],cache:&mut BTreeMap<String,Value>)->R<Option<String>>{
    Ok(manual_items::candidate_key(tx,row,reports,cache)?.filter(valid_identity).map(|v|key(&v)))
}
/// Validate an actual nested software-member receipt from the same report.
pub(in crate::provisional_library) fn nested_receipt<'a>(report:&'a Value,relative:&str,root:&Value)->Option<&'a Value>{
    if report["inventory"]["root_identity"]!=*root||report["software_groups"]["root_identity"]!=*root
        ||report["software_candidates"]["root_identity"]!=*root||report["software_groups"]["state"]!="grouped"{return None}
    let members=report["software_groups"]["groups"].as_array()?.iter().filter(|g|g["relative_root"]!=relative)
       .flat_map(|g|g["members"].as_array().into_iter().flatten()).filter(|m|m["relative_root"]==relative).count();
    let candidates=report["software_candidates"]["candidates"].as_array()?.iter().filter(|m|m["relative_root"]==relative).count();
    if members!=1||candidates!=1{return None}
    let receipts=&report["independent_pin_member_identities"];
    if super::super::manual_category::canonical_instance(receipts["volume_instance"].as_str()?)?
        !=super::super::manual_category::canonical_instance(report["manual_category_directory_identities"]["volume_instance"].as_str()?)?{return None}
    receipts["directories"].get(relative).filter(|v|v.is_object()&&v["volume_id"]==root["volume_id"]&&v["file_id"].as_str().is_some())
}
/// A new ancestor can swallow a name group before collection projection.
/// Recreate ONLY the already pinned member (or its current physical
/// replacement, for an explicit conflict) from latest trusted observation.
pub(in crate::provisional_library) fn reify_nested(tx:&Transaction<'_>,rows:&mut Vec<Value>,reports:&[Value],events:&[Event],nested_report_ids:&BTreeSet<String>)->R<()>{
    if events.is_empty(){return Ok(())}
    let mut scopes=BTreeSet::new();
    for summary in reports{
        let root=&summary["root_identity"];
        let scope=(root["volume_id"].as_str().unwrap_or("").to_owned(),root["file_id"].as_str().unwrap_or("").to_owned());
        if !scopes.insert(scope){continue}
        let Some(d)=summary["report_digest"].as_str().filter(|d|nested_report_ids.contains(*d))else{continue};
        let original=super::super::report_snapshot(tx,d)?;
        let Some(receipts)=original["independent_pin_member_identities"]["directories"].as_object()else{continue};
        let Some(instance)=original["independent_pin_member_identities"]["volume_instance"].as_str().and_then(super::super::manual_category::canonical_instance)else{continue};
        let Some(base)=summary["root_path"].as_str()else{continue};
        for (relative,_) in receipts{
            if !super::super::resource_collections::relative(relative)||relative=="."{continue}
            let Some(receipt)=nested_receipt(&original,relative,root)else{continue};
            let object=key(&json!([root["volume_id"],instance,receipt["file_id"],false]));
            let path=format!("{}\\{}",base.trim_end_matches(['\\','/']),relative.replace('/',"\\"));
            if !events.iter().any(|e|e.object==object||e.evidence["object"]["path"].as_str().is_some_and(|old|same_path(old,&path))){continue}
            let id=digest(json!([root["volume_id"],root["file_id"],"software_names",relative]).to_string().as_bytes());
            let old=rows.iter().position(|r|r["provisional_id"]==id);
            if old.is_some_and(|i|rows[i]["last_report_digest"]==d){continue}
            let candidate=original["software_candidates"]["candidates"].as_array().and_then(|a|a.iter().find(|m|m["relative_root"]==*relative)).ok_or_else(corrupt)?;
            let member=original["software_groups"]["groups"].as_array().into_iter().flatten().flat_map(|g|g["members"].as_array().into_iter().flatten())
                .find(|m|m["relative_root"]==*relative).ok_or_else(corrupt)?;
            let first=old.map(|i|rows[i]["first_seen"].clone()).unwrap_or_else(||summary["first_seen"].clone());
            let new=json!({"provisional_id":id,"root_identity":root,"source_family":"software_names","relative_group_path":relative,
                "category":"unclassified","group_evidence":{"group":{"relative_root":relative,"members":[member]},"observed_members":[candidate]},
                "last_report_digest":d,"first_seen":first,"last_seen":summary["last_seen"],"last_seen_revision":summary["last_seen_revision"],
                "independent_pin_nested_witness":true});
            if let Some(i)=old{rows[i]=new}else{rows.push(new)}
        }
    }
    Ok(())
}
/// Save pinned raw groups BEFORE automatic owner/collection projection. This is
/// intentionally identity based, never a name exception or a new scanner rule.
pub(in crate::provisional_library) fn protected_raw(tx:&Transaction<'_>,rows:&[Value],reports:&[Value],events:&[Event])->R<Vec<Value>>{
    if events.is_empty(){return Ok(Vec::new())}
    let keys:BTreeSet<_>=events.iter().map(|e|e.object.as_str()).collect();let mut cache=BTreeMap::new();let mut result=Vec::new();
    for row in rows{
        if row["source_family"]=="software_names"&&(row["independent_pin_nested_witness"]==true||identity_key(tx,row,reports,&mut cache)?.as_deref().is_some_and(|k|keys.contains(k))){
            result.push(row.clone())
        }
    }
    Ok(result)
}
/// A different physical helper may survive its parent's automatic collection.
/// If the same physical directory instead has a visible collection, keep one
/// presentation and attach collection evidence to the original row. Existing
/// direct edits to the collection itself are never overwritten.
pub(in crate::provisional_library) fn retain_protected(tx:&Transaction<'_>,rows:&mut Vec<Value>,reports:&[Value],before:&[Value])->R<()>{
    let mut cache=BTreeMap::new();
    for prior in before{
        if rows.iter().any(|r|r["provisional_id"]==prior["provisional_id"]){continue}
        let Some(k)=identity_key(tx,prior,reports,&mut cache)?else{continue};
        let mut matching=Vec::new();
        for (i,row) in rows.iter().enumerate(){
            if row["root_identity"]==prior["root_identity"]&&identity_key(tx,row,reports,&mut cache)?.as_deref()==Some(k.as_str()){
                matching.push(i)
            }
        }
        if matching.is_empty(){rows.push(prior.clone());continue}
        if matching.len()==1{
            let i=matching[0];let other=&rows[i];
            if matches!(other["source_family"].as_str(),Some("bundle_collections"|"resource_collections"))&&
                other["manual_category"].is_null()&&other["manual_ignored"].is_null()&&other["manual_decision_history"].is_null()&&
                other["relative_group_path"]==prior["relative_group_path"]{
                let collection=other.clone();rows[i]=prior.clone();
                rows[i]["normal_effective_collection_category"]=collection["category"].clone();
                rows[i]["manual_category_current_collection"]=collection;
            }
        }
    }
    Ok(())
}
/// Same-scope renamed physical observations can leave historic name rows in
/// storage. Preserve these in the surviving row's visible history, not as
/// extra top-level objects. Compatible cross-scope folding remains separate.
pub(in crate::provisional_library) fn fold_prior_names(tx:&Transaction<'_>,rows:&mut Vec<Value>,reports:&[Value],events:&[Event])->R<()>{
    if events.is_empty(){return Ok(())}
    let (w,map)=witnesses(tx,rows,reports)?;let mut omitted=BTreeSet::new();
    for e in events{
        let Some(ids)=map.get(&e.object)else{continue};
        let fresh:Vec<_>=ids.iter().copied().filter(|&i|current(&rows[i])&&software(&rows[i])).collect();
        let mut histories=BTreeMap::<usize,Vec<Value>>::new();
        for &i in ids{
            if current(&rows[i])||rows[i]["source_family"]!="software_names"{continue}
            let peers:Vec<_>=fresh.iter().copied().filter(|&j|rows[i]["root_identity"]==rows[j]["root_identity"]&&w[i].as_ref().zip(w[j].as_ref()).is_some_and(|(a,b)|!same_path(&a.path,&b.path))).collect();
            if peers.len()!=1{continue}
            let primary=peers[0];let old=&rows[i];
            let Some(hit)=&w[i]else{continue};
            histories.entry(primary).or_default().push(json!({"candidate_id":old["provisional_id"],"path":hit.path,"category":old["category"],"manual_category":old["manual_category"],"manual_ignored":old["manual_ignored"],"report_digest":old["last_report_digest"],"launch_choices":old["launch_choices"]}));
            omitted.insert(i);
        }
        for (primary,history) in histories{rows[primary]["independent_pin_prior_names"]=json!(history)}

    }
    let mut i=0;rows.retain(|_|{let keep=!omitted.contains(&i);i+=1;keep});Ok(())
}
fn push_status(row:&mut Value,e:&Event,hit:Option<&Witness>,state:&str,reason:&str)->R<()>{
    let field="independent_pins";
    if row.get(field).is_none(){row[field]=json!([])}
    let candidate=row["provisional_id"].clone();
    row[field].as_array_mut().ok_or_else(corrupt)?.push(json!({
        "revision":e.revision,"state":state,"reason":reason,"candidate_id":candidate,
        "saved_candidate_id":e.id,"saved_path":e.evidence["object"]["path"],
        "current_path":hit.map(|w|w.path.as_str()),"user_confirmed":true,
        "category_changed":false,"launch_preference_changed":false
    }));
    Ok(())
}
/// Must run after existing relationship projection. An already explicit edge
/// is never rewritten/dropped by this operation. Reserve conflicted endpoints
/// until the old decision is explicitly dismissed.
pub(super) fn project(tx:&Transaction<'_>,items:&mut [Value],w:&[Option<Witness>],map:&BTreeMap<String,Vec<usize>>)->R<()>{
    let events=active(tx)?;
    for (i,row) in items.iter_mut().enumerate(){
        let Some(hit)=&w[i]else{continue};
        if unique_index(map,&key(&hit.identity))==Some(i)&&software(row)&&current(row)&&row["manual_ignored"]!=true
            &&row["cross_scope_conflict"]!=true&&!relation(row){
            row["independent_pin_eligible"]=json!(true);
        }
    }
    for e in &events{
        let saved_path=e.evidence["object"]["path"].as_str().ok_or_else(corrupt)?;
        let matches=map.get(&e.object).cloned().unwrap_or_default();
        let exact=unique_index(map,&e.object);
        for i in 0..items.len(){
            let hit=w[i].as_ref();let matched=matches.contains(&i);
            let replaced=(!matched)&&(items[i]["provisional_id"]==e.id||hit.is_some_and(|h|same_path(&h.path,saved_path)));
            if !matched&&!replaced{continue}
            let reason=if replaced{"identity_changed"}
                else if hit.is_some_and(|h|w.iter().enumerate().any(|(j,other)|j!=i&&current(&items[j])&&other.as_ref().is_some_and(|o|o.identity!=h.identity&&same_path(&o.path,&h.path)))){"identity_changed"}
                else if exact!=Some(i)||items[i]["cross_scope_conflict"]==true{"ambiguous_identity"}
                else if !current(&items[i]){"not_currently_observed"}
                else if !software(&items[i])||items[i]["manual_ignored"]==true{"category_or_visibility_changed"}
                else if relation(&items[i]){"existing_relation"}
                else{"user_confirmed"};
            push_status(&mut items[i],e,hit,if reason=="user_confirmed"{"active"}else{"conflict"},reason)?;
            let obj=items[i].as_object_mut().ok_or_else(corrupt)?;
            for field in ["independent_pin_eligible","software_merge_eligible","project_delivery_eligible","exclusive_child_eligible","exclusive_owner_eligible","model_reference_eligible","model_consumer_eligible"]{obj.remove(field);}
        }
    }
    Ok(())
}
fn write_event(tx:&Transaction<'_>,next:i64,e:&Event,action:&str)->R<()>{
    tx.execute("INSERT INTO provisional_independent_pin_events VALUES(?1,?2,?3,?4,?5,strftime('%Y-%m-%dT%H:%M:%fZ','now'))",
        params![next,e.object,e.id,action,e.evidence.to_string()])?;
    if tx.execute("UPDATE catalog_meta SET global_revision=?1,updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE id=1 AND global_revision=?2",params![next,next-1])?!=1{return Err(stale())}
    Ok(())
}
impl QualificationCatalog{
    pub fn pin_independent(&self,id:&str,expected:i64)->R<Value>{
        if !open_location::stable_id(id)||expected<=0{return Err(conflict())}
        #[cfg(not(windows))]
        {let _=(id,expected);return Err(unavailable())}
        #[cfg(windows)]
        {
            self.ensure_current()?;let mut c=current_catalog(&self.data,true)?;let tx=c.transaction_with_behavior(TransactionBehavior::Immediate)?;
            migration::verify_path(&self.data,&self.guard)?;let next=revision(&tx,expected)?;
            let list=list_snapshot(&tx,true)?;let items=list["items"].as_array().ok_or_else(corrupt)?;let reports=list["reports"].as_array().ok_or_else(corrupt)?;
            let i=items.iter().position(|r|r["provisional_id"]==id).ok_or_else(unavailable)?;
            let(w,map)=witnesses(&tx,items,reports)?;let hit=w[i].as_ref().ok_or_else(unavailable)?;let object=key(&hit.identity);
            if items[i]["independent_pin_eligible"]!=true||unique_index(&map,&object)!=Some(i)||active(&tx)?.iter().any(|e|e.object==object){return Err(conflict())}
            let lease=pin(hit)?;let e=Event{revision:next,object,id:id.into(),evidence:json!({"format":FORMAT,"user_confirmed":true,
                "category_changed":false,"launch_preference_changed":false,"object":snapshot(&items[i],&hit.identity,&hit.path)})};
            write_event(&tx,next,&e,"pin")?;lease.recheck_volume().map_err(|_|stale())?;
            migration::verify_path(&self.data,&self.guard)?;tx.commit()?;
            Ok(json!({"saved":true,"pin_revision":next,"global_revision":next}))
        }
    }
    pub fn release_independent_pin(&self,target:i64,expected:i64)->R<Value>{
        if target<=0||expected<target{return Err(conflict())}
        self.ensure_current()?;let mut c=current_catalog(&self.data,true)?;let tx=c.transaction_with_behavior(TransactionBehavior::Immediate)?;
        migration::verify_path(&self.data,&self.guard)?;let next=revision(&tx,expected)?;
        let e=active(&tx)?.into_iter().find(|e|e.revision==target).ok_or_else(stale)?;
        write_event(&tx,next,&e,"release")?;migration::verify_path(&self.data,&self.guard)?;tx.commit()?;
        Ok(json!({"released":true,"pin_revision":target,"global_revision":next}))
    }
}

#[cfg(all(test,windows))]
mod tests{
    use super::*; use std::{fs,path::Path};
    fn pe()->Vec<u8>{
        let mut x=vec![0u8;512];x[..2].copy_from_slice(b"MZ");x[60..64].copy_from_slice(&64u32.to_le_bytes());
        x[64..68].copy_from_slice(b"PE\0\0");x[68..70].copy_from_slice(&0x8664u16.to_le_bytes());
        x[70..72].copy_from_slice(&1u16.to_le_bytes());x[84..86].copy_from_slice(&112u16.to_le_bytes());x[86..88].copy_from_slice(&0x22u16.to_le_bytes());
        x[88..90].copy_from_slice(&0x20bu16.to_le_bytes());x[156..158].copy_from_slice(&2u16.to_le_bytes());x
    }
    fn scan(c:&QualificationCatalog,root:&Path)->Value{
        let id=pandian_scanner::observe_item_identity(root).unwrap();let drive=root.components().next().unwrap().as_os_str().to_string_lossy();
        let o=std::process::Command::new("mountvol.exe").arg(format!("{drive}\\")).arg("/L").output().unwrap();assert!(o.status.success());
        let instance=String::from_utf8_lossy(&o.stdout).trim().to_owned();
        let report=crate::shallow_project_preview::observe_expected_root_with_archives(root,&id,&instance,&mut |_,_|{}).unwrap();
        let value=report.as_json().clone();c.save(&report).unwrap();value
    }
    fn row<'a>(v:&'a Value,name:&str)->&'a Value{
        let found:Vec<_>=v["items"].as_array().unwrap().iter().filter(|r|r["source_family"]=="software_names"&&r["relative_group_path"]==name).collect();
        assert_eq!(found.len(),1,"{name}: {:?}",v["items"].as_array().unwrap().iter().map(|r|(&r["source_family"],&r["relative_group_path"],&r["normal_observation"])).collect::<Vec<_>>());found[0]
    }
    fn rev(c:&QualificationCatalog)->i64{c.list_normal_roles().unwrap()["global_revision"].as_i64().unwrap()}
    fn current_pin(v:&Value)->usize{v["items"].as_array().unwrap().iter().filter(|r|r["independent_pins"].as_array().is_some_and(|a|a.iter().any(|p|p["state"]=="active"))).count()}
    #[test]
    fn independent_pin_windows_nested_real_scan_rename_replace_release(){
        let t=tempfile::tempdir().unwrap();let db=t.path().join("db");let root=t.path().join("scope");
        fs::create_dir(&db).unwrap();crate::initialize(&db).unwrap();
        for p in ["Suite/runtime","Control/runtime","Other"]{let d=root.join(p);fs::create_dir_all(&d).unwrap();fs::write(d.join("python.exe"),pe()).unwrap();}
        let c=QualificationCatalog::open(&db).unwrap();scan(&c,&root);let initial=c.list_normal_roles().unwrap();
        let a=row(&initial,"Suite/runtime");let id=a["provisional_id"].as_str().unwrap().to_owned();
        assert_eq!(a["independent_pin_eligible"],true);assert_eq!(a["category"],"unclassified");
        assert!(c.pin_independent(&id,rev(&c)-1).is_err());let epoch=rev(&c);
        let result=c.pin_independent(&id,epoch).unwrap();let target=result["pin_revision"].as_i64().unwrap();
        assert!(c.pin_independent(&id,rev(&c)).is_err());assert_eq!(rev(&c),epoch+1);
        for parent in ["Suite","Control"]{
            let d=root.join(parent);fs::write(d.join("Main.exe"),pe()).unwrap();
            fs::write(d.join("start.bat"),b"runtime\\python.exe webui.py --model-dir models").unwrap();fs::write(d.join("webui.py"),b"INERT TEST").unwrap();
            fs::create_dir(d.join("models")).unwrap();fs::write(d.join("models/weights.pth"),b"fixture").unwrap();
        }
        let report=scan(&c,&root);
        assert!(report["independent_pin_member_identities"]["directories"]["Suite/runtime"].is_object(),"{report}");
        assert!(report["bundle_collections"]["items"].as_array().is_some_and(|a|a.iter().any(|r|r["relative_root"]=="Suite"&&r["proof"]["status"]=="verified")),"bundle evidence {:?}",report["bundle_collections"]);
        assert!(report["software_groups"]["groups"].as_array().unwrap().iter().any(|g|g["relative_root"]=="Suite"&&g["members"].as_array().unwrap().iter().any(|m|m["relative_root"]=="Suite/runtime")));
        let v=c.list_normal_roles().unwrap();let pinned=row(&v,"Suite/runtime");
        assert_eq!(pinned["normal_observation"]["state"],"observed");assert_eq!(pinned["independent_pins"][0]["state"],"active");assert_eq!(pinned["category"],"unclassified");
        assert_eq!(row(&v,"Control/runtime")["normal_observation"]["state"],"not_seen");assert!(row(&v,"Control/runtime")["independent_pins"].is_null());
        assert!(v["items"].as_array().unwrap().iter().any(|r|r["source_family"]=="bundle_collections"&&r["relative_group_path"]=="Suite"&&r["category"]=="bundle"&&r["independent_pins"].is_null()));assert_eq!(current_pin(&v),1);
        let other=row(&v,"Other")["provisional_id"].as_str().unwrap();assert!(c.assign_exclusive_component(&id,other,rev(&c)).is_err());
        scan(&c,&root.join("Suite"));let v=c.list_normal_roles().unwrap();assert_eq!(current_pin(&v),1);
        let pinned=v["items"].as_array().unwrap().iter().find(|r|r["independent_pins"][0]["state"]=="active").unwrap();
        assert!(pinned["other_scope_observations"].is_array(),"cross scope did not fold: {pinned}");
        fs::rename(root.join("Suite/runtime"),root.join("Suite/renamed")).unwrap();
        scan(&c,&root);scan(&c,&root.join("Suite"));
        let v=c.list_normal_roles().unwrap();assert_eq!(current_pin(&v),1,"{:?}",v["items"].as_array().unwrap().iter().filter(|r|!r["independent_pins"].is_null()).collect::<Vec<_>>());
        let moved=v["items"].as_array().unwrap().iter().find(|r|r["independent_pins"][0]["state"]=="active").unwrap();
        assert!(moved["independent_pins"][0]["current_path"].as_str().unwrap().ends_with("renamed"));
        assert!(moved["independent_pin_prior_names"].as_array().is_some_and(|a|a.iter().any(|p|p["path"].as_str().is_some_and(|p|p.ends_with("runtime")))));
        // A simultaneous new directory at the previously pinned path must
        // NOT inherit the original physical lock.
        fs::create_dir(root.join("Suite/runtime")).unwrap();fs::write(root.join("Suite/runtime/python.exe"),pe()).unwrap();
        scan(&c,&root);scan(&c,&root.join("Suite"));
        let v=c.list_normal_roles().unwrap();assert_eq!(current_pin(&v),1);
        let replacements:Vec<_>=v["items"].as_array().unwrap().iter().filter(|r|r["independent_pins"].as_array().is_some_and(|a|a.iter().any(|p|p["reason"]=="identity_changed"))).collect();
        assert!(!replacements.is_empty());assert!(replacements.iter().all(|r|r["independent_pins"][0]["state"]=="conflict"));
        drop(c);let c=QualificationCatalog::open(&db).unwrap();assert_eq!(current_pin(&c.list_normal_roles().unwrap()),1);
        c.release_independent_pin(target,rev(&c)).unwrap();let v=c.list_normal_roles().unwrap();assert_eq!(current_pin(&v),0);
        assert!(v["items"].as_array().unwrap().iter().all(|r|r["independent_pins"].is_null()&&r["independent_pin_nested_witness"].is_null()));
        let connection=current_catalog(&db,false).unwrap();assert_eq!(connection.query_row("SELECT count(*) FROM provisional_independent_pin_events",[],|r|r.get::<_,i64>(0)).unwrap(),2);
        assert!(root.join("Suite/runtime/python.exe").is_file()&&root.join("Suite/renamed/python.exe").is_file());
        println!("REAL_NESTED_PIN_SCAN_RENAME_SCOPE_CONFLICT_RELEASE_PASS");
    }
    #[test]
    fn independent_pin_windows_existing_merge_refusal_original_entry_and_manual_data(){
        let t=tempfile::tempdir().unwrap();let db=t.path().join("db");fs::create_dir(&db).unwrap();crate::initialize(&db).unwrap();
        let c=QualificationCatalog::open(&db).unwrap();
        let mut ids=Vec::new();
        for name in ["First","Second"]{
            let dir=t.path().join(name);fs::create_dir(&dir).unwrap();let exe=dir.join("Demo.exe");fs::write(&exe,pe()).unwrap();
            let p=c.preview_manual_item(dir.to_str().unwrap(),false).unwrap();
            let a=c.add_manual_item(p["path"].as_str().unwrap(),false,p["selection_token"].as_str().unwrap(),name,"independent",p["expected_revision"].as_i64().unwrap()).unwrap();
            let id=a["candidate_id"].as_str().unwrap().to_owned();let p=c.preview_manual_entry(&id,exe.to_str().unwrap()).unwrap();
            c.confirm_manual_entry(&id,p["path"].as_str().unwrap(),p["selection_token"].as_str().unwrap(),p["expected_revision"].as_i64().unwrap()).unwrap();ids.push(id);
        }
        let a=&ids[0];let b=&ids[1];let edge=c.assign_same_software_merge(a,b,rev(&c)).unwrap()["relation_revision"].as_i64().unwrap();
        let epoch=rev(&c);assert!(c.pin_independent(a,epoch).is_err());assert_eq!(rev(&c),epoch);
        c.revoke_same_software_merge(edge,epoch).unwrap();
        let before=c.list_normal_roles().unwrap();let original=open_location::unique(&before["items"],"provisional_id",a).unwrap().clone();
        let p=c.pin_independent(a,rev(&c)).unwrap()["pin_revision"].as_i64().unwrap();let after=c.list_normal_roles().unwrap();let r=open_location::unique(&after["items"],"provisional_id",a).unwrap();
        assert_eq!(r["independent_pins"][0]["state"],"active");for field in ["manual_category","manual_name","manual_path","launch_choices"]{assert_eq!(r[field],original[field]);}
        assert!(c.assign_same_software_merge(a,b,rev(&c)).is_err());assert!(c.assign_exclusive_component(a,b,rev(&c)).is_err());assert!(c.assign_exclusive_component(b,a,rev(&c)).is_err());
        c.release_independent_pin(p,rev(&c)).unwrap();let restored=c.list_normal_roles().unwrap();let r=open_location::unique(&restored["items"],"provisional_id",a).unwrap();
        assert!(r["independent_pins"].is_null());for field in ["manual_category","manual_name","manual_path","launch_choices"]{assert_eq!(r[field],original[field]);}
        assert_eq!(restored["items"].as_array().unwrap().len(),2);
        let cx=current_catalog(&db,false).unwrap();assert_eq!(cx.query_row("SELECT count(*) FROM user_overrides",[],|r|r.get::<_,i64>(0)).unwrap(),0);
        assert_eq!(cx.query_row("SELECT count(*) FROM provisional_independent_pin_events",[],|r|r.get::<_,i64>(0)).unwrap(),2);drop(cx);
        // Do not permit an undo of the newest manual addition to orphan an
        // active independent lock with no visible item or release button.
        let bpin=c.pin_independent(b,rev(&c)).unwrap()["pin_revision"].as_i64().unwrap();
        let blocked=c.preview_recent_undo().unwrap();assert_eq!(blocked["available"],false);
        assert!(blocked["reason"].as_str().unwrap().contains("保持独立"));
        assert!(c.undo_recent_action(b,open_location::unique(&before["items"],"provisional_id",b).unwrap()["manual_created_revision"].as_i64().unwrap(),rev(&c)).is_err());
        c.release_independent_pin(bpin,rev(&c)).unwrap();let available=c.preview_recent_undo().unwrap();assert_eq!(available["available"],true);
        assert_eq!(available["candidate_id"].as_str(),Some(b.as_str()));
        println!("PIN_EXPLICIT_CONFLICT_AND_ORIGINAL_ENTRIES_PASS");
    }
}
