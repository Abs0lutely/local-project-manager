//! One user-confirmed software project and one website delivery. Neither
//! observation nor the underlying file is moved, merged or rewritten.
use super::*;
const DELIVERY:&str="ordinary_project_delivery_v1";
fn invalid()->crate::CoreError{err("ERR_VALIDATION","请选择两个不同的已有开发项目。")}
fn conflict()->crate::CoreError{err("ERR_VALIDATION","交付物身份、项目类别或已有配套/共享关系冲突；请先核对或撤回旧关系。")}
fn corrupt()->crate::CoreError{err("ERR_DB_INCOMPATIBLE","已保存的项目交付关系格式不符。")}
#[derive(Clone)]
struct Event{revision:i64,main:String,website:String,main_id:String,website_id:String,evidence:Value}

fn project_role(row:&Value)->bool{
    if let Some(v)=row["manual_category"].as_str(){return v=="project"}
    if let Some(v)=row["normal_effective_collection_category"].as_str(){return v=="project"}
    if row["automatic_component_role"].is_object()
        ||row["group_evidence"]["automatic_installed_classification"]["category"]=="installed"{return false}
    row["category"]=="project"||row["group_evidence"]["automatic_classification"]["category"]=="project"
        ||row["automatic_rust_role"].is_object()||row["automatic_node_role"].is_object()
}
fn eligible(row:&Value,hit:&Witness)->bool{
    hit.identity[3]==false&&project_role(row)&&row["manual_ignored"]!=true&&row["cross_scope_conflict"]!=true
        &&row["automatic_component_role"].is_null()&&row["exclusive_component"].is_null()
        &&row["exclusive_components"].is_null()&&row["model_consumers"].is_null()&&row["referenced_models"].is_null()
}
fn evidence_snapshot(row:&Value,hit:&Witness)->Value{
    let mut v=snapshot(row,&hit.identity,&hit.path);
    v["project_basis"]=json!(if row["manual_category"]=="project"{"manual_category"}else{"project_observation"});
    v["manual_created_revision"]=row["manual_created_revision"].clone();
    v
}
fn valid_evidence(v:&Value,k:&str,id:&str)->bool{
    valid_snapshot(v,k,id)&&v["identity"][3]==false
        &&match v["project_basis"].as_str(){
            Some("manual_category")=>v["manual_category"]=="project"
                &&if v["source_family"]=="manual_items"{v["manual_created_revision"].as_i64().is_some_and(|r|r>0)}
                    else{v["report_digest"].as_str().is_some_and(open_location::stable_id)&&v["manual_created_revision"].is_null()},
            Some("project_observation")=>v["manual_category"].is_null()&&v["report_digest"].as_str().is_some_and(open_location::stable_id)&&v["manual_created_revision"].is_null(),
            _=>false,
        }
}
fn active(tx:&Transaction<'_>)->R<Vec<Event>>{
    let mut q=tx.prepare("SELECT revision,main_key,website_key,main_candidate_id,website_candidate_id,action,evidence_json
        FROM provisional_project_delivery_events e WHERE NOT EXISTS(SELECT 1 FROM provisional_project_delivery_events n
        WHERE n.main_key=e.main_key AND n.website_key=e.website_key AND n.revision>e.revision) ORDER BY revision")?;
    let mut rs=q.query([])?;let mut out=Vec::new();let mut used=BTreeSet::new();
    while let Some(r)=rs.next()?{
        let revision:i64=r.get(0)?;let main:String=r.get(1)?;let website:String=r.get(2)?;
        let main_id:String=r.get(3)?;let website_id:String=r.get(4)?;let action:String=r.get(5)?;
        let raw:String=r.get(6)?;let evidence:Value=serde_json::from_str(&raw).map_err(|_|corrupt())?;
        if revision<=0||!open_location::stable_id(&main)||!open_location::stable_id(&website)||main==website
            ||!open_location::stable_id(&main_id)||!open_location::stable_id(&website_id)||main_id==website_id
            ||evidence["format"]!=DELIVERY||evidence["user_confirmed"]!=true||evidence["delivery_verified"]!=false
            ||!valid_evidence(&evidence["main"],&main,&main_id)||!valid_evidence(&evidence["website"],&website,&website_id){return Err(corrupt())}
        match action.as_str(){
            "assign"=>{
                if !used.insert(main.clone())||!used.insert(website.clone()){return Err(corrupt())}
                out.push(Event{revision,main,website,main_id,website_id,evidence});
            }
            "revoke"=>{},
            _=>return Err(corrupt()),
        }
    }
    Ok(out)
}

pub(super) fn project(tx:&Transaction<'_>,items:&mut [Value],w:&[Option<Witness>],map:&BTreeMap<String,Vec<usize>>)->R<()>{
    for (i,r) in items.iter_mut().enumerate(){
        if let Some(hit)=&w[i]{
            if unique_index(map,&key(&hit.identity))==Some(i)&&eligible(r,hit){r["project_delivery_eligible"]=json!(true);}
        }
    }
    for e in active(tx)?{
        let mi=unique_index(map,&e.main);let wi=unique_index(map,&e.website);
        let ok=mi.zip(wi).is_some_and(|(m,s)|items[m]["project_delivery_eligible"]==true&&items[s]["project_delivery_eligible"]==true
            &&items[m]["manual_category"]==e.evidence["main"]["manual_category"]
            &&items[s]["manual_category"]==e.evidence["website"]["manual_category"]);
        let main=row_ref(items,w,mi,&e.evidence["main"]);let website=row_ref(items,w,wi,&e.evidence["website"]);
        // Both physical endpoints remain in the read snapshot. Only an active
        // website is excluded from ordinary project counts by presentation.
        for (k,id,side) in [(&e.main,&e.main_id,"main"),(&e.website,&e.website_id,"website")]{
            for i in matching_indices(map,items,k,id){
                let r=&mut items[i];
                if r.get("project_deliveries").is_none(){r["project_deliveries"]=json!([]);}
                r["project_deliveries"].as_array_mut().ok_or_else(corrupt)?.push(json!({
                    "revision":e.revision,"state":if ok{"active"}else{"conflict"},"side":side,
                    "main_id":main["candidate_id"],"main_path":main["path"],
                    "website_id":website["candidate_id"],"website_path":website["path"],
                    "user_confirmed":true,"delivery_verified":false
                }));
                let obj=r.as_object_mut().ok_or_else(corrupt)?;
                // Reserve both endpoints even when an older relation is now a
                // conflict. A second relation requires explicitly revoking it.
                for field in ["project_delivery_eligible","exclusive_owner_eligible","exclusive_child_eligible","model_consumer_eligible","model_reference_eligible"]{
                    obj.remove(field);
                }
            }
        }
    }
    Ok(())
}
fn write_event(tx:&Transaction<'_>,new:i64,e:&Event,action:&str)->R<()>{
    tx.execute("INSERT INTO provisional_project_delivery_events VALUES(?1,?2,?3,?4,?5,?6,?7,strftime('%Y-%m-%dT%H:%M:%fZ','now'))",
        params![new,e.main,e.website,e.main_id,e.website_id,action,e.evidence.to_string()])?;
    if tx.execute("UPDATE catalog_meta SET global_revision=?1,updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE id=1 AND global_revision=?2",params![new,new-1])?!=1{return Err(stale())}
    Ok(())
}
impl QualificationCatalog{
    pub fn assign_project_delivery(&self,main:&str,website:&str,expected:i64)->R<Value>{
        if !open_location::stable_id(main)||!open_location::stable_id(website)||main==website||expected<=0{return Err(invalid())}
        #[cfg(not(windows))]
        {let _=(main,website,expected);return Err(unavailable())}
        #[cfg(windows)]
        {
            self.ensure_current()?;let mut c=current_catalog(&self.data,true)?;let tx=c.transaction_with_behavior(TransactionBehavior::Immediate)?;
            migration::verify_path(&self.data,&self.guard)?;let next=revision(&tx,expected)?;
            let list=list_snapshot(&tx,true)?;let items=list["items"].as_array().ok_or_else(corrupt)?;
            let reports=list["reports"].as_array().ok_or_else(corrupt)?;
            let mi=items.iter().position(|r|r["provisional_id"]==main).ok_or_else(unavailable)?;
            let wi=items.iter().position(|r|r["provisional_id"]==website).ok_or_else(unavailable)?;
            let (w,map)=witnesses(&tx,items,reports)?;
            let mw=w[mi].as_ref().ok_or_else(unavailable)?;let ww=w[wi].as_ref().ok_or_else(unavailable)?;
            let mk=key(&mw.identity);let wk=key(&ww.identity);
            if mk==wk||unique_index(&map,&mk)!=Some(mi)||unique_index(&map,&wk)!=Some(wi)
                ||items[mi]["project_delivery_eligible"]!=true||items[wi]["project_delivery_eligible"]!=true
                ||active(&tx)?.iter().any(|e|e.main==mk||e.main==wk||e.website==mk||e.website==wk){return Err(conflict())}
            let ml=pin(mw)?;let wl=pin(ww)?;
            let e=Event{revision:next,main:mk,website:wk,main_id:main.into(),website_id:website.into(),
                evidence:json!({"format":DELIVERY,"user_confirmed":true,"delivery_verified":false,
                    "main":evidence_snapshot(&items[mi],mw),"website":evidence_snapshot(&items[wi],ww)})};
            if !valid_evidence(&e.evidence["main"],&e.main,&e.main_id)||!valid_evidence(&e.evidence["website"],&e.website,&e.website_id){return Err(conflict())}
            write_event(&tx,next,&e,"assign")?;
            ml.recheck_volume().map_err(|_|stale())?;wl.recheck_volume().map_err(|_|stale())?;
            migration::verify_path(&self.data,&self.guard)?;tx.commit()?;
            Ok(json!({"saved":true,"relation_revision":next,"global_revision":next}))
        }
    }
    pub fn revoke_project_delivery(&self,target:i64,expected:i64)->R<Value>{
        if target<=0||expected<target{return Err(invalid())}
        self.ensure_current()?;let mut c=current_catalog(&self.data,true)?;let tx=c.transaction_with_behavior(TransactionBehavior::Immediate)?;
        migration::verify_path(&self.data,&self.guard)?;let next=revision(&tx,expected)?;
        let e=active(&tx)?.into_iter().find(|e|e.revision==target).ok_or_else(stale)?;
        write_event(&tx,next,&e,"revoke")?;migration::verify_path(&self.data,&self.guard)?;tx.commit()?;
        Ok(json!({"revoked":true,"relation_revision":target,"global_revision":next}))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(windows)]
    #[test]
    fn project_delivery_windows_reopen_revoke_and_relationship_exclusion(){
        let d=tempfile::tempdir().unwrap();let db=d.path().join("db");std::fs::create_dir(&db).unwrap();crate::initialize(&db).unwrap();
        let c=QualificationCatalog::open(&db).unwrap();
        let add=|name:&str,path:&str,category:&str,file:bool|{
            let p=d.path().join(path);
            if file{std::fs::write(&p,b"fixture").unwrap()}else{std::fs::create_dir(&p).unwrap()}
            let p=p.to_str().unwrap();let v=c.preview_manual_item(p,file).unwrap();
            c.add_manual_item(p,file,v["selection_token"].as_str().unwrap(),name,category,v["expected_revision"].as_i64().unwrap())
                .unwrap()["candidate_id"].as_str().unwrap().to_owned()
        };
        let a=add("Software","software","project",false);let b=add("Website","website","project",false);
        let other=add("Website","unrelated","project",false);let sw=add("Tool","tool","independent",false);
        let model=add("Model","model.gguf","model",true);
        let rev=|c:&QualificationCatalog|c.list_normal_roles().unwrap()["global_revision"].as_i64().unwrap();
        let v=rev(&c);
        assert!(c.assign_project_delivery(&a,&a,v).is_err());
        assert!(c.assign_project_delivery(&a,&sw,v).is_err());
        assert!(c.assign_project_delivery(&a,&b,v-1).is_err());assert_eq!(rev(&c),v);
        let result=c.assign_project_delivery(&a,&b,v).unwrap();let target=result["relation_revision"].as_i64().unwrap();
        assert!(c.assign_project_delivery(&a,&other,rev(&c)).is_err());assert!(c.assign_project_delivery(&other,&b,rev(&c)).is_err());
        assert!(c.assign_project_delivery(&a,&b,rev(&c)).is_err());
        assert!(c.assign_exclusive_component(&a,&other,rev(&c)).is_err());
        assert!(c.assign_shared_resource(&model,&b,rev(&c)).is_err());
        drop(c);let c=QualificationCatalog::open(&db).unwrap();let list=c.list_normal_roles().unwrap();
        let row=|id:&str|open_location::unique(&list["items"],"provisional_id",id).unwrap();
        assert_eq!(list["items"].as_array().unwrap().len(),5);
        assert_eq!(row(&a)["project_deliveries"][0]["side"],"main");assert_eq!(row(&a)["project_deliveries"][0]["state"],"active");
        assert_eq!(row(&b)["project_deliveries"][0]["side"],"website");assert_eq!(row(&b)["manual_category"],"project");
        assert!(row(&other)["project_deliveries"].is_null());
        assert_eq!(row(&a)["project_deliveries"][0]["website_id"],b);
        assert!(c.revoke_project_delivery(target,v).is_err());
        c.revoke_project_delivery(target,rev(&c)).unwrap();
        let view=c.list_normal_roles().unwrap();assert!(view["items"].as_array().unwrap().iter().all(|r|r["project_deliveries"].is_null()));
        assert_eq!(open_location::unique(&view["items"],"provisional_id",&b).unwrap()["manual_category"],"project");
        let r=rev(&c);c.assign_exclusive_component(&other,&a,r).unwrap();
        assert!(c.assign_project_delivery(&a,&b,rev(&c)).is_err());
        c.assign_shared_resource(&model,&b,rev(&c)).unwrap();
        assert!(c.assign_project_delivery(&b,&other,rev(&c)).is_err());
        let conn=current_catalog(&db,false).unwrap();
        assert_eq!(conn.query_row("SELECT count(*) FROM provisional_project_delivery_events",[],|r|r.get::<_,i64>(0)).unwrap(),2);
        assert!(d.path().join("software").is_dir()&&d.path().join("website").is_dir());
    }


    #[cfg(windows)]
    #[test]
    fn project_delivery_windows_same_identity_rescan_and_replaced_directory(){
        use std::{fs,path::Path};
        let d=tempfile::tempdir().unwrap();let db=d.path().join("db");let root=d.path().join("tree");
        fs::create_dir(&db).unwrap();fs::create_dir(&root).unwrap();crate::initialize(&db).unwrap();
        let layout=|dir:&Path|{
            fs::create_dir_all(dir.join("src")).unwrap();
            fs::write(dir.join("package.json"),br#"{"name":"fixture-app","private":true,"main":"./src/index.js"}"#).unwrap();
            fs::write(dir.join("src/index.js"),b"export const fixture = 1;").unwrap();
        };
        for n in ["Software","Website","Third"]{layout(&root.join(n));}
        let c=QualificationCatalog::open(&db).unwrap();
        let scan=||{
            let id=pandian_scanner::observe_item_identity(&root).unwrap();
            let drive=root.components().next().unwrap().as_os_str().to_string_lossy();
            let output=std::process::Command::new("mountvol.exe").arg(format!("{drive}\\")).arg("/L").output().unwrap();
            assert!(output.status.success());let instance=String::from_utf8_lossy(&output.stdout).trim().to_owned();
            let mut report=crate::shallow_project_preview::observe_expected_root_with_archives(&root,&id,&instance,&mut |_,_|{}).unwrap();
            report.classify_node_projects(&root,&instance);c.save(&report).unwrap();
        };
        scan();let v=c.list_normal_roles().unwrap();
        let a=open_location::unique(&v["items"],"relative_group_path","Software").unwrap();
        let b=open_location::unique(&v["items"],"relative_group_path","Website").unwrap();
        assert_eq!(a["project_delivery_eligible"],true);assert_eq!(b["project_delivery_eligible"],true);
        let a=a["provisional_id"].as_str().unwrap().to_owned();let b=b["provisional_id"].as_str().unwrap().to_owned();
        let assign=c.assign_project_delivery(&a,&b,v["global_revision"].as_i64().unwrap()).unwrap();
        let edge=assign["relation_revision"].as_i64().unwrap();
        fs::write(root.join("Website/src/index.js"),b"export const fixture = 2;").unwrap();scan();
        let v=c.list_normal_roles().unwrap();
        assert_eq!(open_location::unique(&v["items"],"relative_group_path","Software").unwrap()["project_deliveries"][0]["state"],"active");
        assert_eq!(open_location::unique(&v["items"],"relative_group_path","Website").unwrap()["project_deliveries"][0]["state"],"active");
        let old=d.path().join("retained-original-website");fs::rename(root.join("Website"),&old).unwrap();layout(&root.join("Website"));scan();
        let v=c.list_normal_roles().unwrap();
        let current=open_location::unique(&v["items"],"relative_group_path","Website").unwrap();
        assert_eq!(current["project_deliveries"][0]["state"],"conflict");
        assert_eq!(open_location::unique(&v["items"],"relative_group_path","Software").unwrap()["project_deliveries"][0]["state"],"conflict");
        assert!(open_location::unique(&v["items"],"relative_group_path","Third").unwrap()["project_deliveries"].is_null());
        c.revoke_project_delivery(edge,v["global_revision"].as_i64().unwrap()).unwrap();
        assert!(c.list_normal_roles().unwrap()["items"].as_array().unwrap().iter().all(|r|r["project_deliveries"].is_null()));
        assert!(old.is_dir()&&root.join("Website").is_dir());
    }
    #[test]
    fn project_delivery_projection_conflicts_never_hide_replacement(){
        let d=tempfile::tempdir().unwrap();crate::initialize(d.path()).unwrap();
        let mut db=current_catalog(d.path(),true).unwrap();let tx=db.transaction().unwrap();
        let items:Vec<_>=(0..3).map(|i|json!({"source_family":"manual_items","provisional_id":format!("{i:064x}"),
            "manual_category":"project","manual_created_revision":i+1})).collect();
        let w:Vec<_>=(0..3).map(|i|Some(Witness{identity:json!(["volume","instance",i.to_string(),false]),path:format!("/fixture/{i}/same-name")})).collect();
        let map:BTreeMap<_,_>=w.iter().enumerate().map(|(i,v)|(key(&v.as_ref().unwrap().identity),vec![i])).collect();
        let x=w[0].as_ref().unwrap();let y=w[1].as_ref().unwrap();
        let e=Event{revision:2,main:key(&x.identity),website:key(&y.identity),main_id:format!("{:064x}",0),website_id:format!("{:064x}",1),
            evidence:json!({"format":DELIVERY,"user_confirmed":true,"delivery_verified":false,"main":evidence_snapshot(&items[0],x),"website":evidence_snapshot(&items[1],y)})};
        write_event(&tx,2,&e,"assign").unwrap();
        let verify=|mut rows:Vec<Value>,m:&BTreeMap<String,Vec<usize>>,want:&str|{
            project(&tx,&mut rows,&w,m).unwrap();assert_eq!(rows.len(),3);
            assert_eq!(rows[0]["project_deliveries"][0]["state"],want);
            assert_eq!(rows[1]["project_deliveries"][0]["state"],want);
            assert!(rows[2]["project_deliveries"].is_null());
        };
        verify(items.clone(),&map,"active");
        let mut changed=items.clone();changed[1]["manual_category"]=json!("independent");verify(changed,&map,"conflict");
        let mut missing=map.clone();missing.remove(&e.website);verify(items.clone(),&missing,"conflict");
        let mut alias=map.clone();alias.insert(e.website.clone(),vec![1,2]);
        let mut rows=items.clone();project(&tx,&mut rows,&w,&alias).unwrap();
        assert_eq!(rows[0]["project_deliveries"][0]["state"],"conflict");
        assert_eq!(rows[1]["project_deliveries"][0]["state"],"conflict");assert_eq!(rows[2]["project_deliveries"][0]["state"],"conflict");
    }
}
