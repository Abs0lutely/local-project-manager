"""Original test driver with deliberate new project_files row projected out of
its pre-V109 table-equality assertion. Separate V109 tests verify exact new record."""
import importlib.util, json, sys,tempfile
from pathlib import Path
spec=importlib.util.spec_from_file_location("v108",Path(__file__).with_name("check-v108-user-backup.py"));m=importlib.util.module_from_spec(spec);spec.loader.exec_module(m)
prior=m.snap
def projected(n):
 v=prior(n);cols=[r[1] for r in n.sql("PRAGMA table_info(backup_records)")];i=cols.index("backup_scope")
 v["backup_records"]=[r for r in v["backup_records"] if r[i]!="project_files"];return v
m.snap=projected
exe=Path(sys.argv[1]).resolve();root=Path(sys.argv[2]).resolve();root.mkdir()
def new(s):return Path(tempfile.mkdtemp(prefix=s+"-",dir=root))
for layout in ("en","zh"):
 for fn in (m.case,m.positive,m.write_failure):print(m.j(fn(exe,new(layout+fn.__name__),layout)|{"deliberate_project_files_rows_projected_out":True}),flush=True)
 for mode in ("expired","target_created_after_preview","target_parent_replaced","source_same_identity_changed","source_replaced_equal_bytes","metadata_revision_changed","after_queue_target_created"):print(m.j(m.independently_reject(exe,new(layout+mode),layout,mode)),flush=True)
 print(m.j(m.positive(exe,new(layout+"other-volume"),layout,True)|{"deliberate_project_files_rows_projected_out":True}),flush=True)
 for mode in ("cancel","kill"):print(m.j(m.mid_worker(exe,new(layout+mode),layout,mode)),flush=True)
 for mode in ("extra_xattr","expire_after_queue"):print(m.j(m.extra_neg(exe,new(layout+mode),layout,mode)),flush=True)
