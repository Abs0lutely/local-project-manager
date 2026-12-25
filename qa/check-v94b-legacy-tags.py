"""Actual SQLite pre-existing legacy tag data fixture only (not a user import).
Malformed/uncanonical existing tags must not be silently normalized by batch."""
import importlib.util,sys,tempfile,contextlib,sqlite3
from pathlib import Path
sp=importlib.util.spec_from_file_location("tags",Path(__file__).with_name("check-v94b-tags.py"));a=importlib.util.module_from_spec(sp);sp.loader.exec_module(a)
exe=Path(sys.argv[1]).absolute()
for layout in ("en","zh"):
 with tempfile.TemporaryDirectory(prefix="pd-v94b-old-tags-") as t:
  n=a.a.Driver(exe,Path(t));label="Archived Group" if layout=="en" else "历史 归档"
  # Seed historical metadata rows as explicit Given, never production scan.
  with contextlib.closing(sqlite3.connect(n.catalog/"catalog.sqlite3")) as c:
   c.execute("pragma foreign_keys=on")
   for ident,name,archive,raw in [("active","active","active",'["prior"]'),("arch","old","archived",'["prior"]'),("dup","duplicate legacy","active",'["A","a"]'),("raw","malformed legacy","active",'[" old "]')]:
    c.execute("insert into assets(id,slug,display_name,kind,archive_status,tags_json,quick_note,created_at,updated_at) values(?,?,?,'app',?,?,'preserve','t','t')",(ident,ident,name,archive,raw))
   c.commit()
  before=a.snap(n);v=a.view(n,page_size=100);assert v["unreadable_tag_assets"]==2 and {r["asset_id"] for r in v["items"] if not r["tags_readable"]}=={"dup","raw"}
  assert {r["asset_id"] for r in a.view(n,query="active")["items"]}=={"active"}
  for badid in ("dup","raw"):
   p=a.intent(n,["active",badid],label);assert a.reject(n,"asset","tag-preview",a.j(p))
   assert a.reject(n,"asset","tag-apply",a.j(p|{"digest":"0"*64,"confirm":True}))
   assert a.snap(n)==before
  p=a.intent(n,["active","arch"],label);pr=a.preview(n,p);assert pr["changed_count"]==2
  r=a.apply(n,p,pr);groups=a.view(n,tag=label,include_archived=True)
  assert groups["total_assets_in_view"]==2 and groups["total_main_assets"]==1 and groups["total_archived_assets"]==1
  assert a.view(n,tag=label)["total_assets_in_view"]==1
  assert n.call("search","--json-filter",a.j({"tags":[label],"archive_status":"all"}))["total_assets"]==2
  a.undo(n,r);new=a.assets(n)
  assert new["active"]["tags_json"]==new["arch"]["tags_json"]=='["prior"]'
  assert new["arch"]["archive_status"]=="archived" and new["dup"]["tags_json"]=='["A","a"]' and new["raw"]["tags_json"]=='[" old "]'
  assert n.sql("pragma user_version")==[(6,)]
  print(a.j({"layout":layout,"historical_given_only":True,"malformed_tag_preserved":True,"duplicate_semantic_legacy_preserved":True,"invalid_batch_zero_write":True,"name_filter_readonly":True,"archived_group_opt_in":True,"schema_6":True}),flush=True)
