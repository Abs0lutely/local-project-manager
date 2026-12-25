"""Real scanner, real local synthetic Git stores. Git is used by fixture setup only."""
import argparse
import json
import os
import subprocess
import tempfile
from pathlib import Path

parser=argparse.ArgumentParser()
parser.add_argument("scanner", type=Path)
a=parser.parse_args()
scanner=a.scanner.resolve()
git_env={**os.environ, "GIT_CONFIG_NOSYSTEM":"1", "GIT_CONFIG_GLOBAL":os.devnull,
         "GIT_AUTHOR_NAME":"Synthetic", "GIT_AUTHOR_EMAIL":"test@example.invalid",
         "GIT_COMMITTER_NAME":"Synthetic","GIT_COMMITTER_EMAIL":"test@example.invalid","GIT_TERMINAL_PROMPT":"0"}
def git(root,*args):
    subprocess.run(["git","-c",f"core.hooksPath={os.devnull}","-C",root,*args],env=git_env,
                   stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL,check=True)
def repo(path,label):
    path.mkdir(parents=True)
    git(path,"init","-b",label)
    (path/"main.txt").write_text("tracked synthetic baseline\n",encoding="utf-8")
    git(path,"add","--","main.txt")
    git(path,"commit","-m","fixture")
with tempfile.TemporaryDirectory(prefix="pandian-safe-git-") as temp:
    d=Path(temp);root=d/"fixture";stage=d/"stage";stage.mkdir()
    first=root/"first"/"same-name";second=root/"second"/"same-name"
    repo(first,"main");repo(second,"independent")
    linked=root/"third"/"same-name"
    linked.parent.mkdir()
    git(first,"worktree","add","-b","linked",str(linked))
    original=(first/".git"/"index").read_bytes()
    for path in [second,linked]:
        (path/"main.txt").write_text("actual tracked content changed\n",encoding="utf-8")
    def observe():
        doc=json.loads(subprocess.check_output([scanner,"--root",root,"--stage",stage]))
        candidates={x["path"]:x for x in doc["observations"] if x["kind"]=="directory"}
        return [candidates[k] for k in ("first/same-name","second/same-name","third/same-name")]
    statuses=lambda o:[x["details"]["git"]["dirty"] for x in o]
    data=observe()
    assert statuses(data)==[False,True,True],data
    assert data[2]["references"]==[{"target":"first/same-name","relation":"worktree_of"}], data[2]
    assert not data[1].get("references"),data[1]
    assert data[2]["details"]["git"]["branch"]=="linked"
    assert (first/".git"/"index").read_bytes()==original
    # Test only: explicitly enable a hook/filter command targeting the fixture
    # marker. The scanner itself must never source this config or run a command.
    canary=d/"unexpected-execution"
    core=first/".git/config"
    baseline=core.read_text()
    core.write_text(baseline+f'\n[filter "fixture"]\n  clean = echo forbidden > "{canary}"\n')
    assert statuses(observe())[0]=="unknown"
    assert not canary.exists()
    core.write_text(baseline)
    (first/"unclassified-ignored-or-untracked").write_bytes(b"not a confirmed tracked item")
    assert statuses(observe())[0]=="unknown"
    (first/"unclassified-ignored-or-untracked").unlink()
    # Index checksum read with original content, and raw mutations don't become proof.
    altered=bytearray(original); altered[17]^=1
    (first/".git"/"index").write_bytes(altered)
    assert statuses(observe())[0]=="unknown"
    assert (first/".git"/"index").read_bytes()==altered
print("PASS: real small Git clean/modified/independent same-name and linked worktree; unsafe config, untracked ambiguity and corrupt index remain unknown")
