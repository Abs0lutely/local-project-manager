"""V92 preparatory generic, inert jpackage Windows layout fixtures.
Do not treat layout as evidence of an actual running process or registry.
Parent registration must be separately confirmed and tested.
No existing directories overwritten, no candidate executed.
"""
import argparse,hashlib,json,struct,os,shutil
from pathlib import Path
def pe(tag):
 b=bytearray(128);b[:2]=b"MZ";struct.pack_into("<I",b,60,88);b[88:92]=b"PE\0\0"
 return bytes(b)+("INERT, NOT A RUNNABLE PE: "+tag).encode()
STANDARD_RELEASE='JAVA_VERSION="21.0.5"\nOS_NAME="Windows"\nOS_ARCH="x86_64"\nIMPLEMENTOR="Example OpenJDK"\nMODULES="java.base java.desktop"\n'
# This models the standard jpackage shape only. The synthetic .cfg deliberately
# contains a unique value whose existence can be observed but contents must
# never be inspected or persisted as relation evidence.
CONFIG_SENTINEL="V92_CONFIG_MUST_NOT_BE_READ_9c14fa94"
def image(root,launcher="ExampleApp",release=STANDARD_RELEASE,with_java=False,cfg_name=None):
 root.mkdir(parents=True)
 entry=root/(launcher+".exe");entry.write_bytes(pe("launcher"))
 app=root/"app";app.mkdir();cfg=app/((cfg_name or launcher)+".cfg");cfg.write_bytes(("[Application]\napp.classpath=$APPDIR/example.jar\n[JavaOptions]\njava-options=-Dexample="+CONFIG_SENTINEL+"\n").encode())
 (app/"example.jar").write_bytes(b"INERT application archive")
 rt=root/"runtime";(rt/"bin"/"server").mkdir(parents=True);(rt/"lib").mkdir()
 rel=rt/"release";rel.write_bytes(release.encode())
 jli=rt/"bin"/"jli.dll";jli.write_bytes(pe("native JLI metadata fixture"))
 vm=rt/"bin"/"server"/"jvm.dll";vm.write_bytes(pe("native JVM metadata fixture"))
 modules=rt/"lib"/"modules";modules.write_bytes(b"INERT jimage only physical metadata fixture")
 if with_java:
  for name in ("java.exe","javaw.exe","keytool.exe"):(rt/"bin"/name).write_bytes(pe("native commands optional "+name))
 return {"root":str(root),"launcher":str(entry),"cfg":str(cfg),"runtime":str(rt),"release":str(rel),"jli":str(jli),"jvm":str(vm),"modules":str(modules)}
def fixture(base,layout):
 l=lambda a,b:a if layout=="en" else b
 paths={}
 for key,name in [("plain",l("Installed app","已安装 软件")),("optional_java",l("Optional tool","可选 命令")),("bad_cfg",l("Wrong launcher configuration","错配 入口")),("bad_release",l("Duplicate release key","重复 版本")),("missing_modules",l("Incomplete runtime","不完整 运行时")),("missing_jli",l("Missing JLI","缺少 启动库")),("minimal_release",l("Minimal release","最小 版本")),("wrong_osarch",l("Wrong architecture","错误 架构")),("missing_base",l("No base module","缺少 基础")),("bad_version",l("Legacy version","无效 版本")),("bad_key",l("Unfamiliar key","陌生 字段")),("multi",l("Two runtimes","两个 环境")),("hardlinked_runtime",l("Physical duplicate","物理 链接")),("shared_java_cmd",l("Shared Java command","共享 Java 命令"))]:
  kwargs={"with_java":key=="optional_java","cfg_name":"OtherLauncher" if key=="bad_cfg" else None,"release":STANDARD_RELEASE+'JAVA_VERSION="99.9.9"\n' if key=="bad_release" else 'JAVA_VERSION="21.0.5"\nMODULES="java.base java.desktop"\n' if key=="minimal_release" else STANDARD_RELEASE.replace('OS_ARCH="x86_64"','OS_ARCH="aarch64"') if key=="wrong_osarch" else STANDARD_RELEASE.replace("java.base java.desktop","java.desktop") if key=="missing_base" else STANDARD_RELEASE.replace("21.0.5","1.8.0_999") if key=="bad_version" else STANDARD_RELEASE+'UNKNOWN_RUNTIME_OPTION="not-a-standard-release-key"\n' if key=="bad_key" else STANDARD_RELEASE}
  paths[key]=image(base/name,launcher=l("ExampleApp","示例 应用"),**kwargs)
 Path(paths["missing_modules"]["modules"]).unlink();Path(paths["missing_jli"]["jli"]).unlink()
 shutil.copytree(paths["multi"]["runtime"],Path(paths["multi"]["root"])/"other-runtime")
 # Standard cfg has a possible external runtime override; production may
 # observe its identity/size, never its contents or action. This is synthetic.
 cfg=Path(paths["plain"]["cfg"]);cfg.write_bytes(cfg.read_bytes()+b"app.runtime=elsewhere\n")
 ext=base/l("Independent JDK","独立 JDK");(ext/"bin"/"server").mkdir(parents=True);(ext/"lib").mkdir();(ext/"release").write_bytes(STANDARD_RELEASE.encode());(ext/"bin"/"java.exe").write_bytes(pe("standalone java command"));(ext/"lib"/"modules").write_bytes(b"INERT standalone module file")
 vm=Path(paths["hardlinked_runtime"]["jvm"]);ind=ext/"bin"/"server"/"jvm.dll";os.link(vm,ind)
 paths["independent"]={"root":str(ext),"jvm":str(ind)}
 os.link(ext/"bin"/"java.exe",Path(paths["shared_java_cmd"]["runtime"])/"bin"/"java.exe")
 outer=base/l("Outer application","外层 软件");paths["outer"]=image(outer)
 paths["nested"]=image(outer/l("Independent inner","独立 内层"),launcher="InnerApp")
 # No XML in any standard installed-image fixture. Labels are only about
 # structural evidence, not authenticated publisher, actual execution,
 # ownership, or permission to write formal relation rows.
 truth={"plain":"complete_layout_only","optional_java":"complete_layout_only","bad_cfg":"unknown","bad_release":"unknown","missing_modules":"unknown","missing_jli":"unknown","minimal_release":"complete_layout_only","wrong_osarch":"unknown","missing_base":"unknown","bad_version":"unknown","bad_key":"unknown","multi":"complete_layout_conflict","hardlinked_runtime":"not_exclusive_unknown","shared_java_cmd":"not_exclusive_unknown","independent":"independent_unknown_not_bundled","outer":"complete_layout_only","nested":"complete_layout_only"}
 return paths,truth
def run(base):
 base.mkdir(parents=True)
 doc={}
 for layout in ("en","zh"):
  root=base/layout;root.mkdir();paths,truth=fixture(root,layout);doc[layout]={"paths":paths,"truth":truth}
 # Freeze semantic labels independent of generated absolute filesystem path.
 frozen=json.dumps({k:v["truth"] for k,v in doc.items()},ensure_ascii=False,sort_keys=True).encode()
 (base/"truth.json").write_bytes(frozen);print(json.dumps({"oracle_sha256":hashlib.sha256(frozen).hexdigest(),"layouts":doc},ensure_ascii=False))
if __name__=="__main__":
 p=argparse.ArgumentParser();p.add_argument("new_directory",type=Path);a=p.parse_args();run(a.new_directory)
