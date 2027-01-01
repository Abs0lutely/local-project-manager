//! User-attested exclusive ordinary-library ownership. Facts and previous
//! decisions remain append-only; no path name or location infers ownership.
use super::{current_catalog,digest,list_snapshot,manual_items,open_location,QualificationCatalog,R};
use crate::{err,migration};
use rusqlite::{params,Transaction,TransactionBehavior};
use serde_json::{json,Value};
use std::collections::{BTreeMap,BTreeSet};

mod shared_resources;
mod project_deliveries;
mod same_software_merge;
mod advice;
pub(crate) use advice::draft::list_item as ordinary_component_draft_item;
pub(super) mod independent_pin;
const FORMAT:&str="ordinary_exclusive_component_v1";
fn invalid()->crate::CoreError{err("ERR_VALIDATION","专属配套关系无效。请选择两个不同的已保存对象。")}
fn conflict()->crate::CoreError{err("ERR_VALIDATION","已有归属或身份冲突。请先撤回旧关系；一个配套对象只能属于一个主资源，不能嵌套或形成循环。")}
fn stale()->crate::CoreError{err("ERR_STALE_REVISION","项目库或对象已变化，请刷新后重新选择。")}
fn unavailable()->crate::CoreError{err("ERR_LOCATION_UNAVAILABLE","无法核对两个对象的本机物理身份；请更新盘点。")}
fn corrupt()->crate::CoreError{err("ERR_DB_INCOMPATIBLE","已保存的专属配套关系格式不符。")}
fn key(identity:&Value)->String{digest(json!([FORMAT,identity]).to_string().as_bytes())}
fn valid_identity(v:&Value)->bool{
    v.as_array().is_some_and(|a|a.len()==4 && a[..3].iter().all(|s|s.as_str().is_some_and(|s|!s.is_empty()&&s.len()<=256)) && a[3].is_boolean())
}
fn parent_role(row:&Value)->bool{
    if let Some(v)=row["manual_category"].as_str(){return matches!(v,"independent"|"project"|"bundle"|"resource")}
    if row["automatic_component_role"].is_object(){return false}
    if let Some(v)=row["normal_effective_collection_category"].as_str(){return matches!(v,"independent"|"project"|"bundle"|"resource")}
    matches!(row["category"].as_str(),Some("independent"|"project"|"bundle"|"resource"))
        ||row["group_evidence"]["automatic_classification"]["category"]=="project"
        ||row["automatic_rust_role"].is_object()||row["automatic_node_role"].is_object()||row["automatic_portable_role"].is_object()||row["portable_scope_source"].is_object()
        ||row["group_evidence"]["automatic_installed_classification"]["category"]=="installed"
}
fn child_role(row:&Value)->bool{
    !matches!(row["source_family"].as_str(),Some("model_files"|"archive_files"))
        &&!matches!(row["manual_category"].as_str(),Some("model"|"archive"))
}
fn snapshot(row:&Value,identity:&Value,path:&str)->Value{
    json!({"identity":identity,"candidate_id":row["provisional_id"],"path":path,
        "source_family":row["source_family"],"manual_category":row["manual_category"],"report_digest":row["last_report_digest"]})
}
fn valid_snapshot(v:&Value,k:&str,id:&str)->bool{
    valid_identity(&v["identity"])&&key(&v["identity"])==k&&v["candidate_id"]==id&&
        v["path"].as_str().is_some_and(|p|!p.is_empty()&&p.len()<=32760)&&
        v["source_family"].is_string()&&(v["manual_category"].is_null()||v["manual_category"].as_str().is_some_and(QualificationCatalog::valid_manual_category))&&
        (v["report_digest"].is_null()||v["report_digest"].as_str().is_some_and(open_location::stable_id))
}

#[derive(Clone)]
struct Event{revision:i64,child:String,parent:String,child_id:String,parent_id:String,evidence:Value}
fn active(tx:&Transaction<'_>)->R<Vec<Event>>{
    let mut q=tx.prepare("SELECT revision,child_key,parent_key,child_candidate_id,parent_candidate_id,action,evidence_json FROM provisional_exclusive_component_events e
        WHERE NOT EXISTS(SELECT 1 FROM provisional_exclusive_component_events n WHERE n.child_key=e.child_key AND n.revision>e.revision) ORDER BY revision")?;
    let mut rs=q.query([])?;let mut out=Vec::new();
    while let Some(r)=rs.next()?{
        let rev:i64=r.get(0)?;let child:String=r.get(1)?;let parent:String=r.get(2)?;let child_id:String=r.get(3)?;let parent_id:String=r.get(4)?;
        let action:String=r.get(5)?;let raw:String=r.get(6)?;
        let evidence:Value=serde_json::from_str(&raw).map_err(|_|corrupt())?;
        if !open_location::stable_id(&child)||!open_location::stable_id(&parent)||child==parent||
            !open_location::stable_id(&child_id)||!open_location::stable_id(&parent_id)||child_id==parent_id||
            evidence["format"]!=FORMAT||evidence["user_confirmed"]!=true||evidence["execution_verified"]!=false||
            !valid_snapshot(&evidence["child"],&child,&child_id)||!valid_snapshot(&evidence["parent"],&parent,&parent_id){return Err(corrupt())}
        match action.as_str(){
            "assign"=>out.push(Event{revision:rev,child,parent,child_id,parent_id,evidence}),
            "revoke"=>{},
            _=>return Err(corrupt()),
        }
    }
    let children:BTreeSet<_>=out.iter().map(|e|&e.child).collect();
    // The currently supported relationship is one level; reject any inconsistent
    // stored graph rather than silently hide a cycle.
    if out.iter().any(|e|children.contains(&e.parent)){return Err(corrupt())}
    Ok(out)
}
struct Witness{identity:Value,path:String}
fn witnesses(tx:&Transaction<'_>,items:&[Value],reports:&[Value])->R<(Vec<Option<Witness>>,BTreeMap<String,Vec<usize>>)>{
    let mut reports_cache=BTreeMap::new();let mut list=Vec::with_capacity(items.len());let mut by_key=BTreeMap::<String,Vec<usize>>::new();
    for (i,row) in items.iter().enumerate(){
        let physical=manual_items::candidate_key(tx,row,reports,&mut reports_cache)?;
        let path=manual_items::candidate_path(row,reports);
        let witness=physical.zip(path).and_then(|(identity,path)|valid_identity(&identity).then_some(Witness{identity,path}));
        if let Some(v)=&witness{by_key.entry(key(&v.identity)).or_default().push(i);}
        list.push(witness);
    }
    Ok((list,by_key))
}
fn unique_index(map:&BTreeMap<String,Vec<usize>>,k:&str)->Option<usize>{
    let a=map.get(k)?;(a.len()==1).then(||a[0])
}
fn row_ref(items:&[Value],w:&[Option<Witness>],index:Option<usize>,saved:&Value)->Value{
    if let Some(i)=index{
        if let Some(hit)=&w[i]{return snapshot(&items[i],&hit.identity,&hit.path);}
    }
    saved.clone()
}
fn projected_edge(e:&Event,child:&Value,parent:&Value,state:&str)->Value{
    json!({"revision":e.revision,"state":state,"child_id":child["candidate_id"],"child_path":child["path"],
        "child_report":child["report_digest"],"owner_id":parent["candidate_id"],"owner_path":parent["path"],
        "owner_report":parent["report_digest"],"basis":"user_confirmed_exclusive_component","execution_verified":false})
}
fn matching_indices(map:&BTreeMap<String,Vec<usize>>,items:&[Value],key:&str,saved_id:&str)->Vec<usize>{
    let mut indices=map.get(key).cloned().unwrap_or_default();
    // Preserve a visible warning if an observation ID now points to a replaced
    // physical item. Never hide that new item or bind the old relationship to it.
    if indices.is_empty(){indices.extend(items.iter().enumerate().filter_map(|(i,r)|(r["provisional_id"]==saved_id).then_some(i)));}
    indices
}
pub(super) fn project(tx:&Transaction<'_>,items:&mut [Value],reports:&[Value])->R<()>{
    let events=active(tx)?;
    let (w,map)=witnesses(tx,items,reports)?;
    let child_keys:BTreeSet<_>=events.iter().map(|e|&e.child).collect();
    let parent_keys:BTreeSet<_>=events.iter().map(|e|&e.parent).collect();
    for (i,row) in items.iter_mut().enumerate(){
        if let Some(hit)=&w[i]{
            let k=key(&hit.identity);
            if unique_index(&map,&k)==Some(i)&&row["manual_ignored"]!=true&&row["cross_scope_conflict"]!=true {
                if child_role(row)&&!child_keys.contains(&k)&&!parent_keys.contains(&k){row["exclusive_child_eligible"]=json!(true);}
                if !child_keys.contains(&k)&&parent_role(row)&&hit.identity[3]==false{row["exclusive_owner_eligible"]=json!(true);}
            }
        }
    }
    for e in &events{
        let ci=unique_index(&map,&e.child);
        let pi=unique_index(&map,&e.parent);
        let ok=ci.zip(pi).is_some_and(|(c,p)|{
            let (c,p)=(&items[c],&items[p]);
            c["manual_ignored"]!=true&&p["manual_ignored"]!=true&&c["cross_scope_conflict"]!=true&&p["cross_scope_conflict"]!=true
                &&c["manual_category"]==e.evidence["child"]["manual_category"]&&p["manual_category"]==e.evidence["parent"]["manual_category"]
                &&child_role(c)&&parent_role(p)
        });
        let child=row_ref(items,&w,ci,&e.evidence["child"]);let parent=row_ref(items,&w,pi,&e.evidence["parent"]);
        let edge=projected_edge(e,&child,&parent,if ok{"active"}else{"conflict"});
        for i in matching_indices(&map,items,&e.child,&e.child_id){
            items[i]["exclusive_component"]=edge.clone();
        }
        for i in matching_indices(&map,items,&e.parent,&e.parent_id){
            if items[i].get("exclusive_components").is_none(){items[i]["exclusive_components"]=json!([]);}
            items[i]["exclusive_components"].as_array_mut().ok_or_else(corrupt)?.push(edge.clone());
        }
    }
    shared_resources::project(tx,items,&w,&map)?;
    project_deliveries::project(tx,items,&w,&map)?;
    same_software_merge::project(tx,items,&w,&map)?;
    independent_pin::project(tx,items,&w,&map)
}
#[cfg(windows)]
fn pin(v:&Witness)->R<pandian_m1_scopes::RootLease>{
    let file=v.identity[3].as_bool().ok_or_else(unavailable)?;
    let (lease,leaf)=pandian_m1_scopes::lease_for_browse(&v.path,file).map_err(|_|unavailable())?;
    let instance=leaf.identity.volume_instance.as_deref().and_then(super::manual_category::canonical_instance).ok_or_else(unavailable)?;
    if !leaf.path.eq_ignore_ascii_case(&v.path)||json!([leaf.identity.volume_id,instance,leaf.identity.file_id,file])!=v.identity{return Err(stale())}
    lease.recheck_volume().map_err(|_|stale())?;Ok(lease)
}
fn revision(tx:&Transaction<'_>,expected:i64)->R<i64>{
    let old:i64=tx.query_row("SELECT global_revision FROM catalog_meta WHERE id=1",[],|r|r.get(0))?;
    if old!=expected{return Err(stale())}old.checked_add(1).ok_or_else(corrupt)
}
fn write_event(tx:&Transaction<'_>,new:i64,e:&Event,action:&str)->R<()>{
    tx.execute("INSERT INTO provisional_exclusive_component_events VALUES(?1,?2,?3,?4,?5,?6,?7,strftime('%Y-%m-%dT%H:%M:%fZ','now'))",
        params![new,e.child,e.parent,e.child_id,e.parent_id,action,e.evidence.to_string()])?;
    if tx.execute("UPDATE catalog_meta SET global_revision=?1,updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE id=1 AND global_revision=?2",params![new,new-1])?!=1{return Err(stale())}
    Ok(())
}
impl QualificationCatalog{
    pub fn assign_exclusive_component(&self,child:&str,parent:&str,expected:i64)->R<Value>{
        if !open_location::stable_id(child)||!open_location::stable_id(parent)||child==parent||expected<=0{return Err(invalid())}
        #[cfg(not(windows))]
        {let _=(child,parent,expected);return Err(unavailable())}
        #[cfg(windows)]
        {
            self.ensure_current()?;let mut c=current_catalog(&self.data,true)?;let tx=c.transaction_with_behavior(TransactionBehavior::Immediate)?;
            migration::verify_path(&self.data,&self.guard)?;let next=revision(&tx,expected)?;
            let list=list_snapshot(&tx,true)?;
            let items=list["items"].as_array().ok_or_else(corrupt)?;let reports=list["reports"].as_array().ok_or_else(corrupt)?;
            let cidx=items.iter().position(|r|r["provisional_id"]==child).ok_or_else(unavailable)?;
            let pidx=items.iter().position(|r|r["provisional_id"]==parent).ok_or_else(unavailable)?;
            let (w,map)=witnesses(&tx,items,reports)?;
            let cw=w[cidx].as_ref().ok_or_else(unavailable)?;let pw=w[pidx].as_ref().ok_or_else(unavailable)?;
            let ck=key(&cw.identity);let pk=key(&pw.identity);
            if ck==pk||unique_index(&map,&ck)!=Some(cidx)||unique_index(&map,&pk)!=Some(pidx)
                ||items[cidx]["exclusive_child_eligible"]!=true||items[pidx]["exclusive_owner_eligible"]!=true{return Err(conflict())}
            let old=active(&tx)?;
            if old.iter().any(|e|e.child==ck||e.parent==ck||e.child==pk){return Err(conflict())}
            let cl=pin(cw)?;let pl=pin(pw)?;
            let e=Event{revision:next,child:ck,parent:pk,child_id:child.into(),parent_id:parent.into(),
                evidence:json!({"format":FORMAT,"user_confirmed":true,"execution_verified":false,
                    "child":snapshot(&items[cidx],&cw.identity,&cw.path),"parent":snapshot(&items[pidx],&pw.identity,&pw.path)})};
            write_event(&tx,next,&e,"assign")?;
            cl.recheck_volume().map_err(|_|stale())?;pl.recheck_volume().map_err(|_|stale())?;
            migration::verify_path(&self.data,&self.guard)?;tx.commit()?;
            Ok(json!({"saved":true,"relation_revision":next,"global_revision":next}))
        }
    }
    pub fn revoke_exclusive_component(&self,target:i64,expected:i64)->R<Value>{
        if target<=0||expected<target{return Err(invalid())}
        self.ensure_current()?;let mut c=current_catalog(&self.data,true)?;let tx=c.transaction_with_behavior(TransactionBehavior::Immediate)?;
        migration::verify_path(&self.data,&self.guard)?;let next=revision(&tx,expected)?;
        let e=active(&tx)?.into_iter().find(|e|e.revision==target).ok_or_else(stale)?;
        write_event(&tx,next,&e,"revoke")?;migration::verify_path(&self.data,&self.guard)?;tx.commit()?;
        Ok(json!({"revoked":true,"relation_revision":target,"global_revision":next}))
    }
}

#[cfg(all(test,windows))]
mod tests{
    use super::*;use std::{fs,path::Path};
    fn add(c:&QualificationCatalog,p:&Path,file:bool,name:&str,cat:&str)->String{
        let v=c.preview_manual_item(p.to_str().unwrap(),file).unwrap();assert_eq!(v["status"],"ready");
        let x=c.add_manual_item(p.to_str().unwrap(),file,v["selection_token"].as_str().unwrap(),name,cat,v["expected_revision"].as_i64().unwrap()).unwrap();
        x["candidate_id"].as_str().unwrap().into()
    }
    fn row<'a>(v:&'a Value,id:&str)->&'a Value{open_location::unique(&v["items"],"provisional_id",id).unwrap()}
    fn rev(v:&Value)->i64{v["global_revision"].as_i64().unwrap()}
    #[test]
    fn exclusive_component_real_windows_decisions_reopen_conflicts_and_revoke(){
        let t=tempfile::tempdir().unwrap();let data=t.path().join("db");let root=t.path().join("tree");
        fs::create_dir(&data).unwrap();fs::create_dir(&root).unwrap();crate::initialize(&data).unwrap();
        for name in ["owner","child","other","same_name"]{fs::create_dir(root.join(name)).unwrap();}
        fs::write(root.join("child/marker.txt"),b"keep").unwrap();
        let c=QualificationCatalog::open(&data).unwrap();
        let owner=add(&c,&root.join("owner"),false,"Owner","bundle");
        let child=add(&c,&root.join("child"),false,"Bridge","project");
        let other=add(&c,&root.join("other"),false,"Other","project");
        let unrelated=add(&c,&root.join("same_name"),false,"Bridge","project");
        let list=c.list_normal_roles().unwrap();let r=rev(&list);
        assert!(row(&list,&child).get("exclusive_component").is_none());
        assert_eq!(row(&list,&owner)["exclusive_owner_eligible"],true);
        assert!(c.assign_exclusive_component(&child,&child,r).is_err());
        assert!(c.assign_exclusive_component(&child,&owner,r-1).is_err());
        assert_eq!(rev(&c.list_normal_roles().unwrap()),r);
        let assigned=c.assign_exclusive_component(&child,&owner,r).unwrap();let relation=assigned["relation_revision"].as_i64().unwrap();
        let list=c.list_normal_roles().unwrap();assert_eq!(row(&list,&child)["exclusive_component"]["state"],"active");
        assert_eq!(row(&list,&owner)["exclusive_components"][0]["child_id"],child);
        assert_eq!(row(&list,&child)["manual_category"],"project");assert_eq!(row(&list,&other)["manual_category"],"project");
        assert!(row(&list,&unrelated).get("exclusive_component").is_none());
        assert!(c.assign_exclusive_component(&child,&other,rev(&list)).is_err());
        assert!(c.assign_exclusive_component(&owner,&child,rev(&list)).is_err());
        assert!(c.assign_exclusive_component(&other,&child,rev(&list)).is_err());
        assert!(c.assign_exclusive_component(&owner,&other,rev(&list)).is_err());
        assert!(c.launch_candidate(&child).is_err());
        drop(c);let c=QualificationCatalog::open(&data).unwrap();let list=c.list_normal_roles().unwrap();
        assert_eq!(row(&list,&child)["exclusive_component"]["state"],"active");
        let edit=c.change_candidate_category(&child,"independent",rev(&list)).unwrap();
        let list=c.list_normal_roles().unwrap();assert_eq!(rev(&list),rev(&edit));
        assert_eq!(row(&list,&child)["exclusive_component"]["state"],"conflict");
        assert_eq!(row(&list,&child)["manual_category"],"independent");
        let revoked=c.revoke_exclusive_component(relation,rev(&list)).unwrap();
        let list=c.list_normal_roles().unwrap();assert_eq!(rev(&list),rev(&revoked));
        assert!(row(&list,&child).get("exclusive_component").is_none());assert_eq!(row(&list,&child)["manual_category"],"independent");
        assert!(row(&list,&owner).get("exclusive_components").is_none());
        assert!(c.revoke_exclusive_component(relation,rev(&list)).is_err());
        // Same physical file reached using a hard link can only yield its same candidate;
        // it cannot become a second endpoint or be attached to itself.
        let a=root.join("original.txt");let b=root.join("alias.txt");fs::write(&a,b"same").unwrap();fs::hard_link(&a,&b).unwrap();
        let f=add(&c,&a,true,"One file","resource");
        let dup=c.preview_manual_item(b.to_str().unwrap(),true).unwrap();assert_eq!(dup["existing_id"],f);
        assert!(c.assign_exclusive_component(&f,&f,rev(&c.list_normal_roles().unwrap())).is_err());
        assert_eq!(fs::read(root.join("child/marker.txt")).unwrap(),b"keep");
        let conn=current_catalog(&data,false).unwrap();
        assert_eq!(conn.query_row("SELECT count(*) FROM provisional_exclusive_component_events",[],|r|r.get::<_,i64>(0)).unwrap(),2);
        assert_eq!(conn.query_row("SELECT count(*) FROM provisional_manual_item_decisions",[],|r|r.get::<_,i64>(0)).unwrap(),1);
        eprintln!("exclusive relationship survived reopen; rejected self, alias, existing owner, reverse/nested links; category conflict visible; revoke appended; real fixture marker intact");
    }
}
