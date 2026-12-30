"""Only generates/updates inert ordinary UI qualification data. Never executes it.
Run as: python issue5-ordinary-windows-fixture.py G:\\dot-software-tests\\R07-<new> STAGE
Stage 1 creates a NEW root. Stages 2–5 update only the generated PhotoKit README/script.
Choose the same ROOT in ordinary GUI each stage; use an isolated catalog, not a real ledger.
"""
import argparse, hashlib, json, os
from pathlib import Path
p = argparse.ArgumentParser(description=__doc__)
p.add_argument("root", type=Path)
p.add_argument("stage", type=int, choices=range(1, 6))
p.add_argument("--start-unknown",action="store_true",help="Stage 1 no source; Stage 2 writes original source to test overlapping root refresh")
a = p.parse_args()
assert os.name == "nt", "Windows fixture helper only; Linux uses independent core regression"
root = a.root.absolute()
nested=root.name=="Programs" and root.parent.name.startswith("R07-") and root.parent.parent.name.lower()=="dot-software-tests"
direct=root.name.startswith("R07-") and root.parent.name.lower()=="dot-software-tests"
assert root.drive.upper() == "G:" and (nested or direct) and ".." not in root.parts
test_area=root.parent.parent if nested else root.parent
assert not test_area.is_symlink() and not root.is_symlink()
if nested:
    assert not root.parent.is_symlink()
    if a.stage==1:root.parent.mkdir(exist_ok=False) # isolated envelope, not entire test area
assert not a.start_unknown or a.stage==1
original = "PhotoKit 官方便携版，解压后直接运行 PhotoKit.exe。"
def header():
    # Matching static PE header only. No code or runnable entry, never launch.
    b=bytearray(512); b[:2]=b"MZ"; b[60:64]=(64).to_bytes(4,"little"); b[64:68]=b"PE\0\0"
    for n,v in [(68,0x8664),(70,1),(84,112),(86,0x22),(88,0x20b),(156,2)]:
        b[n:n+2]=v.to_bytes(2,"little")
    return bytes(b)
def fixture(folder, exe, text):
    d=root/folder;d.mkdir()
    (d/exe).write_bytes(header())
    (d/"README.md").write_text(text, encoding="utf-8", newline="\n")
def digest(f):return hashlib.sha256(f.read_bytes()).hexdigest()
photo=root/"PhotoKit"
marker=root/"R07-generated-fixture.json"
if a.stage==1:
    root.mkdir(exist_ok=False)
    fixture("PhotoKit","PhotoKit.exe","Version information." if a.start_unknown else original)
    fixture("NormalControl","North Edit.exe","North Edit 官方便携版, 解压后启动 North Edit.exe。")
    fixture("EnglishControl","Main.exe","Official portable edition distributed directly by the publisher; unzip and run Main.exe.")
    fixture("UnknownControl","Main.exe","Version information.")
    fixture("NegativeControl","PhotoKit 非.exe","PhotoKit 非官方便携版，解压后直接运行 PhotoKit 非.exe。")
    fixture("MissingNameControl","Other.exe",original)
    fixture("ThirdPartyControl","Kit.exe","Third-party repack by Some Studio; run start.cmd.")
    (root/"ThirdPartyControl"/"start.cmd").write_text("REM inert",encoding="utf-8")
    source=root/"NodeSource";(source/"src").mkdir(parents=True)
    (source/"package.json").write_text('{"name":"ordinary-source","private":true,"scripts":{"start":"node src/index.js"}}',encoding="utf-8")
    (source/"src"/"index.js").write_text("// inert source",encoding="utf-8")
    st=(photo/"PhotoKit.exe").stat()
    marker.write_text(json.dumps({"exe_id":[st.st_dev,st.st_ino],"exe_sha256":digest(photo/"PhotoKit.exe"),"stage":1,"start_unknown":a.start_unknown}),encoding="utf-8")
else:
    old=json.loads(marker.read_text(encoding="utf-8"))
    assert old["stage"]==a.stage-1, "Use stages in order on the same freshly generated root"
    st=(photo/"PhotoKit.exe").stat()
    assert old["exe_id"]==[st.st_dev,st.st_ino] and old["exe_sha256"]==digest(photo/"PhotoKit.exe")
    if a.stage==2:
        (photo/"start.cmd").write_text("PhotoKit.exe --portable",encoding="utf-8")
        if old.get("start_unknown"):(photo/"README.md").write_text(original,encoding="utf-8")
    if a.stage==3:(photo/"README.md").write_text(original+"\n请勿下载第三方整合包。",encoding="utf-8")
    if a.stage==4:(photo/"README.md").write_text(original+"字"*8192,encoding="utf-8")
    if a.stage==5:(photo/"README.md").write_text("Version information.",encoding="utf-8")
    old["stage"]=a.stage;marker.write_text(json.dumps(old),encoding="utf-8")
print(json.dumps({"stage":a.stage,"root":str(root),"directory_id":[photo.stat().st_dev,photo.stat().st_ino],
 "exe":json.loads(marker.read_text(encoding="utf-8")),"readme_sha256":digest(photo/"README.md"),"fixture_execution":False},ensure_ascii=False))
