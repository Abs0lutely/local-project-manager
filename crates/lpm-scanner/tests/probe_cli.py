"""Local engineering fixture: real CLI ZIP matching + optional 100k throughput."""
import argparse,json,resource,subprocess,tempfile,time,zipfile
from pathlib import Path
p=argparse.ArgumentParser()
p.add_argument("binary",type=Path)
p.add_argument("--benchmark",action="store_true")
a=p.parse_args()
binary=a.binary.absolute()
with tempfile.TemporaryDirectory(prefix="pandian-scanner-check-") as scratch:
    base=Path(scratch);root=base/"selection";stage=base/"staging";stage.mkdir()
    ready=root/"Extracted";ready.mkdir(parents=True)
    (ready/"main.py").write_bytes(b"# synthetic")
    (ready/"requirements.txt").write_bytes(b"")
    complete=root/"download.zip"
    with zipfile.ZipFile(complete,"w") as arc:
        for file in ready.iterdir():arc.write(file,file.name)
    (root/"broken.zip").write_bytes(complete.read_bytes()[:18])
    (root/"part.part1.rar").write_bytes(b"Rar!\x1a\x07\x01\x00")
    invoke=[binary,"--root",root,"--stage",stage]
    doc=json.loads(subprocess.check_output(invoke))
    rows={x["path"]:x for x in doc["observations"]}
    assert rows["download.zip"]["signals"]==["archive_complete"]
    assert rows["download.zip"]["details"]["archive_integrity"]=="structure_only"
    assert rows["download.zip"]["references"]==[{"target":"Extracted","relation":"archive_of"}]
    assert not rows["broken.zip"].get("signals")
    assert rows["part.part1.rar"]["signals"]==["archive_partial"]
    assert not (ready/"executed").exists()
    stop=base/"cancel"
    stop.touch()
    canceled=subprocess.run(invoke+["--cancel-file",stop],capture_output=True,check=False)
    result=json.loads(canceled.stdout)
    assert canceled.returncode==130 and result["run"]["status"]=="canceled" and not result["observations"]
    print("PASS: ZIP structure/unique stored byte relationship/partial RAR/unverified broken ZIP/explicit CLI cancellation")
    if a.benchmark:
        large=base/"many";large.mkdir()
        for i in range(100_000):(large/f"{i:06}.txt").touch()
        start=time.monotonic()
        run=subprocess.run([binary,"--root",large,"--stage",stage],stdout=subprocess.DEVNULL,check=True)
        elapsed=time.monotonic()-start
        peak=resource.getrusage(resource.RUSAGE_CHILDREN).ru_maxrss
        print(json.dumps({"environment":"Linux Dot cloud disposable synthesized empty-file tree; not Windows or NVMe certification",
            "files":100000,"elapsed_seconds":round(elapsed,3),"files_per_second":round(100000/elapsed),
            "peak_child_kib":peak,"compiled_build":"release" if "release" in str(binary) else "unknown"}))
