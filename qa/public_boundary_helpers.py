"""Synthetic CLI/SQLite adapter and resource-only PE generator. No external corpus."""
import json, sqlite3, struct, subprocess

class Native:
 def __init__(self,b,d):
   self.exe=b;self.d=d;d.mkdir();self.trace=[];self.call("init")
 def call(self,*args):
   p=subprocess.run([self.exe,"--json","--data-dir",self.d,*args],capture_output=True,text=True,timeout=30)
   v=json.loads(p.stdout);self.trace.append({"verb":list(args[:2]) if len(args)>1 and args[0] in {"root","discovery","review","asset"} else list(args[:1]),"exit":p.returncode})
   if not v.get("ok"):raise ValueError(v)
   return v["data"]
 def query(self,sql,args=()):
   with sqlite3.connect(f"file:{self.d/'catalog.sqlite3'}?mode=ro",uri=True) as c:return c.execute(sql,args).fetchall()
 def formal(self,m,params):
   return self.call("discovery","query",json.dumps({"method":m,"params":params}))
 def prepare(self,r,*flags):return self.call("discovery","prepare",r,"--confirm",*flags)["task_id"]
 def cycle(self,r,*flags):
   old=self.query("SELECT count(*) FROM scan_sessions")
   task=self.prepare(r,*flags)
   assert old==self.query("SELECT count(*) FROM scan_sessions"),"prepare must not scan"
   res=self.call("discovery","run",task)
   root=res["results"][0]
   sid=root["session_id"]
   proj=[{**json.loads(row),"tier":tier,"change_type":mode,"review_state":review,"candidate_id":cid,"evidence":json.loads(ev)}
     for row,tier,mode,review,cid,ev in self.query("SELECT proposed_asset_json,tier,change_type,review_state,id,evidence_json FROM discovery_candidates WHERE scan_id=? ORDER BY id",(sid,))]
   cov=self.query("SELECT target_path,status,reason_code FROM scan_coverage WHERE scan_id=? ORDER BY target_path",(sid,))
   panel=self.formal("discovery.list",{"session_id":sid,"root_id":r,"filter":{"include_local_labels":True}})
   return root,proj,cov,panel

def j(v):return json.dumps(v,ensure_ascii=False)

def reject(f):
 try:f()
 except ValueError:return True
 return False

def undo(n,a):return n.call("review","undo",j({"batch_id":a["batch_id"],"expected_revision":a["global_revision"],"confirm":True}))

def counts(n):return [n.query("select count(*) from "+table)[0][0] for table in ("assets","deployments","entrypoints","shared_resources","environments","asset_relations")]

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
