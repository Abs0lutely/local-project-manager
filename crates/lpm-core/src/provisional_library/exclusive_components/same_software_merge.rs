//! Two user-confirmed versions/locations of the same ordinary software.
//! Never reparent formal Asset rows, move files, or change launch preference.
use super::*;
const MERGE:&str="ordinary_same_software_merge_v1";
fn invalid()->crate::CoreError{err("ERR_VALIDATION","请选择两个不同的已登记软件位置。")}
fn conflict()->crate::CoreError{err("ERR_VALIDATION","软件位置重叠、身份或原类别有变，或已有配套/共享关系；请核对后再合并。")}
fn corrupt()->crate::CoreError{err("ERR_DB_INCOMPATIBLE","已保存的软件版本合并关系格式不符。")}
#[derive(Clone)]
struct Event{revision:i64,main:String,member:String,main_id:String,member_id:String,evidence:Value}

fn installation<'a>(row:&'a Value,hit:&Witness)->Option<&'a Value>{
    let a=&row["group_evidence"]["automatic_installed_classification"];let proof=&a["proof"];
    let directory=&proof["directory_identity"];
    if hit.identity[3]!=false||row["source_family"]!="software_names"||a["category"]!="installed"
        ||a["policy"]!=super::super::INSTALLED_POLICY||a["reason"]!=super::super::INSTALLED_VERIFIED
        ||a["relative_root"]!=row["relative_group_path"]||!a["basis_report_digest"].as_str().is_some_and(open_location::stable_id)
        ||!super::super::verified_installation_proof(proof,&row["root_identity"])
        ||directory["volume_id"]!=hit.identity[0]||directory["file_id"]!=hit.identity[2]
        ||directory["volume_instance"].as_str().and_then(super::super::manual_category::canonical_instance).as_deref()!=hit.identity[1].as_str()
    {return None}
    Some(proof)
}
fn software_role(row:&Value,hit:&Witness)->Option<&'static str>{
    if let Some(c)=row["manual_category"].as_str(){return (c=="independent").then_some("independent")}
    if let Some(c)=row["normal_effective_collection_category"].as_str(){return (c=="independent").then_some("independent")}
    if row["category"]=="independent"{return Some("independent")}
    if installation(row,hit).is_some(){return Some("installed")}
    None
}
fn eligible(row:&Value,hit:&Witness)->bool{
    software_role(row,hit).is_some()&&row["manual_ignored"]!=true&&row["cross_scope_conflict"]!=true
        &&row["automatic_component_role"].is_null()&&row["exclusive_component"].is_null()
        &&row["exclusive_components"].is_null()&&row["model_consumers"].is_null()
        &&row["referenced_models"].is_null()&&row["project_deliveries"].is_null()
}
fn norm(p:&str)->String{p.replace('\\',"/").split('/').filter(|v|!v.is_empty()).collect::<Vec<_>>().join("/").to_lowercase()}
fn overlap(a:&str,b:&str)->bool{
    let(a,b)=(norm(a),norm(b));
    a==b||a.strip_prefix(&b).is_some_and(|s|s.starts_with('/'))||b.strip_prefix(&a).is_some_and(|s|s.starts_with('/'))
}
fn metadata(row:&Value,hit:&Witness)->(Value,Value){
    installation(row,hit).map(|p|(p["version"].clone(),p["publisher"].clone())).unwrap_or((Value::Null,Value::Null))
}
fn publishers_match(a:&Value,b:&Value)->bool{
    a.is_null()||b.is_null()||a.as_str().zip(b.as_str()).is_some_and(|(a,b)|a.eq_ignore_ascii_case(b))
}
fn software_snapshot(row:&Value,hit:&Witness)->Value{
    let mut v=snapshot(row,&hit.identity,&hit.path);let(version,publisher)=metadata(row,hit);
    v["software_kind"]=json!(software_role(row,hit));
    v["version_source"]=if version.is_null(){Value::Null}else{json!("installed_registration")};
    v["known_version"]=version;v["known_publisher"]=publisher;
    v["manual_created_revision"]=row["manual_created_revision"].clone();
    v["entry_choices"]=json!(row["launch_choices"].as_array().cloned().unwrap_or_default());
    v
}
fn valid_text(v:&Value,limit:usize)->bool{v.as_str().is_some_and(|s|!s.is_empty()&&s.len()<=limit&&!s.chars().any(char::is_control))}
fn valid_evidence(v:&Value,k:&str,id:&str)->bool{
    valid_snapshot(v,k,id)&&matches!(v["software_kind"].as_str(),Some("installed"|"independent"))&&
        (v["manual_category"].is_null()||v["manual_category"]=="independent")&&
        (if v["source_family"]=="manual_items"{v["software_kind"]=="independent"&&v["manual_category"]=="independent"&&v["manual_created_revision"].as_i64().is_some_and(|r|r>0)}
         else{v["report_digest"].as_str().is_some_and(open_location::stable_id)&&v["manual_created_revision"].is_null()})&&
        (if v["known_version"].is_null(){v["version_source"].is_null()&&v["known_publisher"].is_null()}
         else{v["version_source"]=="installed_registration"&&valid_text(&v["known_version"],256)&&valid_text(&v["known_publisher"],256)&&v["identity"][3]==false})&&
        v["entry_choices"].as_array().is_some_and(|a|a.len()<=64&&a.iter().all(|e|{
            e["entry_id"].as_str().is_some_and(open_location::stable_id)&&matches!(e["source"].as_str(),Some("manual"|"automatic"))
            &&valid_text(&e["path"],32760)&&valid_text(&e["cwd"],32760)&&(e["custom_cwd"].is_null()||valid_text(&e["custom_cwd"],32760))
        }))
}
fn active(tx:&Transaction<'_>)->R<Vec<Event>>{
    let mut q=tx.prepare("SELECT revision,main_key,member_key,main_candidate_id,member_candidate_id,action,evidence_json
        FROM provisional_same_software_merge_events e WHERE NOT EXISTS(SELECT 1 FROM provisional_same_software_merge_events n
        WHERE n.main_key=e.main_key AND n.member_key=e.member_key AND n.revision>e.revision) ORDER BY revision")?;
    let mut it=q.query([])?;let mut out=Vec::new();let mut used=BTreeSet::new();
    while let Some(r)=it.next()?{
        let revision:i64=r.get(0)?;let main:String=r.get(1)?;let member:String=r.get(2)?;
        let main_id:String=r.get(3)?;let member_id:String=r.get(4)?;let action:String=r.get(5)?;
        let raw:String=r.get(6)?;let evidence:Value=serde_json::from_str(&raw).map_err(|_|corrupt())?;
        if revision<=0||!open_location::stable_id(&main)||!open_location::stable_id(&member)||main==member
            ||!open_location::stable_id(&main_id)||!open_location::stable_id(&member_id)||main_id==member_id
            ||evidence["format"]!=MERGE||evidence["user_confirmed"]!=true||evidence["same_product_verified"]!=false
            ||evidence["launch_preference_changed"]!=false
            ||!valid_evidence(&evidence["main"],&main,&main_id)||!valid_evidence(&evidence["member"],&member,&member_id)
            ||overlap(evidence["main"]["path"].as_str().ok_or_else(corrupt)?,evidence["member"]["path"].as_str().ok_or_else(corrupt)?)
            ||!publishers_match(&evidence["main"]["known_publisher"],&evidence["member"]["known_publisher"]){return Err(corrupt())}
        match action.as_str(){
            "assign"=>{if !used.insert(main.clone())||!used.insert(member.clone()){return Err(corrupt())}
                out.push(Event{revision,main,member,main_id,member_id,evidence});}
            "revoke"=>{},
            _=>return Err(corrupt()),
        }
    }
    Ok(out)
}
fn endpoint(items:&[Value],w:&[Option<Witness>],index:Option<usize>,saved:&Value)->Value{
    if let Some(i)=index{if let Some(hit)=&w[i]{return software_snapshot(&items[i],hit);}}
    saved.clone()
}
pub(super) fn project(tx:&Transaction<'_>,items:&mut [Value],w:&[Option<Witness>],map:&BTreeMap<String,Vec<usize>>)->R<()>{
    for(i,row)in items.iter_mut().enumerate(){
        if let Some(hit)=&w[i]{
            if unique_index(map,&key(&hit.identity))==Some(i)&&eligible(row,hit){
                row["software_merge_eligible"]=json!(true);
                let(version,publisher)=metadata(row,hit);
                row["software_merge_version"]=version;row["software_merge_publisher"]=publisher;
            }
        }
    }
    for e in active(tx)?{
        let mi=unique_index(map,&e.main);let si=unique_index(map,&e.member);
        let ok=mi.zip(si).is_some_and(|(m,s)|items[m]["software_merge_eligible"]==true&&items[s]["software_merge_eligible"]==true
            &&items[m]["manual_category"]==e.evidence["main"]["manual_category"]&&items[s]["manual_category"]==e.evidence["member"]["manual_category"]
            &&w[m].as_ref().zip(w[s].as_ref()).is_some_and(|(a,b)|!overlap(&a.path,&b.path))
            &&publishers_match(&items[m]["software_merge_publisher"],&items[s]["software_merge_publisher"]));
        let main=endpoint(items,w,mi,&e.evidence["main"]);let member=endpoint(items,w,si,&e.evidence["member"]);
        for(k,id,side)in[(&e.main,&e.main_id,"main"),(&e.member,&e.member_id,"member")]{
            for i in matching_indices(map,items,k,id){
                let row=&mut items[i];
                if row.get("software_merges").is_none(){row["software_merges"]=json!([]);}
                row["software_merges"].as_array_mut().ok_or_else(corrupt)?.push(json!({
                    "revision":e.revision,"state":if ok{"active"}else{"conflict"},"side":side,
                    "main_id":main["candidate_id"],"main_path":main["path"],"main_version":main["known_version"],
                    "member_id":member["candidate_id"],"member_path":member["path"],"member_version":member["known_version"],
                    "user_confirmed":true,"same_product_verified":false,"launch_preference_changed":false
                }));
                let o=row.as_object_mut().ok_or_else(corrupt)?;
                for field in ["software_merge_eligible","exclusive_owner_eligible","exclusive_child_eligible",
                    "model_consumer_eligible","model_reference_eligible","project_delivery_eligible"]{o.remove(field);}
            }
        }
    }
    Ok(())
}
fn write_event(tx:&Transaction<'_>,new:i64,e:&Event,action:&str)->R<()>{
    tx.execute("INSERT INTO provisional_same_software_merge_events VALUES(?1,?2,?3,?4,?5,?6,?7,strftime('%Y-%m-%dT%H:%M:%fZ','now'))",
        params![new,e.main,e.member,e.main_id,e.member_id,action,e.evidence.to_string()])?;
    if tx.execute("UPDATE catalog_meta SET global_revision=?1,updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE id=1 AND global_revision=?2",params![new,new-1])?!=1{return Err(stale())}
    Ok(())
}
impl QualificationCatalog{
    pub fn assign_same_software_merge(&self,main:&str,member:&str,expected:i64)->R<Value>{
        if !open_location::stable_id(main)||!open_location::stable_id(member)||main==member||expected<=0{return Err(invalid())}
        #[cfg(not(windows))]
        {let _=(main,member,expected);return Err(unavailable())}
        #[cfg(windows)]
        {
            self.ensure_current()?;let mut c=current_catalog(&self.data,true)?;let tx=c.transaction_with_behavior(TransactionBehavior::Immediate)?;
            migration::verify_path(&self.data,&self.guard)?;let next=revision(&tx,expected)?;
            let list=list_snapshot(&tx,true)?;let items=list["items"].as_array().ok_or_else(corrupt)?;
            let reports=list["reports"].as_array().ok_or_else(corrupt)?;
            let mi=items.iter().position(|r|r["provisional_id"]==main).ok_or_else(unavailable)?;
            let si=items.iter().position(|r|r["provisional_id"]==member).ok_or_else(unavailable)?;
            let(w,map)=witnesses(&tx,items,reports)?;let mw=w[mi].as_ref().ok_or_else(unavailable)?;let sw=w[si].as_ref().ok_or_else(unavailable)?;
            let mk=key(&mw.identity);let sk=key(&sw.identity);
            if mk==sk||overlap(&mw.path,&sw.path)||unique_index(&map,&mk)!=Some(mi)||unique_index(&map,&sk)!=Some(si)
                ||items[mi]["software_merge_eligible"]!=true||items[si]["software_merge_eligible"]!=true
                ||!publishers_match(&items[mi]["software_merge_publisher"],&items[si]["software_merge_publisher"])
                ||active(&tx)?.iter().any(|e|e.main==mk||e.main==sk||e.member==mk||e.member==sk){return Err(conflict())}
            let ml=pin(mw)?;let sl=pin(sw)?;
            let e=Event{revision:next,main:mk,member:sk,main_id:main.into(),member_id:member.into(),
                evidence:json!({"format":MERGE,"user_confirmed":true,"same_product_verified":false,"launch_preference_changed":false,
                    "main":software_snapshot(&items[mi],mw),"member":software_snapshot(&items[si],sw)})};
            if !valid_evidence(&e.evidence["main"],&e.main,&e.main_id)||!valid_evidence(&e.evidence["member"],&e.member,&e.member_id)
                ||e.evidence.to_string().len()>163840{return Err(conflict())}
            write_event(&tx,next,&e,"assign")?;ml.recheck_volume().map_err(|_|stale())?;sl.recheck_volume().map_err(|_|stale())?;
            migration::verify_path(&self.data,&self.guard)?;tx.commit()?;
            Ok(json!({"saved":true,"relation_revision":next,"global_revision":next}))
        }
    }
    pub fn revoke_same_software_merge(&self,target:i64,expected:i64)->R<Value>{
        if target<=0||expected<target{return Err(invalid())}
        self.ensure_current()?;let mut c=current_catalog(&self.data,true)?;let tx=c.transaction_with_behavior(TransactionBehavior::Immediate)?;
        migration::verify_path(&self.data,&self.guard)?;let next=revision(&tx,expected)?;
        let e=active(&tx)?.into_iter().find(|e|e.revision==target).ok_or_else(stale)?;
        write_event(&tx,next,&e,"revoke")?;migration::verify_path(&self.data,&self.guard)?;tx.commit()?;
        Ok(json!({"revoked":true,"relation_revision":target,"global_revision":next}))
    }
}

#[cfg(test)]
mod tests{
    use super::*;
    #[cfg(windows)]
    fn pe()->Vec<u8>{
        let mut b=vec![0u8;512];b[..2].copy_from_slice(b"MZ");b[60..64].copy_from_slice(&64u32.to_le_bytes());
        b[64..68].copy_from_slice(b"PE\0\0");b[68..70].copy_from_slice(&0x8664u16.to_le_bytes());b[70..72].copy_from_slice(&1u16.to_le_bytes());
        b[84..86].copy_from_slice(&112u16.to_le_bytes());b[86..88].copy_from_slice(&0x22u16.to_le_bytes());b[88..90].copy_from_slice(&0x20bu16.to_le_bytes());
        b[156..158].copy_from_slice(&2u16.to_le_bytes());b
    }
    #[cfg(windows)]
    fn add(c:&QualificationCatalog,path:&std::path::Path,name:&str,category:&str,file:bool)->String{
        let p=c.preview_manual_item(path.to_str().unwrap(),file).unwrap();
        c.add_manual_item(p["path"].as_str().unwrap(),file,p["selection_token"].as_str().unwrap(),name,category,p["expected_revision"].as_i64().unwrap()).unwrap()["candidate_id"].as_str().unwrap().to_owned()
    }
    #[cfg(windows)]
    #[test]
    fn same_software_windows_two_dirs_original_entries_reopen_and_revoke(){
        use std::fs;
        let t=tempfile::tempdir().unwrap();let db=t.path().join("db");fs::create_dir(&db).unwrap();crate::initialize(&db).unwrap();
        let current=t.path().join("current");let backup=t.path().join("backup");let other=t.path().join("unrelated");let nested=current.join("nested");
        for dir in [&current,&backup,&other,&nested]{fs::create_dir_all(dir).unwrap();}
        let aexe=current.join("Fixture.exe");let bexe=backup.join("Fixture.exe");
        for f in [&aexe,&bexe]{fs::write(f,pe()).unwrap();}
        let model=t.path().join("model.gguf");fs::write(&model,b"fixture").unwrap();
        let c=QualificationCatalog::open(&db).unwrap();
        let a=add(&c,&current,"Fixture current","independent",false);let b=add(&c,&backup,"Fixture backup","independent",false);
        let other=add(&c,&other,"Different software","independent",false);let nested=add(&c,&nested,"Nested","independent",false);
        let m=add(&c,&model,"Model","model",true);
        let record=|id:&str,exe:&std::path::Path|{
            let p=c.preview_manual_entry(id,exe.to_str().unwrap()).unwrap();
            c.confirm_manual_entry(id,p["path"].as_str().unwrap(),p["selection_token"].as_str().unwrap(),p["expected_revision"].as_i64().unwrap()).unwrap()["launch_choices"].clone()
        };
        let ae=record(&a,&aexe);let be=record(&b,&bexe);
        let rev=|c:&QualificationCatalog|c.list_normal_roles().unwrap()["global_revision"].as_i64().unwrap();let r=rev(&c);
        assert!(c.assign_same_software_merge(&a,&a,r).is_err());assert!(c.assign_same_software_merge(&a,&nested,r).is_err());
        assert!(c.assign_same_software_merge(&a,&b,r-1).is_err());assert!(c.assign_same_software_merge(&a,&m,r).is_err());
        assert_eq!(rev(&c),r);
        let result=c.assign_same_software_merge(&a,&b,r).unwrap();let edge=result["relation_revision"].as_i64().unwrap();
        assert!(c.assign_same_software_merge(&a,&b,r+1).is_err());assert!(c.assign_same_software_merge(&other,&b,r+1).is_err());
        assert!(c.assign_exclusive_component(&b,&other,r+1).is_err());assert!(c.assign_shared_resource(&m,&a,r+1).is_err());
        drop(c);let c=QualificationCatalog::open(&db).unwrap();let v=c.list_normal_roles().unwrap();
        let row=|id:&str|open_location::unique(&v["items"],"provisional_id",id).unwrap();
        assert_eq!(v["items"].as_array().unwrap().len(),5);
        assert_eq!(row(&a)["software_merges"][0]["state"],"active");assert_eq!(row(&b)["software_merges"][0]["side"],"member");
        assert_eq!(row(&a)["software_merges"][0]["member_id"],b);assert!(row(&a)["software_merges"][0]["main_version"].is_null());
        assert_eq!(row(&a)["launch_choices"],ae);assert_eq!(row(&b)["launch_choices"],be);assert!(row(&other)["software_merges"].is_null());
        c.revoke_same_software_merge(edge,rev(&c)).unwrap();
        let restored=c.list_normal_roles().unwrap();
        assert!(restored["items"].as_array().unwrap().iter().all(|r|r["software_merges"].is_null()));
        for(id,entry)in[(&a,ae),(&b,be)]{let r=open_location::unique(&restored["items"],"provisional_id",id).unwrap();assert_eq!(r["manual_category"],"independent");assert_eq!(r["launch_choices"],entry);}
        // A file (one independent portable object) is also a valid deployment,
        // but a physical alias cannot become a second record or self-pair.
        let file=t.path().join("Single.exe");let alias=t.path().join("Alias.exe");fs::write(&file,pe()).unwrap();fs::hard_link(&file,&alias).unwrap();
        let single=add(&c,&file,"Fixture standalone version","independent",true);
        let observed=c.preview_manual_item(alias.to_str().unwrap(),true).unwrap();assert_eq!(observed["existing_id"],single);
        c.assign_same_software_merge(&a,&single,rev(&c)).unwrap();let q=c.list_normal_roles().unwrap();
        assert_eq!(open_location::unique(&q["items"],"provisional_id",&single).unwrap()["software_merges"][0]["state"],"active");
        let second=q["global_revision"].as_i64().unwrap();
        c.change_candidate_category(&single,"project",second).unwrap();let q=c.list_normal_roles().unwrap();
        assert_eq!(open_location::unique(&q["items"],"provisional_id",&single).unwrap()["software_merges"][0]["state"],"conflict");
        c.revoke_same_software_merge(second,rev(&c)).unwrap();
        let conn=current_catalog(&db,false).unwrap();assert_eq!(conn.query_row("SELECT count(*) FROM provisional_same_software_merge_events",[],|r|r.get::<_,i64>(0)).unwrap(),4);
        assert_eq!(conn.query_row("SELECT count(*) FROM provisional_manual_entrypoints",[],|r|r.get::<_,i64>(0)).unwrap(),2);
        assert_eq!(fs::read(&aexe).unwrap(),pe());assert_eq!(fs::read(&bexe).unwrap(),pe());
    }

    #[cfg(windows)]
    #[test]
    fn same_software_windows_same_identity_rescan_and_replacement(){
        use std::fs;
        let t=tempfile::tempdir().unwrap();let db=t.path().join("db");let root=t.path().join("tree");
        fs::create_dir(&db).unwrap();fs::create_dir(&root).unwrap();crate::initialize(&db).unwrap();
        let layout=|p:&std::path::Path|{fs::create_dir_all(p).unwrap();fs::write(p.join("Fixture.exe"),pe()).unwrap();};
        for dir in ["Current","Backup","Unrelated"]{layout(&root.join(dir));}
        let c=QualificationCatalog::open(&db).unwrap();
        let scan=||{
            let id=pandian_scanner::observe_item_identity(&root).unwrap();let drive=root.components().next().unwrap().as_os_str().to_string_lossy();
            let output=std::process::Command::new("mountvol.exe").arg(format!("{drive}\\")).arg("/L").output().unwrap();assert!(output.status.success());
            let instance=String::from_utf8_lossy(&output.stdout).trim().to_owned();
            let report=crate::shallow_project_preview::observe_expected_root_with_archives(&root,&id,&instance,&mut |_,_|{}).unwrap();c.save(&report).unwrap();
        };
        scan();let v=c.list_normal_roles().unwrap();
        let find=|v:&Value,name:&str|open_location::unique(&v["items"],"relative_group_path",name).unwrap()["provisional_id"].as_str().unwrap().to_owned();
        let a=find(&v,"Current");let b=find(&v,"Backup");let third=find(&v,"Unrelated");
        let r=|c:&QualificationCatalog|c.list_normal_roles().unwrap()["global_revision"].as_i64().unwrap();
        for id in [&a,&b,&third]{c.change_candidate_category(id,"independent",r(&c)).unwrap();}
        let e=c.assign_same_software_merge(&a,&b,r(&c)).unwrap()["relation_revision"].as_i64().unwrap();scan();
        let v=c.list_normal_roles().unwrap();assert_eq!(open_location::unique(&v["items"],"provisional_id",&a).unwrap()["software_merges"][0]["state"],"active");
        fs::rename(root.join("Backup"),t.path().join("retained-original")).unwrap();layout(&root.join("Backup"));scan();
        let current=c.list_normal_roles().unwrap();let fresh=find(&current,"Backup");
        c.change_candidate_category(&fresh,"independent",r(&c)).unwrap();let v=c.list_normal_roles().unwrap();
        assert_eq!(open_location::unique(&v["items"],"provisional_id",&a).unwrap()["software_merges"][0]["state"],"conflict");
        assert_eq!(open_location::unique(&v["items"],"provisional_id",&fresh).unwrap()["software_merges"][0]["state"],"conflict");
        assert!(open_location::unique(&v["items"],"provisional_id",&third).unwrap()["software_merges"].is_null());
        c.revoke_same_software_merge(e,r(&c)).unwrap();assert!(t.path().join("retained-original/Fixture.exe").is_file());
    }

    #[test]
    fn same_software_projection_conflicts_and_publisher_guard(){
        let d=tempfile::tempdir().unwrap();crate::initialize(d.path()).unwrap();
        let mut db=current_catalog(d.path(),true).unwrap();let tx=db.transaction().unwrap();
        let items:Vec<_>=(0..3).map(|i|json!({"source_family":"manual_items","provisional_id":format!("{i:064x}"),
            "manual_category":"independent","manual_created_revision":i+1})).collect();
        let w:Vec<_>=(0..3).map(|i|Some(Witness{identity:json!(["volume","instance",i.to_string(),i==1]),path:format!("/fixture/{i}/same")})).collect();
        let map:BTreeMap<_,_>=w.iter().enumerate().map(|(i,v)|(key(&v.as_ref().unwrap().identity),vec![i])).collect();
        let x=w[0].as_ref().unwrap();let y=w[1].as_ref().unwrap();
        let e=Event{revision:2,main:key(&x.identity),member:key(&y.identity),main_id:format!("{:064x}",0),member_id:format!("{:064x}",1),
            evidence:json!({"format":MERGE,"user_confirmed":true,"same_product_verified":false,"launch_preference_changed":false,
                "main":software_snapshot(&items[0],x),"member":software_snapshot(&items[1],y)})};
        write_event(&tx,2,&e,"assign").unwrap();
        let verify=|mut rows:Vec<Value>,m:&BTreeMap<String,Vec<usize>>,want:&str|{
            project(&tx,&mut rows,&w,m).unwrap();assert_eq!(rows.len(),3);
            assert_eq!(rows[0]["software_merges"][0]["state"],want);assert_eq!(rows[1]["software_merges"][0]["state"],want);
            assert!(rows[2]["software_merges"].is_null());
        };
        verify(items.clone(),&map,"active");
        let mut changed=items.clone();changed[1]["manual_category"]=json!("bundle");verify(changed,&map,"conflict");
        let mut changed=items.clone();changed[0]["exclusive_component"]=json!({});verify(changed,&map,"conflict");
        let mut missing=map.clone();missing.remove(&e.member);verify(items.clone(),&missing,"conflict");
        assert!(!publishers_match(&json!("Vendor A"),&json!("Vendor B")));assert!(publishers_match(&Value::Null,&json!("Vendor B")));
        assert!(overlap(r"D:\Software",r"d:\software\Tool.exe"));assert!(!overlap(r"D:\Software",r"E:\Software"));
    }
    #[cfg(windows)]
    #[test]
    #[ignore="explicit caller-owned isolated Windows portable test database and marker only"]
    fn same_software_seed_native_gui_fixture(){
        use std::{fs,path::PathBuf};
        let root=PathBuf::from(std::env::var_os("PANDIAN_SOFTWARE_GUI_FIXTURE_ROOT").expect("caller-owned qualification root"));
        assert_eq!(fs::read_to_string(root.join("software-fixture-only.marker")).unwrap(),"same-software fixture only\n");
        let db=root.join("portable-use/portable-data/m0-catalog");
        assert!(db.join("catalog.sqlite3").is_file());
        let fixture=root.join("software-version-fixture");assert!(!fixture.exists());fs::create_dir(&fixture).unwrap();
        let a=fixture.join("Demo current");let b=fixture.join("Demo backup");fs::create_dir(&a).unwrap();fs::create_dir(&b).unwrap();
        let ae=a.join("DemoFixture.exe");let be=b.join("DemoFixture.exe");
        for f in [&ae,&be]{fs::write(f,pe()).unwrap();}
        let c=QualificationCatalog::open(&db).unwrap();
        let a=add(&c,&a,"Demo Fixture current","independent",false);let b=add(&c,&b,"Demo Fixture backup","independent",false);
        let record=|id:&str,exe:&std::path::Path|{
            let p=c.preview_manual_entry(id,exe.to_str().unwrap()).unwrap();
            c.confirm_manual_entry(id,p["path"].as_str().unwrap(),p["selection_token"].as_str().unwrap(),p["expected_revision"].as_i64().unwrap()).unwrap()
        };
        let av=record(&a,&ae);let bv=record(&b,&be);
        let v=c.list_normal_roles().unwrap();
        assert_eq!(open_location::unique(&v["items"],"provisional_id",&a).unwrap()["software_merge_eligible"],true);
        assert_eq!(open_location::unique(&v["items"],"provisional_id",&b).unwrap()["software_merge_eligible"],true);
        let evidence=json!({"fixture_only":true,"never_executed":true,"main_id":a,"member_id":b,"main_path":ae.parent().unwrap(),"member_path":be.parent().unwrap(),"main_entry":av["launch_choices"],"member_entry":bv["launch_choices"],"revision":v["global_revision"]});
        fs::write(root.join("raw/software-gui-fixture.json"),serde_json::to_string_pretty(&evidence).unwrap()).unwrap();
        eprintln!("created two ordinary manual software fixtures and confirmed intended inert PE entries; no execution");
    }

}
