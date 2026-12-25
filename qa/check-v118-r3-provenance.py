"""Actual local-only catalog read regression with deliberate corruptions in an inert fixture."""
import sys,tempfile,json,sqlite3
from pathlib import Path
source=Path(__file__).with_name("check-v118-manual-versions.py").read_text()
exec(compile(source.split('for lay in ("en","zh"):',1)[0],str(Path(__file__).with_name("check-v118-manual-versions.py")),"exec"))
base=Path(tempfile.mkdtemp(dir=sys.argv[3]));n,root,a,leaf=make(base,"en")
r=apply(n,a,pre(n,a));aid=r["asset_id"]
row=n.query("select id,publisher,version,source_origin_json from deployments where version='1.0'")[0];did,pub,ver,origin=row;e=n.query("select id,program_path,target_file_id from entrypoints where deployment_id=?",(did,))[0]
def alter(sql,args):
 with sqlite3.connect(n.d/"catalog.sqlite3") as c:c.execute(sql,args)
def show():
 return next(x for x in n.call("asset","show",aid)["locations"] if x["id"]==did)
def good():assert show()["version_provenance"]=={"basis":"user_confirmed_group_local_pe","publisher_authenticated":False,"actual_runtime_verified_by_group":False,"group_user_confirmed":True}
def bad():assert show()["version_provenance"]=={"basis":"manual_group_receipt_incomplete","publisher_authenticated":False,"actual_runtime_verified_by_group":False,"group_user_confirmed":False},show()
good()
for mode in ("empty_product","null_company_version","empty_company_version","wrong_root","wrong_session","wrong_entry","wrong_file_id","wrong_volume","metadata_path","removed_source","changed_confirmation","changed_company_claim"):
 o=json.loads(origin);m=o["metadata"];dp,dv=pub,ver
 if mode=="empty_product":m["product"]=""
 if mode=="null_company_version":m["publisher"]=None;m["version"]=None;dp=dv=None
 if mode=="empty_company_version":m["publisher"]="";m["version"]="";dp=dv=""
 if mode=="wrong_root":o["root_id"]="different-root"
 if mode=="wrong_session":o["session_id"]="different-session"
 if mode=="wrong_entry":o["selected_entry"]="2.0/"+leaf
 if mode=="wrong_file_id":m["identity"]["file_id"]="00009999"
 if mode=="wrong_volume":m["identity"]["volume_id"]="foreign"
 if mode=="metadata_path":m["path"]="2.0/"+leaf
 if mode=="removed_source":o.pop("source")
 if mode=="changed_confirmation":o["explicit_user_confirmed_group"]=False
 if mode=="changed_company_claim":m["publisher"]="Other";dp="Other"
 alter("update deployments set source_origin_json=?,publisher=?,version=? where id=?",(j(o),dp,dv,did));bad()
 alter("update deployments set source_origin_json=?,publisher=?,version=? where id=?",(origin,pub,ver,did));good()
 print(j({"case":mode,"provenance_withheld":True}))
# Actual current selected-entry row differs from original audited entry ID,
# root physical identity or stored scan record.
for sql,params,restore,rest_params in [
 ("update entrypoints set id=? where id=?",("different-entry-id",e[0]),"update entrypoints set id=? where id=?",(e[0],"different-entry-id")),
 ("update entrypoints set target_file_id=? where id=?",("different-file",e[0]),"update entrypoints set target_file_id=? where id=?",(e[2],e[0])),
 ("update entrypoints set program_path=? where id=?",("not-the-same.exe",e[0]),"update entrypoints set program_path=? where id=?",(e[1],e[0])),
 ("update deployments set root_dir_file_id=? where id=?",("other-dir",did),"update deployments set root_dir_file_id=? where id=?",(n.query("select root_dir_file_id from deployments where id=?",(did,))[0][0],did)),
 ("update review_batches set is_undone=1 where id=?",(r["batch_id"],),"update review_batches set is_undone=0 where id=?",(r["batch_id"],)),
]:
 alter(sql,params);bad();alter(restore,rest_params);good();print(j({"corruption":sql.split(" set ")[0],"provenance_withheld":True}))
# Source receipt absent from actual session, notwithstanding copied metadata.
sid=a["session_id"];raw=n.query("select summary_json from scan_sessions where id=?",(sid,))[0][0];m=json.loads(raw);m["scoped_pe_v117"]["items"]=[]
alter("update scan_sessions set summary_json=? where id=?",(j(m),sid));bad();alter("update scan_sessions set summary_json=? where id=?",(raw,sid));good()
alter("update deployments set source_origin_json=? where id=?",("{bad-json",did));bad();alter("update deployments set source_origin_json=? where id=?",(origin,did));good()
audit=n.query("select undo_payload_json from review_batches where id=?",(r["batch_id"],))[0][0]
alter("update review_batches set undo_payload_json=? where id=?",("{bad-json",r["batch_id"]));bad();alter("update review_batches set undo_payload_json=? where id=?",(audit,r["batch_id"]));good()
alter("update scan_sessions set summary_json=? where id=?",("{bad-json",sid));bad();alter("update scan_sessions set summary_json=? where id=?",(raw,sid));good()
print(j({"invalid_json_origin_audit_and_scan_receipt_withheld":True}))
assert formal(n)==[1,2,2,0,0,0]
print(j({"actual_historical_pe_receipt_required":True,"no_actual_runtime_claim":True,"formal_counts_unchanged":True}))
