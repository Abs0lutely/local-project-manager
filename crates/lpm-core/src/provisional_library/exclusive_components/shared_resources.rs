//! Explicit uses_resource links. A resource remains an ordinary visible file.
use super::*;
const REFERENCE:&str="ordinary_uses_resource_v1";
#[cfg(windows)]
fn conflict()->crate::CoreError{err("ERR_VALIDATION","模型引用已存在，或条目类别、物理身份或专属归属冲突。")}
fn invalid()->crate::CoreError{err("ERR_VALIDATION","请选择已有的模型文件和使用它的程序。")}
fn corrupt()->crate::CoreError{err("ERR_DB_INCOMPATIBLE","已保存的模型引用记录格式不符。")}
#[derive(Clone)]
struct Event{revision:i64,resource:String,consumer:String,resource_id:String,consumer_id:String,evidence:Value}
fn active(tx:&Transaction<'_>)->R<Vec<Event>>{
    let mut q=tx.prepare("SELECT revision,resource_key,consumer_key,resource_candidate_id,consumer_candidate_id,action,evidence_json FROM provisional_shared_resource_events e
        WHERE NOT EXISTS(SELECT 1 FROM provisional_shared_resource_events n WHERE n.resource_key=e.resource_key AND n.consumer_key=e.consumer_key AND n.revision>e.revision) ORDER BY revision")?;
    let mut rs=q.query([])?;let mut out=Vec::new();
    while let Some(r)=rs.next()?{
        let rev:i64=r.get(0)?;let resource:String=r.get(1)?;let consumer:String=r.get(2)?;let resource_id:String=r.get(3)?;let consumer_id:String=r.get(4)?;
        let action:String=r.get(5)?;let raw:String=r.get(6)?;
        let evidence:Value=serde_json::from_str(&raw).map_err(|_|corrupt())?;
        if !open_location::stable_id(&resource)||!open_location::stable_id(&consumer)||resource==consumer||
            !open_location::stable_id(&resource_id)||!open_location::stable_id(&consumer_id)||resource_id==consumer_id||
            evidence["format"]!=REFERENCE||evidence["user_confirmed"]!=true||evidence["runtime_verified"]!=false||
            !valid_snapshot(&evidence["resource"],&resource,&resource_id)||!valid_snapshot(&evidence["consumer"],&consumer,&consumer_id){return Err(corrupt())}
        match action.as_str(){
            "assign"=>out.push(Event{revision:rev,resource,consumer,resource_id,consumer_id,evidence}),
            "revoke"=>{},
            _=>return Err(corrupt()),
        }
    }
    Ok(out)
}
pub(super) fn project(tx:&Transaction<'_>,items:&mut [Value],w:&[Option<Witness>],map:&BTreeMap<String,Vec<usize>>)->R<()>{
    for (i,r) in items.iter_mut().enumerate(){
        let Some(hit)=&w[i] else{continue};
        if unique_index(map,&key(&hit.identity))!=Some(i)||r["manual_ignored"]==true||r["cross_scope_conflict"]==true
            ||r["exclusive_component"].is_object()||r["automatic_component_role"].is_object(){continue}
        let category=r["manual_category"].as_str().or_else(||r["normal_effective_collection_category"].as_str()).or_else(||r["category"].as_str());
        if category==Some("model")&&hit.identity[3]==true&&r.get("exclusive_components").is_none(){
            r["model_reference_eligible"]=json!(true);
        }else if parent_role(r)&&category!=Some("resource")
            &&(hit.identity[3]==false||(r["source_family"]=="manual_items"&&category==Some("independent"))){
            r["model_consumer_eligible"]=json!(true);
        }
    }
    for e in active(tx)?{
        let ri=unique_index(map,&e.resource);
        let ci=unique_index(map,&e.consumer);
        let ok=ri.zip(ci).is_some_and(|(r,c)|items[r]["model_reference_eligible"]==true&&items[c]["model_consumer_eligible"]==true
            &&items[r]["manual_category"]==e.evidence["resource"]["manual_category"]
            &&items[c]["manual_category"]==e.evidence["consumer"]["manual_category"]);
        let resource=row_ref(items,w,ri,&e.evidence["resource"]);
        let consumer=row_ref(items,w,ci,&e.evidence["consumer"]);
        let edge=json!({"revision":e.revision,"state":if ok{"active"}else{"conflict"},
            "resource_id":resource["candidate_id"],"resource_path":resource["path"],
            "consumer_id":consumer["candidate_id"],"consumer_path":consumer["path"],
            "runtime_verified":false,"user_confirmed":true});
        for (k,id,field) in [(&e.resource,&e.resource_id,"model_consumers"),(&e.consumer,&e.consumer_id,"referenced_models")]{
            for i in matching_indices(map,items,k,id){
                let row=&mut items[i];
                if row.get(field).is_none(){row[field]=json!([]);}
                row[field].as_array_mut().ok_or_else(corrupt)?.push(edge.clone());
                let obj=row.as_object_mut().ok_or_else(corrupt)?;
                obj.remove("exclusive_child_eligible");
                if field=="model_consumers"{
                    obj.remove("exclusive_owner_eligible");
                    obj.remove("model_consumer_eligible");
                }else{
                    obj.remove("model_reference_eligible");
                }
            }
        }
    }
    Ok(())
}
fn write_event(tx:&Transaction<'_>,new:i64,e:&Event,action:&str)->R<()>{
    tx.execute("INSERT INTO provisional_shared_resource_events VALUES(?1,?2,?3,?4,?5,?6,?7,strftime('%Y-%m-%dT%H:%M:%fZ','now'))",
        params![new,e.resource,e.consumer,e.resource_id,e.consumer_id,action,e.evidence.to_string()])?;
    if tx.execute("UPDATE catalog_meta SET global_revision=?1,updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE id=1 AND global_revision=?2",params![new,new-1])?!=1{return Err(stale())}
    Ok(())
}
impl QualificationCatalog{
    pub fn assign_shared_resource(&self,resource:&str,consumer:&str,expected:i64)->R<Value>{
        if !open_location::stable_id(resource)||!open_location::stable_id(consumer)||resource==consumer||expected<=0{return Err(invalid())}
        #[cfg(not(windows))]
        {let _=(resource,consumer,expected);return Err(unavailable())}
        #[cfg(windows)]
        {
            self.ensure_current()?;let mut c=current_catalog(&self.data,true)?;let tx=c.transaction_with_behavior(TransactionBehavior::Immediate)?;
            migration::verify_path(&self.data,&self.guard)?;let next=revision(&tx,expected)?;
            let list=list_snapshot(&tx,true)?;
            let items=list["items"].as_array().ok_or_else(corrupt)?;let reports=list["reports"].as_array().ok_or_else(corrupt)?;
            let cidx=items.iter().position(|r|r["provisional_id"]==resource).ok_or_else(unavailable)?;
            let pidx=items.iter().position(|r|r["provisional_id"]==consumer).ok_or_else(unavailable)?;
            let (w,map)=witnesses(&tx,items,reports)?;
            let cw=w[cidx].as_ref().ok_or_else(unavailable)?;let pw=w[pidx].as_ref().ok_or_else(unavailable)?;
            let ck=key(&cw.identity);let pk=key(&pw.identity);
            if ck==pk||unique_index(&map,&ck)!=Some(cidx)||unique_index(&map,&pk)!=Some(pidx)
                ||items[cidx]["model_reference_eligible"]!=true||items[pidx]["model_consumer_eligible"]!=true
                ||active(&tx)?.iter().any(|e|e.resource==ck && e.consumer==pk){return Err(conflict())}
            let cl=pin(cw)?;let pl=pin(pw)?;
            let e=Event{revision:next,resource:ck,consumer:pk,resource_id:resource.into(),consumer_id:consumer.into(),
                evidence:json!({"format":REFERENCE,"user_confirmed":true,"runtime_verified":false,
                    "resource":snapshot(&items[cidx],&cw.identity,&cw.path),"consumer":snapshot(&items[pidx],&pw.identity,&pw.path)})};
            write_event(&tx,next,&e,"assign")?;
            cl.recheck_volume().map_err(|_|stale())?;pl.recheck_volume().map_err(|_|stale())?;
            migration::verify_path(&self.data,&self.guard)?;tx.commit()?;
            Ok(json!({"saved":true,"relation_revision":next,"global_revision":next}))
        }
    }
    pub fn revoke_shared_resource(&self,target:i64,expected:i64)->R<Value>{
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
    fn shared_resource_windows_physical_reopen(){
        let t=tempfile::tempdir().unwrap();
        let data=t.path().join("db");std::fs::create_dir(&data).unwrap();crate::initialize(&data).unwrap();
        let catalog=QualificationCatalog::open(&data).unwrap();
        let add=|name:&str,file:bool,role:&str|{
            let p=t.path().join(name);
            if file{std::fs::write(&p,b"same bytes").unwrap()}else{std::fs::create_dir(&p).unwrap()}
            let path=p.to_str().unwrap();
            let preview=catalog.preview_manual_item(path,file).unwrap();
            catalog.add_manual_item(path,file,preview["selection_token"].as_str().unwrap(),name,role,
                preview["expected_revision"].as_i64().unwrap()).unwrap()["candidate_id"].as_str().unwrap().to_owned()
        };
        let m=add("one.gguf",true,"model");let copy=add("two.gguf",true,"model");
        let a=add("A",false,"independent");let b=add("B",false,"bundle");
        let rev=catalog.list_normal_roles().unwrap()["global_revision"].as_i64().unwrap();
        catalog.assign_shared_resource(&m,&a,rev).unwrap();
        assert!(catalog.assign_shared_resource(&m,&a,rev+1).is_err());
        catalog.assign_shared_resource(&m,&b,rev+1).unwrap();
        assert!(catalog.assign_exclusive_component(&a,&b,rev+2).is_err());
        drop(catalog);
        let c=QualificationCatalog::open(&data).unwrap();
        let view=c.list_normal_roles().unwrap();
        let row=|id:&str|open_location::unique(&view["items"],"provisional_id",id).unwrap();
        assert_eq!(view["items"].as_array().unwrap().len(),4);
        assert_eq!(row(&m)["model_consumers"].as_array().unwrap().len(),2);
        assert!(row(&copy)["model_consumers"].is_null());
        for id in [&a,&b]{assert_eq!(row(id)["referenced_models"][0]["resource_id"],m);}
        c.revoke_shared_resource(rev+1,rev+2).unwrap();
        c.revoke_shared_resource(rev+2,rev+3).unwrap();
        assert!(c.list_normal_roles().unwrap()["items"].as_array().unwrap().iter().all(|r|r["model_consumers"].is_null()&&r["referenced_models"].is_null()));
    }
    #[test]
    fn shared_resource_pair_history_and_conflict(){
        let d=tempfile::tempdir().unwrap();
        crate::initialize(d.path()).unwrap();
        let mut db=current_catalog(d.path(),true).unwrap();
        let tx=db.transaction().unwrap();
        let items:Vec<_>=["model","independent","bundle","model"].iter().enumerate().map(|(i,role)|
            json!({"source_family":"manual_items","provisional_id":format!("{i:064x}"),"manual_category":role})).collect();
        let w:Vec<_>=(0..4).map(|i|Some(Witness{identity:json!(["vol","inst",i.to_string(),i==0||i==3]),path:format!("/fixture/{i}/same")})).collect();
        let map=w.iter().enumerate().map(|(i,v)|(key(&v.as_ref().unwrap().identity),vec![i])).collect();
        for i in [1,2] {
            let model=w[0].as_ref().unwrap();let program=w[i].as_ref().unwrap();
            let e=Event{revision:i as i64+1,resource:key(&model.identity),consumer:key(&program.identity),
                resource_id:format!("{:064x}",0),consumer_id:format!("{i:064x}"),
                evidence:json!({"format":REFERENCE,"user_confirmed":true,"runtime_verified":false,
                    "resource":snapshot(&items[0],&model.identity,&model.path),"consumer":snapshot(&items[i],&program.identity,&program.path)})};
            write_event(&tx,e.revision,&e,"assign").unwrap();
        }
        tx.commit().unwrap();drop(db);
        let check=|count:usize|{
            let mut db=current_catalog(d.path(),false).unwrap();
            let tx=db.transaction().unwrap();let mut view=items.clone();
            project(&tx,&mut view,&w,&map).unwrap();
            assert_eq!(view.len(),4);
            assert_eq!(view[0]["model_consumers"].as_array().map_or(0,Vec::len),count);
            assert!(view[3]["model_consumers"].is_null());
            assert_eq!(view[1]["referenced_models"].is_array(),count==2);
            if count>0{
                assert_eq!(view[2]["referenced_models"][0]["state"],"active");
                let mut conflict=items.clone();conflict[2]["exclusive_component"]=json!({});
                project(&tx,&mut conflict,&w,&map).unwrap();
                assert_eq!(conflict[2]["referenced_models"][0]["state"],"conflict");
                let mut replaced=map.clone();replaced.remove(&key(&w[0].as_ref().unwrap().identity));
                let mut new_view=items.clone();project(&tx,&mut new_view,&w,&replaced).unwrap();
                assert_eq!(new_view[2]["referenced_models"][0]["state"],"conflict");
            }
        };
        check(2);
        let c=QualificationCatalog::open(d.path()).unwrap();
        assert!(c.revoke_shared_resource(2,2).is_err());
        c.revoke_shared_resource(2,3).unwrap();check(1);
        assert!(c.revoke_shared_resource(2,4).is_err());
        c.revoke_shared_resource(3,4).unwrap();check(0);
        let db=current_catalog(d.path(),false).unwrap();
        assert_eq!(db.query_row("SELECT count(*) FROM provisional_shared_resource_events",[],|r|r.get::<_,i64>(0)).unwrap(),4);
    }
}
