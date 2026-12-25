"""Inert synthesized PE resources; production CLI/SQLite, no image is executed."""
import sys,tempfile,struct,os,json
from pathlib import Path
h=Path(__file__).with_name("check-r05-suite-ledger.py")
exec(compile(h.read_text().split("\nresult=[]",1)[0],str(h),"exec"))
def w(b,p,n):struct.pack_into("<H",b,p,n)
def dw(b,p,n):struct.pack_into("<I",b,p,n)
def wide(s):return (s+"\0").encode("utf-16le")
def pad(b):b.extend(bytes(-len(b)%4))
def block(key,typ,val,children=()):
 b=bytearray(6);b.extend(wide(key));pad(b);b.extend(val)
 for c in children:pad(b);b.extend(c)
 w(b,0,len(b));w(b,2,len(val)//(2 if typ else 1));w(b,4,typ);return b
def pe(product,publisher,ver,second=None):
 fixed=bytearray(52);dw(fixed,0,0xfeef04bd);dw(fixed,16,65536)
 def table(key,p):
  return block(key,1,b"",[block(k,1,wide(v)) for k,v in [("CompanyName",p),("ProductName",product),("ProductVersion",ver),("Comments","PRIVATE-COMMENT")]])
 tables=[table("040904b0",publisher)]
 if second:tables.append(table("080404b0",second))
 v=block("VS_VERSION_INFO",0,fixed,[block("StringFileInfo",1,b"",tables)])
 b=bytearray(4096);b[:2]=b"MZ";dw(b,60,128);b[128:132]=b"PE\0\0";w(b,134,1);w(b,148,240)
 w(b,152,0x20b);dw(b,152+108,16);dw(b,152+128,0x1000);dw(b,152+132,2048)
 s=392;b[s:s+5]=b".rsrc";dw(b,s+12,0x1000);dw(b,s+16,2048);dw(b,s+20,512)
 r=512
 for p,k,n in ((0,16,0x80000018),(24,1,0x80000030),(48,1033,72)):w(b,r+p+14,1);dw(b,r+p+16,k);dw(b,r+p+20,n)
 dw(b,r+72,0x1058);dw(b,r+76,len(v));b[r+88:r+88+len(v)]=v
 return bytes(b)
for lay in ("en","zh"):
 base=Path(tempfile.mkdtemp(dir=sys.argv[3]));root=base/"fixture";root.mkdir()
 product="例子 工具" if lay=="zh" else "Example Studio";company="例子 公司" if lay=="zh" else "Example Company"
 def put(p,b):f=root/p;f.parent.mkdir(parents=True,exist_ok=True);f.write_bytes(b);return f
 exe1=put("App.exe",pe(product,company,"1.2"));put("2.0/App.exe",pe(product,company,"2.0"));put("3.0/App.exe",pe(product,"Different Company","3.0"))
 put("7.0/App.exe",pe("Different Product",company,"7.0"));put("3.1/Other.exe",pe(product,company,"3.1"));put("unrelated/App.exe",pe(product,company,"9.0"));put("3.2/App.exe",pe(product,company,"3.2",second="Contradiction"))
 put("1.2/App.exe",pe(product,company,"01.02"));put("invalid.exe",b"MZ"+bytes(100));put("truncated.exe",pe(product,company,"1.9")[:700])
 (root/"1.3").mkdir();os.link(exe1,root/"1.3/App.exe")
 outside=base/"outside.exe";outside.write_bytes(pe("OUTSIDE SECRET",company,"9.42"))
 try:os.symlink(outside,root/"outside.exe")
 except OSError:pass
 n,rid,sid,_=start(base,root);rev=n.call("health")["global_revision"]
 def dto(**kw):return n.formal("discovery.entry_leads",dict(root_id=rid,session_id=sid,expected_revision=rev,page_size=100,include_local_labels=True)|kw)
 result=dto();print(j(result["local_pe_coverage"]),flush=True)
 row=next(x for x in result["items"] if x.get("label")=="App.exe");m=row["local_pe"]
 assert m["product"]==product and m["publisher"]==company and m["version"]=="1.2" and m["authenticated_publisher"]==False
 assert m["possible_version_paths"]==[{"relative_file":"2.0/App.exe","version":"2.0"}],m
 assert next(x for x in dto(relative_folder="2.0")["items"] if x["label"]=="App.exe")["local_pe"]["possible_version_paths"]==[{"relative_file":"1.2/App.exe","version":"01.02"},{"relative_file":"App.exe","version":"1.2"}]
 assert all("local_pe" not in x for x in result["items"] if x.get("label") in ("invalid.exe","truncated.exe","outside.exe"))
 assert "local_pe" not in j(dto(include_local_labels=False)["items"])
 summary=json.loads(n.query("select summary_json from scan_sessions where id=?",(sid,))[0][0]);assert len(summary["scoped_pe_v117"]["items"])>=5
 assert "PRIVATE-COMMENT" not in j(summary["scoped_pe_v117"]) and "OUTSIDE SECRET" not in j(summary["scoped_pe_v117"])
 assert all(summary["provider_policy"]["sources"][x]["status"]=="not_requested" for x in ("registry","app_paths","pe_version","start_menu"))
 assert counts(n)==[0]*6
 # directory identity changes after a scan don't retroactively change history.
 (root/"2.0/App.exe").rename(root/"2.0/old.ignored");put("2.0/App.exe",pe("Changed Product",company,"2.0"))
 assert dto(relative_folder="2.0")["items"][0]["local_pe"]["product"]==product
 sc,_,_,_=n.cycle(rid);sid=sc["session_id"];rev=n.call("health")["global_revision"]
 assert next(x for x in dto()["items"] if x.get("label")=="App.exe")["local_pe"]["possible_version_path_count"]==0
 assert counts(n)==[0]*6
 print(j({"layout":lay,"version_pair":True,"different_publisher_product_stem_location_and_same_version_rejected":True,"duplicate_physical_id_not_merged":True,"invalid_and_truncated_and_conflicted_withheld":True,"os_sources_not_selected":True,"changed_identity_rescan":True,"formal_counts":counts(n)}),flush=True)
# hard file-count bound on a broad synthetic scope
base=Path(tempfile.mkdtemp(dir=sys.argv[3]));root=base/"limit";root.mkdir()
for i in range(135):(root/f"{i:03}.exe").write_bytes(pe("O","P","1.0"))
n,rid,sid,_=start(base,root);v=n.formal("discovery.entry_leads",dict(root_id=rid,session_id=sid,expected_revision=n.call("health")["global_revision"]))
p=v["local_pe_coverage"];assert p["eligible"]==135 and p["attempted"]<=128 and p["bytes_read"]<=8*1024*1024 and p["state"]=="limited";assert counts(n)==[0]*6
print(j({"budget":p,"formal_counts":counts(n)}),flush=True)
