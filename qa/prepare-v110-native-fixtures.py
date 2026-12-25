"""Create real tiny protected originals via current CLI, hand explicit own
fixture request to production desktop dispatch integration test. No removals."""
import importlib.util,json,sys,tempfile
from pathlib import Path
spec=importlib.util.spec_from_file_location("t",Path(__file__).with_name("check-v110-project-file-trial.py"));t=importlib.util.module_from_spec(spec);spec.loader.exec_module(t)
exe,root=map(lambda x:Path(x).resolve(),sys.argv[1:]);root.mkdir();items=[]
for layout in ("en","zh"):
 base=Path(tempfile.mkdtemp(prefix=layout+"-",dir=root));n,d,aid,did,path,one,dst,args=t.b.setup(exe,base,layout);trial=base/("native-trial" if layout=="en" else "原生 试恢复");trial.mkdir()
 items.append({"layout":layout,"catalog":n.catalog.as_posix(),"original":one.as_posix(),"backup_path":(dst/args["target_name"]).as_posix(),"backup_request":args,"trial_parent":trial.as_posix()})
(root/"fixture.json").write_text(json.dumps(items,ensure_ascii=False,indent=2))
print(root/"fixture.json")
