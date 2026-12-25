"""Generate original R11 EN/ZH without changing frozen fixtures or expected values."""
import sys,json
from pathlib import Path
q,base,scanner=map(lambda x:Path(x).resolve(),sys.argv[1:])
sys.path[:0]=[str(q/'pandian-m1-v53-qa/fixture-tests/helpers'),str(q/'pandian-m1-dev/corpus')]
import generate,v52_endpoints as b
import subprocess
for layout in ('en','zh'):
 d=base/layout;d.mkdir(parents=True);r,f=b.exact_case(None,generate,d,layout,11,'fresh')
 for typ,value in [('provider',f.providers),('expect',f.expect)]:
  frozen=json.loads((q/'pandian-m1-dev/corpus/fixture-v1/test-plan'/f'R11-{layout}-fresh-{typ}.json').read_text())
  assert value==frozen,(layout,typ)
  (d/(typ+'.json')).write_text(json.dumps(value,ensure_ascii=False),encoding='utf8')
 stage=d/'stage';stage.mkdir()
 p=subprocess.run([str(scanner),'--root',str(r),'--stage',str(stage),'--depth','32'],capture_output=True,check=True)
 (d/'snapshot.json').write_bytes(p.stdout)
