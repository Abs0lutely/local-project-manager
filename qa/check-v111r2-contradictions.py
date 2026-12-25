"""Additional development controls. No user files, blind material, or execution."""
from pathlib import Path
import sys,json
h=Path(__file__).with_name("check-v111-source-claims.py")
exec(compile(h.read_text().split("\nout=[]",1)[0],str(h),"exec"))
oldexe=Path(sys.argv[4]).absolute()
for layout in ("en","zh"):
 for typ in POS:
  for mode in ("unclassified_side_doc","repack","metadata","old_approval"):
   p=base/f"{layout}-{typ}-{mode}";p.mkdir();root,t=mk(p,typ,layout,"positive")
   if mode=="unclassified_side_doc":
    (t/"README.history.md").write_text("These binaries are simply copied dependencies." if layout=="en" else "这是另一个工具随附的内部组件。",encoding="utf-8")
   elif mode=="repack":
    (t/"README.changes.md").write_text("Third-party ready-to-run repack by Pack Team; run Start.cmd.",encoding="utf-8")
    (t/"Start.cmd").write_text("INERT")
   elif mode=="metadata":(t/"README.version.md").write_text("# 版本信息\n1.2.0",encoding="utf-8")
   if mode=="old_approval":
    n=audit.Native(oldexe,p/"db");rid=n.call("root","add",str(root),"--depth","32")["root_id"];ss,_,_,_=n.cycle(rid);sid=ss["session_id"]
    st=state(n,sid,t.name);assert qualifies(typ,st),st
    args=select(n,rid,sid,st["kind"]);preview=n.call("review","preview",j(args));n.exe=exe
    assert reject(lambda:n.call("review","apply",j(args|{"digest":preview["digest"],"confirm":True}))),args
   else:
    n,rid,sid,_=start(p,root);st=state(n,sid,t.name)
    if mode=="metadata":assert qualifies(typ,st),st
    else:
     assert st["tier"]=="pending_review" and st["delivery"]=="unknown",st
     strong={"portable.declared","self-deployed.declared","cli.independent","distribution.third-party"}
     assert not any(e["rule"] in strong for e in (st["rules"] or [])),st
   assert formal(n)==[0]*5
   print(j({"layout":layout,"kind":typ,"case":mode,"tier":st["tier"],"delivery_form":st["delivery"],"formal_rows":formal(n)}),flush=True)
