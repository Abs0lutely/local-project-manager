"""Export exact frozen R20 fixture bytes, not modified expected answers."""
import base64,hashlib,json,sys
from pathlib import Path
q,dest=map(lambda x:Path(x).resolve(),sys.argv[1:])
sys.path[:0]=[str(q/'pandian-m1-v53-qa/fixture-tests/helpers'),str(q/'pandian-m1-dev/corpus')]
import generate,v52_endpoints as b
dest.mkdir(parents=True,exist_ok=False)
out={}
for layout in ('en','zh'):
 d=dest/layout;d.mkdir();r,f=b.exact_case(None,generate,d,layout,20,'fresh')
 for typ,value in [('provider',f.providers),('expect',f.expect)]:
  original=(q/'pandian-m1-dev/corpus/fixture-v1/test-plan'/f'R20-{layout}-fresh-{typ}.json')
  assert value==json.loads(original.read_text(encoding='utf8')),(layout,typ)
  (d/(typ+'.json')).write_bytes(original.read_bytes())
 files=[]
 for path in sorted(r.rglob('*')):
  if path.is_file():
   raw=path.read_bytes();files.append({'relative':path.relative_to(r).as_posix(),'base64':base64.b64encode(raw).decode(),'sha256':hashlib.sha256(raw).hexdigest()})
 out[layout]={'expect':f.expect,'provider':f.providers,'files':files}
(dest/'manifest.json').write_text(json.dumps(out,ensure_ascii=False,indent=2)+'\n',encoding='utf8')
print('frozen R20 EN/ZH input exact',[(k,len(v['files'])) for k,v in out.items()])
