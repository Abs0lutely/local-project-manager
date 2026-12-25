"""Real independent Linux filesystem fixtures with mock Windows producer
metadata/shortcut target facts. Files never executed. Rebase same physical
outer/inner installation onto selected-root and parent-root scan."""
import sys,json,subprocess,hashlib
from pathlib import Path
base=Path(sys.argv[1]).resolve();scanner=Path(sys.argv[2]).resolve()
for layout in ('en','zh'):
 d=base/layout;tree=d/'tree';tree.mkdir(parents=True);outer=tree/('Outer' if layout=='en' else '外层 软件');inner=outer/('Inner' if layout=='en' else '独立 内层');adj=tree/('OuterAdjacent' if layout=='en' else '外层 软件邻居');
 actual=[(outer,'Example Suite','Example Publisher','1.2.0.0'),(inner,'Example Suite','Example Publisher','2.0.0.0'),(adj,'Example Suite','Another Publisher','1.2.0.0')]
 records=[];pes=[];links=[]
 for idx,(root,name,publisher,version) in enumerate(actual):
  folder=root/('bin' if layout=='en' else '运行 文件')/('v1' if idx!=1 else 'version2');folder.mkdir(parents=True);entry=folder/'Main.exe';entry.write_bytes(b'INERT SCANNABLE FILE; NEVER RUN\n'+bytes([65+idx]));lnk=root/('Open.lnk' if layout=='en' else '正常 入口.lnk');lnk.write_bytes(('inert synthetic shortcut '+str(idx)).encode());records.append((root,name,publisher,version));pes.append((entry,name,publisher,version));links.append((lnk,entry))
 foreign=outer/('Foreign' if layout=='en' else '无关 软件')/'bin';foreign.mkdir(parents=True);bad=foreign/'Wrong.exe';bad.write_bytes(b'inert unrelated producer');bad_link=outer/'Foreign.lnk';bad_link.write_bytes(b'inert foreign shortcut');pes.append((bad,'Unrelated Product','Elsewhere','1.2.0.0'));links.append((bad_link,bad))
 helper=outer/'tools';helper.mkdir();h=helper/'Helper.exe';h.write_bytes(b'inert same product helper');pes.append((h,'Example Suite','Example Publisher','1.2.0.0'))
 for case,root in [('parent',tree),('self',outer)]:
  scope=d/case;scope.mkdir();(scope/'scope-root.txt').write_text(str(root));rel=lambda p:p.relative_to(root).as_posix() if p!=root else '.';under=lambda p:p==root or root in p.parents
  meta={'registry':[{'path':rel(p),'name':n,'publisher':u,'version':v} for p,n,u,v in records if under(p)],'pe':[{'path':rel(p),'name':n,'publisher':u,'version':v} for p,n,u,v in pes if under(p)],'shortcuts':[{'path':rel(l),'target':rel(e),'size':l.stat().st_size,'sha256':hashlib.sha256(l.read_bytes()).hexdigest()} for l,e in links if under(l) and under(e)],'expected':[rel(p) for p,*_ in records if under(p)],'wrong':rel(bad)}
  (scope/'provider.json').write_text(json.dumps(meta,ensure_ascii=False));stage=scope/'stage';stage.mkdir();res=subprocess.run([str(scanner),'--root',str(root),'--stage',str(stage),'--depth','32'],capture_output=True,check=True);(scope/'snapshot.json').write_bytes(res.stdout)
