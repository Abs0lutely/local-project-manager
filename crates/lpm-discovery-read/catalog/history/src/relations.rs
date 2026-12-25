use super::*;
pub fn persist(t:&Connection,k:&str,n:i64,items:&[V],obs:&BTreeMap<&str,&V>)->R<()>{
 let mut edges=BTreeSet::new();
 for edge in items{
  let source=field(edge,"source")?;let target=field(edge,"target")?;
  let kind=field(edge,"kind")?;let basis=field(edge,"basis")?;
  let (strength,expected)=match kind{
   "bundled_component"=>("declared_membership","installed_record_digest"),
   "references_tool"=>("declared_reference","declared_config_path"),
   "possible_companion"=>("advisory","matching_tool_distribution"),_=>return Err("unsupported evidence relation".into())};
  if expected!=basis||!rel(source)||!rel(target)||source==target{return Err("invalid relation contract".into())};
  let Some(s)=obs.get(source) else{return Err("relation source not observed".into())};
  let Some(p)=obs.get(target) else{return Err("relation target not observed".into())};
  if s["kind"]!="file"||p["kind"]!="directory"||!(target=="."||source.strip_prefix(target).is_some_and(|x|x.starts_with('/'))){return Err("no physical membership boundary".into())}
  let si=id(&s["identity"]);let pi=id(&p["identity"]);
  if si.is_empty()||pi.is_empty()||si!=id(&edge["source_identity"])||pi!=id(&edge["target_identity"]){continue}
  let parent:bool=t.query_row("SELECT EXISTS(SELECT 1 FROM current WHERE k=? AND path=? AND identity=? AND seq=? AND kind IN ('app','project','package'))",params![k,target,pi,n],|r|r.get(0)).map_err(e)?;
  if !parent{continue}
  let locked:bool=t.query_row("SELECT EXISTS(SELECT 1 FROM pin WHERE k=? AND path=? AND identity=? AND kind IN ('app','project','script','cli_tool'))",params![k,source,si],|r|r.get(0)).map_err(e)?;
  if locked && kind=="bundled_component"{continue}
  if !edges.insert((source,target,kind)){continue}
  t.execute("INSERT INTO relation_observation(k,seq,source,target,si,ti,kind,basis,strength) VALUES(?,?,?,?,?,?,?,?,?)",params![k,n,source,target,si,pi,kind,basis,strength]).map_err(e)?;
 }
 Ok(())
}
pub fn load(c:&Connection,k:&str,seq:Option<i64>,advanced:bool)->R<Vec<V>>{
 let mut q=c.prepare("SELECT source,target,kind,basis,strength FROM relation_observation WHERE k=? AND seq=? ORDER BY source,target,kind").map_err(e)?;
 let mut r=q.query(params![k,seq]).map_err(e)?;let mut out=Vec::new();
 while let Some(row)=r.next().map_err(e)?{let vals=(0..5).map(|i|row.get::<_,String>(i)).collect::<Result<Vec<_>,_>>().map_err(e)?;
 out.push(json!({"source":vals[0],"target":vals[1],"kind":vals[2],"basis":vals[3],"state":vals[4],
 "scope_state":if advanced{"observed"}else{"retained_from_last_success"},"exclusive":false,"cleanup_eligible":false,"suppress_search":false}));}
 Ok(out)
}
