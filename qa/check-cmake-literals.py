import tempfile,subprocess,sqlite3,json,sys
from pathlib import Path
exe=Path(sys.argv[1]).absolute()
default="project(Fixture)\nadd_subdirectory(libs/tool)\nadd_executable(Fixture main.cpp)\ntarget_link_libraries(Fixture PRIVATE Math)\n"
lib="add_library(Math STATIC file.cpp)\n"
cases={
 "simple":(default,lib,True),
 "multiline_valid":("project(Fixture)\nadd_subdirectory(\n libs/tool\n)\nadd_executable(Fixture\n main.cpp\n)\ntarget_link_libraries(\nFixture PRIVATE\nMath\n)", "add_library(\nMath STATIC\nfile.cpp\n)",True),
 "uppercase_valid":("PROJECT(Fixture)\nADD_SUBDIRECTORY(libs/tool)\nADD_EXECUTABLE(Fixture main.cpp)\nTARGET_LINK_LIBRARIES(Fixture PRIVATE Math)","ADD_LIBRARY(Math OBJECT file.cpp)",True),
 "line_comment_valid":(default+"# add_executable(Other main.cpp)\n",lib+"# ADD_EXECUTABLE(ignored file.cpp)\n",True),
 "if_false_parent":("if(FALSE)\n"+default+"endif()\n",lib,False),
 "if_false_child":(default,"if(FALSE)\n"+lib+"endif()\n",False),
 "function_parent":("function(declare)\n"+default+"endfunction()\n",lib,False),
 "macro_child":(default,"macro(declare)\n"+lib+"endmacro()\n",False),
 "bracket_comment":("#[[\n"+default+"\n]]\n",lib,False),
 "bracket_comment_child":(default,"#[=[\n"+lib+"\n]=]",False),
 "variable_link":(default.replace("PRIVATE Math","PRIVATE ${LIB}"),lib,False),
 "variable_subdir":(default.replace("libs/tool","${SUB}"),lib,False),
 "quote_nesting":(default,lib+'message("add_executable(x file.cpp)")',False),
 "parenthesis_nesting":(default,lib+"bad((arg))",False),
 "mixed_case_extra_executable":(default,lib+"ADD_EXECUTABLE(Other file.cpp)",False),
 "multiline_extra_executable":(default,lib+"add_executable(\nOther\nfile.cpp\n)",False),
 "unsupported_include":(default+"include(other.cmake)",lib,False),
 "only_commented_link":(default.replace("target_link_libraries","# target_link_libraries"),lib,False),
 "alias_imported":(default,"add_library(Math STATIC IMPORTED)",False),
 "exclude_from_all":(default,lib.replace("file.cpp","EXCLUDE_FROM_ALL file.cpp"),False),
 "missing_source":(default,lib.replace("file.cpp","missing.cpp"),False),
 "unlinked_same_name":(default.replace("PRIVATE Math","PRIVATE Other"),lib,False),
 "interface_not_linked":(default.replace("PRIVATE Math","INTERFACE Math"),lib,False),
 "duplicate_target":(default+"add_subdirectory(libs/second)\n",lib,False),
 "other_opaque_child":(default+"add_subdirectory(libs/second)\n",lib,False),
 "string_literal_opaque":(default.replace("libs/tool",'"libs/tool"'),lib,False),
 "unknown_toolchain_directive":("set(Maybe ON)\n"+default,lib,False),
 "truncated_file":(default,lib+"#"+"x"*9000,False),
}
counts=[]
for name,(top,child,expected) in cases.items():
 with tempfile.TemporaryDirectory(prefix="pd-cmake-v61-") as t:
  base=Path(t);scope=base/"scope";scope.mkdir();db=base/"db";db.mkdir();r=scope/"Application";r.mkdir();c=r/"libs/tool";c.mkdir(parents=True)
  (r/"CMakeLists.txt").write_text(top);(r/"main.cpp").write_text("int main() {return 0;}");(c/"CMakeLists.txt").write_text(child);(c/"file.cpp").write_text("// inert")
  if name in ("duplicate_target","other_opaque_child"):
   other=r/"libs/second";other.mkdir();(other/"file.cpp").write_text("// inert");(other/"CMakeLists.txt").write_text(lib if name=="duplicate_target" else "if(FALSE)\n"+lib+"endif()")
  def call(*a):
   p=subprocess.run([str(exe),"--json","--data-dir",str(db),*map(str,a)],capture_output=True,text=True,timeout=60);v=json.loads(p.stdout);assert v["ok"],v;return v["data"]
  call("init");rid=call("root","add",scope,"--depth",12)["root_id"];job=call("discovery","prepare",rid,"--confirm")["task_id"];done=call("discovery","run",job);assert done["status"]=="completed",done
  sid=done["results"][0]["session_id"]
  with sqlite3.connect(db/"catalog.sqlite3") as conn:rows={json.loads(v)["path"]:(json.loads(v),tier) for v,tier in conn.execute("select proposed_asset_json,tier from discovery_candidates where scan_id=?",(sid,))}; assets=conn.execute("select count(*) from assets").fetchone()[0]
  rel=call("discovery","query",json.dumps({"method":"discovery.relations","params":{"root_id":rid,"session_id":sid,"include_local_labels":True,"page":1,"page_size":100}}))
  edge=[x for x in rel["items"] if x["kind"]=="bundled_component"];c=rows.get("Application/libs/tool")
  if expected:assert len(edge)==1 and c and c[0]["owner"]=="Application" and c[0]["kind"]=="component" and c[1]=="excluded_log",(name,edge,c)
  else:assert not edge and c and c[0]["owner"] is None and c[0]["kind"]!="component",(name,edge,c,rows)
  assert assets==0
  counts.append({"case":name,"expected_literal_component":expected,"actual_component":bool(edge),"candidate_visible":c is not None,"candidate_kind":c[0]["kind"],"tier":c[1],"auto_assets":assets})
print(json.dumps({"cases":counts,"passed":len(counts),"positive":sum(x["expected_literal_component"] for x in counts),"negative":sum(not x["expected_literal_component"] for x in counts),"execution":"no CMake, no target commands; all fixtures actual filesystem + CLI + SQLite"},ensure_ascii=False,indent=2))
