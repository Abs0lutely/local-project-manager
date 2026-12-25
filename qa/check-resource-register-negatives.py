import tempfile,sys,json,os,shutil
from pathlib import Path
exe=Path(sys.argv[1]).absolute();q=Path(sys.argv[2]).absolute();sys.path[:0]=[str(q/'pandian-m1-v53-qa/fixture-tests/helpers'),str(q/'pandian-m1-dev/corpus')]
import audit,generate
import v52_endpoints as b
out=[]
for mode in ("model_replaced","alias_replaced","alias_symlink","same_id_config_bytes_changed","training_claim_changed","active_scan","root_replaced","new_exclusion","legacy_path_conflict","external_hardlink_not_reclaimed"):
 with tempfile.TemporaryDirectory(prefix="pd-r16-negative-") as t:
  base=Path(t);r,f=b.exact_case(None,generate,base,"en",16,"fresh");x=f.expect["checks"];hard=x["hard_links"];trained=x["user_trained"];cfg=r/next(a["path"] for a in f.expect["main"])/"settings.json"
  if mode=="external_hardlink_not_reclaimed":os.link(r/hard[0],base/"outside.safetensors")
  n=audit.Native(exe,base/"db");rid=n.call("root","add",str(r),"--depth","32")["root_id"];s,_,_,panel=n.cycle(rid);sid=s["session_id"]
  def view():return n.call("resource","status",json.dumps({"root_id":rid,"session_id":sid,"include_local_labels":True}))
  intent={"selection":{"session_id":sid,"root_id":rid,"filter":{"kind":"project","include_local_labels":True},"expected_revision":view()["revision"]},"action":"accept"}
  p=n.call("review","preview",json.dumps(intent));n.call("review","apply",json.dumps(intent|{"digest":p["digest"],"confirm":True}))
  i={"root_id":rid,"session_id":sid,"expected_revision":view()["revision"]};p=n.call("resource","preview",json.dumps(i))
  def apply():return n.call("resource","apply",json.dumps(i|{"digest":p["digest"],"confirm":True}))
  if mode=="model_replaced":
   a=r/hard[0];a.rename(base/"old-model");shutil.copyfile(base/"old-model",a)
  elif mode=="alias_replaced":
   a=r/hard[1];a.rename(base/"old-alias");shutil.copyfile(base/"old-alias",a)
  elif mode=="alias_symlink":
   a=r/hard[1];a.rename(base/"old-alias");a.symlink_to(base/"old-alias")
  elif mode=="same_id_config_bytes_changed":
   st=cfg.stat();x=cfg.read_bytes();y=x.replace(b"one.safetensors",b"two.safetensors");assert len(y)==len(x) and y!=x
   cfg.write_bytes(y);os.utime(cfg,ns=(st.st_atime_ns,st.st_mtime_ns));assert cfg.stat().st_ino==st.st_ino and cfg.stat().st_mtime_ns==st.st_mtime_ns
  elif mode=="training_claim_changed":
   train=(r/trained).parent.parent/"training.toml";st=train.stat();x=train.read_bytes();y=x.replace(b"epoch02",b"epoch03");assert len(y)==len(x) and y!=x;train.write_bytes(y);os.utime(train,ns=(st.st_atime_ns,st.st_mtime_ns))
  elif mode=="active_scan":n.prepare(rid)
  elif mode=="root_replaced":r.rename(base/"root-old");shutil.copytree(base/"root-old",r)
  elif mode=="new_exclusion":n.call("root","set-exclusions",json.dumps({"root_id":rid,"paths":[str(Path(hard[0]).parent)],"expected_revision":i["expected_revision"],"confirm":True}))
  elif mode=="legacy_path_conflict":
   import sqlite3
   with sqlite3.connect(base/"db/catalog.sqlite3") as c:c.execute("INSERT INTO shared_resources(id,name,resource_type,canonical_path,protection_level,origin_type,created_at,updated_at)VALUES('old-model','old','model',?,'user_trained','user_trained','t','t')",[str(r/hard[0])])
  elif mode=="external_hardlink_not_reclaimed":
   st=view();g=next(g for g in st["items"] if g["alias_count"]==2);assert g["observed_link_count"]==3 and g["reclaimable_bytes"] is None and st["reclaimable_bytes"] is None
   result=apply();assert result["new_resources"]==3 and n.query("select count(*) from resource_file_aliases")==[(4,)] and (base/"outside.safetensors").exists();out.append({"case":mode,"observed_aliases_two_actual_links_three":True,"external_not_traversed":True,"reclaimable_unknown":True});continue
  before=n.query("select * from shared_resources");failed=False
  try:apply()
  except ValueError:failed=True
  assert failed and n.query("select * from shared_resources")==before and n.query("select count(*) from asset_relations")==[(0,)] and n.query("select count(*) from assets")==[(2,)],mode
  out.append({"case":mode,"rejected":True,"prior_resource_rows_preserved":True,"no_new_relations_or_assets":True})
print(json.dumps({"passed":len(out),"cases":out},indent=2))
