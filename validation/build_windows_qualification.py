"""Create a source-pinned offline test kit, not an installer. Supply local toolchain & vetted licenses."""
import argparse, hashlib, json, os, pathlib, shutil, subprocess, sys, tempfile, zipfile
P=pathlib.Path
ROOT=P(__file__).resolve().parents[1]
V1="47133eaf8ae1765daf8ac2c5ac4eb7c12745fe43c4b6289eae1ca31b968bc0c2"
def sha(p):return hashlib.sha256(p.read_bytes()).hexdigest()
def artifacts(package,args,profile,target):
    cmd=['cargo']+args+['--locked','--offline','--target',target,'-p',package,'--message-format=json-render-diagnostics']+profile
    r=subprocess.run(cmd,cwd=ROOT,stdout=subprocess.PIPE,text=True,check=True)
    result={}
    for line in r.stdout.splitlines():
        x=json.loads(line)
        if x.get('reason')=='compiler-artifact' and x.get('executable'):
            p=P(x['executable'])
            if p.is_file():result[x['target']['name']]=p
    return result
def main():
    ap=argparse.ArgumentParser(description=__doc__);ap.add_argument('--frozen-v1-cli',type=P,required=True);ap.add_argument('--licenses',type=P,required=True);ap.add_argument('--out',type=P,required=True);a=ap.parse_args()
    if a.out.exists() or not a.out.parent.is_dir():raise ValueError('output must be fresh in an existing directory')
    if sha(a.frozen_v1_cli)!=V1:raise ValueError('not the validated M0.3 CLI')
    if not a.licenses.is_dir() or not any(a.licenses.rglob('*LICENSE*')):raise ValueError('complete notices directory required')
    target='x86_64-pc-windows-gnu'; ot=artifacts('lpm-os-win',['test','--no-run','--tests'],[],target)
    ct=artifacts('lpm-core',['test','--no-run','--test','schema_upgrade'],[],target)
    cu=artifacts('lpm-core',['test','--no-run','--lib'],[],target)
    cli=artifacts('lpm-cli',['build','--bin','lpm'],['--release'],target)
    bins={'os-unit.exe':ot['lpm_os_win'],'os-sandbox.exe':ot['windows_sandbox'],'credential-policy.exe':ot['credential_policy'],
          'schema-upgrade.exe':ct['schema_upgrade'],'core-faults.exe':cu['lpm_core'],'lpm-v1.exe':a.frozen_v1_cli,'lpm-next.exe':cli['lpm']}
    srcfiles=[p for top in ['crates','migrations','validation'] for p in (ROOT/top).rglob('*') if p.is_file() and p.suffix in ('.rs','.toml','.sql','.py','.ps1') and not any(s in ('target','gen','__pycache__') for s in p.parts)]
    srcfiles += [ROOT/'Cargo.lock',ROOT/'Cargo.toml']
    man=json.dumps({'schema_version':1,'product':'unreleased_m0_engineering_fixture','target':target,'tools':{k:sha(p) for k,p in bins.items()},'source_files_sha256':{str(p.relative_to(ROOT).as_posix()):sha(p) for p in sorted(srcfiles)}},indent=2,sort_keys=True).encode()
    with zipfile.ZipFile(a.out,'x',zipfile.ZIP_DEFLATED,compresslevel=7,strict_timestamps=False) as z:
        z.writestr('qualification.json',man)
        for k,p in bins.items():
            if p.read_bytes()[:2]!=b'MZ':raise ValueError('not PE')
            z.write(p,k)
        for n in ['Windows-Adapter-Qualification.ps1','WINDOWS-ADAPTER-QUALIFICATION.md']:z.write(ROOT/'validation'/n,n)
        for p in sorted(a.licenses.rglob('*')):
            if p.is_file() and not p.is_symlink():z.write(p,'licenses/'+p.relative_to(a.licenses).as_posix())
    with zipfile.ZipFile(a.out) as z:
        assert z.testzip() is None
        for n,p in bins.items():assert hashlib.sha256(z.read(n)).hexdigest()==sha(p)
    print(json.dumps({'manifest_sha256':hashlib.sha256(man).hexdigest(),'zip_sha256':sha(a.out),'size':a.out.stat().st_size,'source_inputs':len(srcfiles)},indent=2))
if __name__=='__main__':main()
