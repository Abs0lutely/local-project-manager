"""Real V100 human samples -> disabled personal draft, never actual T3 execution."""
import importlib.util,json,os,shutil,sys,tempfile
from pathlib import Path
sp=importlib.util.spec_from_file_location("v100",Path(__file__).with_name("check-v100-learning.py"));v=importlib.util.module_from_spec(sp);sp.loader.exec_module(v)
j=v.j
def load_helpers(q):v.load_helpers(q)
def setup(exe,q,base,layout):
 names=["Maybe","Locked","Different","Alias"] if layout=="en" else ["可能项目","已锁项目","不同入口","别名项目"]
 def modify(root,f):
  first=f.expect["relations"][0]["target"];parent=root/first
  for name in names:shutil.copytree(parent,root/name)
  # All copied payloads are frozen synthetic inert files, not a real program.
  (root/names[2]/"server.py").rename(root/names[2]/"main.py")
  os.link(root/names[3]/"tools"/"ffmpeg.exe",root/"same-physical-alias.exe")
 n,root,f,rid,sid,ids=v.setup(exe,q,base,layout,modify)
 print("fixture",layout,sorted(ids),flush=True)
 locked=names[1]+"/tools/ffmpeg.exe"
 targets=n.call("review","pin-targets",j({"scan_id":sid,"query":"ffmpeg","include_local_labels":True,"page":0}))
 target=next(t for t in targets["items"] if t["relative_path"]==locked)
 p={"scan_id":sid,"candidate_id":target.get("id",target.get("candidate_id")),"kind":"cli_tool","independent":True,"expected_revision":targets["expected_revision"]}
 pv=n.call("review","pin-preview",j(p));n.call("review","pin-apply",j(p|{"digest":pv["digest"],"confirm":True}))
 a,b=(v.args(sid,ids,e) for e in f.expect["relations"])
 one=v.confirmed(n,a)
 before=v.snap(n);assert v.learn(n,rid,sid)["state"]=="insufficient" and before==v.snap(n)
 two=v.confirmed(n,b);r=v.learn(n,rid,sid);assert r["state"]=="suggestion_available",r
 return n,root,f,rid,sid,ids,names,r
def req(n,rid,sid):return {"root_id":rid,"session_id":sid,"expected_revision":v.rev(n),"suggestion_id":v.learn(n,rid,sid)["suggestion"]["suggestion_id"]}
def call(n,verb,p=None):return n.call("rules",verb,*([j(p)] if p is not None else []))
def preview(n,p):return call(n,"personal-preview",p)
def save(n,p,pv,confirm=True):return call(n,"personal-save",p|{"digest":pv["digest"],"confirm":confirm})
def sim(n,id,rid,sid):return call(n,"personal-simulate",{"id":id,"root_id":rid,"session_id":sid,"expected_revision":v.rev(n)})
def withdraw(n,p,pv):return call(n,"personal-withdraw",p|{"digest":pv["digest"],"confirm":True})
def assert_only(before,after,allowed):
 changed={k for k in before if before[k]!=after[k]};assert changed<=set(allowed),changed
def check(exe,q,base,layout):
 n,root,f,rid,sid,ids,names,_=setup(exe,q,base,layout)
 p=req(n,rid,sid)
 initial=v.snap(n);pv=preview(n,p);assert initial==v.snap(n)
 print("preview",layout,j(pv["simulation"]),flush=True)
 ss=pv["simulation"];items={x["parent_path"]:x for x in ss["items"]}
 assert ss["counts"]["confirmed"]==2 and ss["counts"]["proposed_unknown"]==1 and ss["counts"]["existing_lock"]==1 and ss["counts"]["conflict"]==1 and ss["counts"]["different_structure"]==1 and ss["counts"]["withheld"]==0,ss
 assert items[names[0]]["state"]=="proposed_unknown" and items[names[1]]["state"]=="existing_lock" and items[names[2]]["state"]=="different_structure" and items[names[3]]["state"]=="conflict"
 assert not ss["actual_t3_execution"] and not ss["automatic_owner_write"] and ss["can_save_disabled"]
 assert pv["manifest"]["condition"]["parent_delivery_condition"] is None
 assert pv["manifest"]["condition"]["exact_relative_component_path"]=="tools/ffmpeg.exe"
 assert not pv["activation_supported"] and not pv["is_enabled"]
 for bad in (p|{"root_id":"different"},p|{"session_id":"different"},p|{"expected_revision":p["expected_revision"]-1},p|{"suggestion_id":"0"*64},p|{"manifest":{"evil":"arbitrary AST"}}):assert v.reject(lambda:preview(n,bad))
 assert v.reject(lambda:save(n,p,pv,False)) and v.reject(lambda:save(n,p,pv|{"digest":"0"*64}))
 assert initial==v.snap(n)
 # Same bytes but different physical object in other potential match must
 # block draft save and force new observation, with no actual relation writes.
 child=root/names[0]/"tools"/"ffmpeg.exe";old=base/"preserved-maybe-child";child.rename(old);shutil.copy2(old,child)
 bad=preview(n,p);assert bad["simulation"]["counts"]["withheld"]==1 and not bad["simulation"]["can_save_disabled"]
 assert v.reject(lambda:save(n,p,pv)) and v.reject(lambda:save(n,p,bad)) and initial==v.snap(n)
 child.unlink();old.rename(child)
 # Actual parent entry changed while parent directory and child identity stay
 # same: old structural observation must not be used for a draft save.
 entry=root/names[0]/"server.py";entryold=base/"preserved-entry";entry.rename(entryold);shutil.copy2(entryold,entry)
 bad=preview(n,p);assert bad["simulation"]["counts"]["withheld"]==1 and not bad["simulation"]["can_save_disabled"]
 assert next(x for x in bad["simulation"]["items"] if x["parent_path"]==names[0])["reason"]=="parent_entry_observation_changed_or_unavailable"
 assert v.reject(lambda:save(n,p,bad)) and initial==v.snap(n)
 entry.unlink();entryold.rename(entry)
 pv=preview(n,p);assert pv["simulation"]["can_save_disabled"]
 result=save(n,p,pv);id=result["id"];after=v.snap(n)
 assert_only(initial,after,{"recognition_rule_packs","operation_journal","catalog_meta"})
 assert n.query("select source_type,is_enabled from recognition_rule_packs")==[("personal",0)]
 assert n.query("select count(*) from asset_relations")==[(2,)] and not result["activation_supported"]
 assert v.reject(lambda:save(n,p,pv)) and v.reject(lambda:preview(n,req(n,rid,sid))) and after==v.snap(n)
 raw=n.query("select manifest_yaml from recognition_rule_packs where id=?",(id,))[0][0]
 assert json.loads(raw)==pv["manifest"]
 listed=call(n,"personal-list");assert listed["items"][0]["state"]=="disabled_draft" and listed["items"][0]["manifest"]==pv["manifest"]
 assert sim(n,id,rid,sid)["simulation"]["counts"]==ss["counts"] and after==v.snap(n)
 assert v.reject(lambda:sim(n,id,"other-root",sid)) and v.reject(lambda:sim(n,id,rid,"other-session"))
 assert v.reject(lambda:call(n,"activation-preview",{"id":id,"enabled":True}))
 assert v.reject(lambda:call(n,"set-enabled",{"id":id,"enabled":True,"expected_revision":v.rev(n),"digest":"0"*64,"confirm":True}))
 file=base/"local-draft.yaml";file.write_text(raw)
 assert v.reject(lambda:n.call("rules","import-preview",str(file)))
 assert after==v.snap(n)
 # Tamper only our throwaway test DB. Invalid persistent source or active bit
 # must never be interpreted as a trusted production personal rule.
 v.mutate(n,"update recognition_rule_packs set is_enabled=1 where id=?",[id]);before_bad=v.snap(n)
 assert v.reject(lambda:n.prepare(rid)) and v.reject(lambda:sim(n,id,rid,sid)) and before_bad==v.snap(n)
 assert call(n,"personal-list")["items"][0]["state"]=="unavailable"
 v.mutate(n,"update recognition_rule_packs set is_enabled=0,source_type='imported' where id=?",[id]);before_bad=v.snap(n)
 assert v.reject(lambda:call(n,"activation-preview",{"id":id,"enabled":True})) and before_bad==v.snap(n)
 v.mutate(n,"update recognition_rule_packs set source_type='personal' where id=?",[id])
 v.mutate(n,"update recognition_rule_packs set manifest_yaml=? where id=?",[raw+" ",id]);before_bad=v.snap(n)
 assert call(n,"personal-list")["items"][0]["state"]=="unavailable" and v.reject(lambda:sim(n,id,rid,sid)) and before_bad==v.snap(n)
 v.mutate(n,"update recognition_rule_packs set manifest_yaml=? where id=?",[raw,id]);assert after==v.snap(n)
 # A normal fresh scan leaves the disabled pack unapplied; old draft is not
 # silently transported to changed session. No asset/owner write.
 before=v.snap(n);new=n.cycle(rid)[0]["session_id"]
 assert n.query("select source_type,is_enabled from recognition_rule_packs")==[("personal",0)] and n.query("select count(*) from asset_relations")==[(2,)]
 assert v.reject(lambda:sim(n,id,rid,sid)) and v.reject(lambda:sim(n,id,rid,new))
 p={"id":id,"expected_revision":v.rev(n)};before=v.snap(n);wp=call(n,"personal-withdraw-preview",p)
 assert before==v.snap(n) and v.reject(lambda:call(n,"personal-withdraw",p|{"digest":wp["digest"],"confirm":False}))
 assert v.reject(lambda:withdraw(n,p,wp|{"digest":"0"*64}))
 root2=base/"second-root";root2.mkdir();n.call("root","add",str(root2),"--depth","32")
 stale=v.snap(n);assert v.reject(lambda:withdraw(n,p,wp)) and stale==v.snap(n)
 p["expected_revision"]=v.rev(n);wp=call(n,"personal-withdraw-preview",p);before=v.snap(n)
 assert withdraw(n,p,wp)["withdrawn"];assert_only(before,v.snap(n),{"operation_journal","catalog_meta"})
 assert call(n,"personal-list")["items"][0]["state"]=="withdrawn" and n.query("select manifest_yaml,is_enabled from recognition_rule_packs")==[(raw,0)]
 done=v.snap(n);assert v.reject(lambda:sim(n,id,rid,new)) and v.reject(lambda:withdraw(n,p,wp)) and done==v.snap(n)
 print(j({"layout":layout,"two_real_samples":True,"third_unknown_manual_lock_alias_conflict_different_structure":True,"proposal_preview_zero_writes":True,"physical_change_blocks_save":True,"parent_entry_change_blocks_save":True,"explicit_disabled_save_only":True,"duplicate_and_wrong_scope_rejected":True,"source_manifest_enabled_tamper_refused":True,"ordinary_scan_no_draft_application":True,"stale_draft_not_reapplied_to_new_scan":True,"withdraw_audited_history_preserved":True,"actual_t3_execution":False}))
def samples_and_scope(exe,q,base,layout):
 n,root,f,rid,sid,ids,names,_=setup(exe,q,base,layout);p=req(n,rid,sid);plan=preview(n,p);before=v.snap(n)
 sample=root/f.expect["relations"][1]["source"];moved=base/"kept-sample";sample.rename(moved);shutil.copy2(moved,sample)
 assert v.reject(lambda:preview(n,p)) and v.reject(lambda:save(n,p,plan)) and before==v.snap(n)
 # Actual shallow separate scope cannot borrow the two confirmations.
 shallow=base/"shallow";shallow.mkdir();(shallow/"child").mkdir()
 other=n.call("root","add",str(shallow),"--depth","0")["root_id"];session=n.cycle(other)[0]["session_id"];before=v.snap(n)
 assert v.reject(lambda:preview(n,{"root_id":other,"session_id":session,"expected_revision":v.rev(n),"suggestion_id":p["suggestion_id"]})) and before==v.snap(n)
 print(j({"layout":layout,"same_bytes_replaced_confirmed_sample_rejects":True,"other_shallow_root_no_borrowed_samples":True}))
if __name__=="__main__":
 exe=Path(sys.argv[1]).absolute();q=Path(sys.argv[2]).absolute();load_helpers(q)
 for layout in ("en","zh"):
  for test in (check,samples_and_scope):
   with tempfile.TemporaryDirectory(prefix="pd-v101-") as t:test(exe,q,Path(t),layout)
