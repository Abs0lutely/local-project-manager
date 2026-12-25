"""Original R02 layout with production V76 corrections, V100 read-only suggestion."""
import contextlib, hashlib, json, os, shutil, sqlite3, sys, tempfile
from pathlib import Path
def j(v): return json.dumps(v,ensure_ascii=False)
def load_helpers(q):
 global audit,generate,b
 sys.path[:0]=[str(q/'pandian-m1-v53-qa/fixture-tests/helpers'),str(q/'pandian-m1-dev/corpus')]
 import audit,generate
 import v52_endpoints as b
def reject(f):
 try:f()
 except ValueError:return True
 return False
def snap(n):
 tables=n.query("select name from sqlite_master where type='table' and name not like 'sqlite_%' order by name")
 return {k:sorted(n.query('SELECT * FROM "'+k+'"'),key=repr) for (k,) in tables}
def mutate(n,sql,args=()):
 with contextlib.closing(sqlite3.connect(n.d/'catalog.sqlite3')) as c:
  c.execute('pragma foreign_keys=on');c.execute(sql,args);c.commit()
def setup(exe,q,base,layout,modify=None):
 root,f=b.exact_case(None,generate,base,layout,2,"fresh")
 for what,value in [('expect',f.expect),('provider',f.providers)]:
  assert value==json.loads((q/'pandian-m1-dev/corpus/fixture-v1/test-plan'/f'R02-{layout}-fresh-{what}.json').read_text())
 if modify:modify(root,f)
 n=audit.Native(exe,base/'db');rid=n.call("root","add",str(root),"--depth","32")["root_id"];scan,rows,cov,panel=n.cycle(rid);sid=scan["session_id"]
 def accept(kind):
  p={"selection":{"session_id":sid,"root_id":rid,"filter":{"kind":kind,"include_local_labels":True},"expected_revision":rev(n)},"action":"accept"}
  plan=n.call("review","preview",j(p));n.call("review","apply",j(p|{"digest":plan["digest"],"confirm":True}))
 accept("project");accept("cli_tool")
 ids={Path(p).relative_to(root).as_posix():(aid,did) for aid,did,p in n.query("select asset_id,id,root_path from deployments")}
 return n,root,f,rid,sid,ids
def rev(n):return n.call("health")["global_revision"]
def learn(n,rid,sid,local=True,**kw):return n.formal("discovery.learning_suggestions",{"root_id":rid,"session_id":sid,"expected_revision":rev(n),"include_local_labels":local}|kw)
def args(sid,ids,edge):
 return {"action":"mark_bundled","scan_id":sid,"relative_path":edge["source"],"parent_asset_id":ids[edge["target"]][0],"parent_deployment_id":ids[edge["target"]][1]}
def preview(n,p):return n.call("asset","relation-preview",j(p))
def apply(n,p,pv):return n.call("asset","adjust-relation",j(p|{"expected_revision":pv["expected_revision"],"digest":pv["digest"],"confirm":True}))
def undo(n,r):return n.call("review","undo",j({"batch_id":r["batch_id"],"expected_revision":r["global_revision"],"confirm":True}))
def confirmed(n,p):return apply(n,p,preview(n,p))
def check(exe,q,base,layout):
 n,root,f,rid,sid,ids=setup(exe,q,base,layout)
 a,b=(args(sid,ids,e) for e in f.expect["relations"])
 initial=snap(n);r=learn(n,rid,sid);assert r["state"]=="insufficient" and r["verified_distinct_corrections"]==0,r;assert initial==snap(n)
 p=preview(n,a);assert initial==snap(n);one=apply(n,a,p);assert reject(lambda:apply(n,a,p))
 one_snap=snap(n);r=learn(n,rid,sid);assert r["state"]=="insufficient" and r["verified_distinct_corrections"]==1,r
 assert one_snap==snap(n)
 assert reject(lambda:preview(n,a))
 two=confirmed(n,b)
 saved=snap(n);r=learn(n,rid,sid);assert r["state"]=="suggestion_available" and r["verified_distinct_corrections"]==2,r
 s=r["suggestion"];assert s["pattern"]["relative_component_path"]=="tools/ffmpeg.exe" and s["pattern"]["parent_kind"]=="project",s
 assert len({x["parent_ref"] for x in s["samples"]})==len({x["child_ref"] for x in s["samples"]})==2
 assert {x["child_path"] for x in s["samples"]}=={e["source"] for e in f.expect["relations"]}
 assert s["scope_limit"]=="selected_latest_complete_root_only" and s["not_a_rule"] and not s["runtime_verified"] and not r["writes_rules"]
 anon=learn(n,rid,sid,False);assert anon["state"]=="suggestion_available" and "ffmpeg" not in j(anon) and str(root) not in j(anon)
 assert all(x["parent_path"] is None and x["child_path"] is None for x in anon["suggestion"]["samples"])
 assert r["suggestion"]["suggestion_id"]==anon["suggestion"]["suggestion_id"] and saved==snap(n)

 assert reject(lambda:learn(n,rid,sid,expected_revision=rev(n)-1))
 assert learn(n,"absent",sid)["state"]=="needs_rescan" and saved==snap(n)
 # Actual formal undo of most recent choice removes both active evidence and suggestion.
 undo(n,two);assert learn(n,rid,sid)["state"]=="insufficient" and n.query("select count(*) from asset_relations")==[(1,)]
 # Re-confirm same former child cannot reach behind the undone event: no prompt.
 two=confirmed(n,b);assert learn(n,rid,sid)["state"]=="insufficient"
 # Independent actual unassign breaks the streak, not a second learning event.
 d={"action":"unassign_parent","relation_id":two["relation_id"]}
 removed=confirmed(n,d);assert learn(n,rid,sid)["state"]=="insufficient"
 undo(n,removed);assert learn(n,rid,sid)["state"]=="insufficient"
 print(j({"layout":layout,"actual_original_r02_oracle":True,"two_distinct_confirmations_only":True,"read_only_all_tables":True,"anonymous_default":True,"stale_scope_reject":True,"undo_repeat_unassign_not_counted":True,"automatic_rules":0}))

def current_and_adversarial(exe,q,base,layout):
 n,root,f,rid,sid,ids=setup(exe,q,base,layout)
 a,b=(args(sid,ids,e) for e in f.expect["relations"])
 one=confirmed(n,a);two=confirmed(n,b)
 fresh=n.cycle(rid)[0]["session_id"]
 assert learn(n,rid,fresh)["state"]=="suggestion_available",learn(n,rid,fresh)
 assert learn(n,rid,sid)["state"]=="needs_rescan";sid=fresh
 saved=snap(n)
 # Damaged canonical historical evidence or missing matching completed journal
 # cannot count as a valid correction. Only tamper own throwaway test DB.
 raw=n.query("select undo_payload_json from review_batches where id=?",(two["batch_id"],))[0][0]
 value=json.loads(raw);value["relation"]["raw"]+=" "
 mutate(n,"update review_batches set undo_payload_json=? where id=?",[j(value),two["batch_id"]]);bad=snap(n)
 assert learn(n,rid,sid)["state"]=="needs_rescan" and bad==snap(n)
 mutate(n,"update review_batches set undo_payload_json=? where id=?",[raw,two["batch_id"]])
 jid,detail=n.query("select id,detail_json from operation_journal where json_extract(detail_json,'$.batch_id')=?",(two["batch_id"],))[0]
 mutate(n,"update operation_journal set detail_json=? where id=?",['{"batch_id":"different","disk_mutation":false,"relation_id":"wrong"}',jid]);bad=snap(n)
 assert learn(n,rid,sid)["state"]=="needs_rescan" and bad==snap(n)
 mutate(n,"update operation_journal set detail_json=? where id=?",[detail,jid]);assert saved==snap(n)
 # A physical object replaced with identical bytes (keep original, no inode reuse).
 child=root/b["relative_path"];moved=base/"kept-physical-child";child.rename(moved);shutil.copy2(moved,child)
 assert learn(n,rid,sid)["state"]=="needs_rescan" and saved==snap(n)
 # New incomplete scan must not fall back to the previous complete baseline.
 root2=base/"shallow-root";root2.mkdir();(root2/"inner").mkdir();(root2/"inner"/"deep").mkdir()
 rid2=n.call("root","add",str(root2),"--depth","0")["root_id"]
 shallow=n.cycle(rid2)[0]["session_id"];before=snap(n)
 assert learn(n,rid2,shallow)["state"]=="needs_rescan" and before==snap(n)
 print(j({"layout":layout,"fresh_complete_rescan":True,"old_scope_refused":True,"damaged_history_refused":True,"mismatched_journal_refused":True,"same_bytes_new_identity_unknown":True,"shallow_scope_unknown":True}))
def different_structure(exe,q,base,layout):
 def modify(root,f):
  edge=f.expect["relations"][1];old=root/edge["source"];new=old.parent.parent/"other"/old.name;new.parent.mkdir();old.rename(new);edge["source"]=new.relative_to(root).as_posix()
 n,root,f,rid,sid,ids=setup(exe,q,base,layout,modify)
 a,b=(args(sid,ids,e) for e in f.expect["relations"])
 confirmed(n,a);confirmed(n,b);before=snap(n)
 r=learn(n,rid,sid);assert r["state"]=="insufficient" and r["reason"]=="different_structure" and r["verified_distinct_corrections"]==1,r
 assert snap(n)==before
 print(j({"layout":layout,"same_basename_different_relative_structure_not_generalized":True}))

if __name__=="__main__":
 exe=Path(sys.argv[1]).absolute();q=Path(sys.argv[2]).absolute();load_helpers(q)
 for layout in ('en','zh'):
  for test in (check,current_and_adversarial,different_structure):
   with tempfile.TemporaryDirectory(prefix='pd-v100-') as tmp:test(exe,q,Path(tmp),layout)
