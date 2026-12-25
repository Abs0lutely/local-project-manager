"""Generate original R01 EN/ZH without changing frozen fixtures or expected values."""
import sys,json,hashlib
from pathlib import Path
q,base,scanner=map(lambda x:Path(x).resolve(),sys.argv[1:])
sys.path[:0]=[str(q/'pandian-m1-v53-qa/fixture-tests/helpers'),str(q/'pandian-m1-dev/corpus')]
import generate,v52_endpoints as b
import subprocess
for layout in ('en','zh'):
 d=base/layout;d.mkdir(parents=True);r,f=b.exact_case(None,generate,d,layout,1,'fresh')
 for typ,value in [('provider',f.providers),('expect',f.expect)]:
  frozen=json.loads((q/'pandian-m1-dev/corpus/fixture-v1/test-plan'/f'R01-{layout}-fresh-{typ}.json').read_text())
  assert value==frozen,(layout,typ)
  (d/(typ+'.json')).write_text(json.dumps(value,ensure_ascii=False),encoding='utf8')
 # Frozen providers store shortcut paths in the sidecar, not on disk.
 # Only this test creates inert placeholders. Native Windows lab uses real links.
 links={}
 for l in f.providers['shortcuts']:
  raw=('inert frozen test transport '+l['path']+' -> '+l['target']).encode()
  (r/l['path']).write_bytes(raw)
  links[l['path']]={'size':len(raw),'sha256':hashlib.sha256(raw).hexdigest()}
 (d/'shortcut-witnesses.json').write_text(json.dumps(links),encoding='utf8')
 stage=d/'stage';stage.mkdir()
 p=subprocess.run([str(scanner),'--root',str(r),'--stage',str(stage),'--depth','32'],capture_output=True,check=True)
 (d/'snapshot.json').write_bytes(p.stdout)
