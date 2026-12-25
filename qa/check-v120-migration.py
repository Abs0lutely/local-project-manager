"""Actual frozen V119R2 schema8 -> explicit schema9, preserve real merge token."""
from pathlib import Path
import sys,sqlite3,hashlib,tempfile,json
h=Path(__file__).with_name("check-v119-registered-merge.py")
exec(compile(h.read_text().split('for layout in ("en","zh"):',1)[0],str(h),"exec"))
new=Path(sys.argv[4]).resolve()
def sha(p):return hashlib.sha256(p.read_bytes()).hexdigest()
for layout in ("en","zh"):
 base=Path(tempfile.mkdtemp(dir=sys.argv[3]));n,root,rid,sid,a,b=setup(base,layout)
 assert n.call("health")["schema_version"]==8
 req=args(n,a,b);p=preview(n,req);tk=p["confirm_token"];digest=hashlib.sha256(tk.encode()).hexdigest()
 old=n.exe;db=n.d/"catalog.sqlite3"
 with sqlite3.connect(db) as c:
  for i,op in enumerate(("cleanup","registry_cleanup","relocate","relink_offline","restore","git_fast_forward","quarantine_purge","user_output_backup","merge_assets")):
   c.execute("insert into confirm_tokens values(?,?,?,?,?,?,?,?,?,?)",(f"synthetic-old-{i}",op,"cli" if i%2==0 else "gui",i+1,"old-proof",1,"{}","2000-01-01","2000-01-02" if i%2==0 else None,"1999-12-20"))
 rows=n.query("select * from confirm_tokens order by token_hash");assert len(rows)==10 and any(r[0]==digest and r[1]=="merge_assets" for r in rows)
 before=snapshot(n);oldrev=n.call("health")["global_revision"];h=sha(db);n.exe=new
 health=n.call("health");assert health["schema_version"]==8 and health["target_schema_version"]==9 and health["migration_pending"] and sha(db)==h
 assert reject(lambda:n.call("upgrade")) and sha(db)==h
 up=n.call("upgrade","--confirm");assert up["schema_version"]==9 and up["global_revision"]==oldrev+1
 back=n.d/up["backup"]["backup_relative_path"];assert sha(back)==up["backup"]["sha256"]
 with sqlite3.connect(back) as c:assert c.execute("pragma user_version").fetchone()==(8,) and c.execute("select * from confirm_tokens order by token_hash").fetchall()==rows
 assert snapshot(n)==before and n.query("select * from confirm_tokens order by token_hash")==rows and n.query("pragma foreign_key_check")==[]
 assert reject(lambda:confirm(n,req,p));req=args(n,a,b);assert reject(lambda:confirm(n,req,p))
 h=sha(db);n.exe=old
 for x in (("health",),("search",),("upgrade","--confirm"),("init",)):
  assert reject(lambda:n.call(*x)) and sha(db)==h
 n.exe=new;assert n.call("upgrade","--confirm")["migrated"] is False
 req=args(n,a,b);r=confirm(n,req,preview(n,req));assert counts(n)==[1,2,2,0,0,0]
 print(j({"layout":layout,"actual_schema8_old_binary":True,"old_token_rows_preserved":10,"includes_real_merge_token":True,"preconfirm_bytes_unchanged":True,"backup_sha_verified":True,"old_v8_binary_refuses_schema9":True,"old_merge_token_stale":True,"new_merge_success":True}),flush=True)
