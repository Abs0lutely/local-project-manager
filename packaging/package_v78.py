"""Package only V90 actual same-source Windows GUI/CLI and verified notices.
The earlier verified qualification archive supplies only its matching WebView2 loader and
exact-lock fallback license notices; no old program executable is redistributed."""
import argparse,hashlib,json,os,shutil,subprocess,tomllib,zipfile
from pathlib import Path
ROOT=Path(__file__).resolve().parents[1]
def sha(p):return hashlib.sha256(Path(p).read_bytes()).hexdigest()
def hashbytes(b):return hashlib.sha256(b).hexdigest()
def notices(args,old,zpayload):
 m=json.loads(args.metadata.read_text());pkgs={x['id']:x for x in m['packages']};nodes={x['id']:x for x in m['resolve']['nodes']}
 todo=[i for i,x in pkgs.items() if x['name'] in ('lpm-desktop','lpm-cli') and not x.get('source')];seen=set()
 while todo:
  i=todo.pop()
  if i in seen:continue
  seen.add(i);todo.extend(nodes[i]['dependencies'])
 lock=tomllib.loads((ROOT/'Cargo.lock').read_text());checks={(x['name'],x['version']):x.get('checksum') for x in lock['package']}
 prior={ (v['name'],v['version']):v for v in json.loads(old.read('licenses/RUST-DEPENDENCIES.json')) }
 out=zpayload/'licenses';out.mkdir()
 inv=[]
 for x in sorted((pkgs[i] for i in seen if pkgs[i].get('source')),key=lambda x:(x['name'],x['version'])):
  name=f"{x['name']}-{x['version']}";ck=checks[(x['name'],x['version'])]
  cache=list(args.cargo_cache.glob('*/'+name+'.crate'))
  if len(cache)!=1 or sha(cache[0])!=ck:raise ValueError('locked crate hash not verified '+name)
  path=Path(x['manifest_path']).parent;dst=out/'rust-crates'/name;dst.mkdir(parents=True)
  files=[f for f in path.iterdir() if f.is_file() and (f.name.upper().startswith(('LICENSE','LICENCE','COPYING','NOTICE','UNLICENSE')) or f.name.upper() in ('APACHE-LICENSE','MIT-LICENSE'))]
  if files:
   for f in files:shutil.copy2(f,dst/f.name)
  else:
   receipt=prior.get((x['name'],x['version']));prefix=f'licenses/rust-crates/{name}/';names=[n for n in old.namelist() if n.startswith(prefix) and not n.endswith('/')]
   if not receipt or receipt['crate_sha256']!=ck or not names:raise ValueError('missing exact license notice '+name)
   for n in names:(dst/Path(n).name).write_bytes(old.read(n))
  inv.append({'name':x['name'],'version':x['version'],'license':x.get('license'),'repository':x.get('repository'),'crate_sha256':ck})
  if 'MPL-2.0' in (x.get('license') or ''):
   dst=out/'mpl-covered-source';dst.mkdir(exist_ok=True);shutil.copy2(cache[0],dst/(name+'.crate'))
 (out/'RUST-DEPENDENCIES.json').write_text(json.dumps(inv,indent=2,ensure_ascii=False))
 for name in ('react','react-dom','scheduler','@tauri-apps/api','vite'):
  src=ROOT/'ui/node_modules'/name;dst=out/'npm'/name.replace('/','_');dst.mkdir(parents=True)
  fs=[f for f in src.iterdir() if f.is_file() and f.name.upper().startswith(('LICENSE','LICENCE','COPYING','NOTICE'))]
  if not fs:raise ValueError('missing JS runtime license '+name)
  for f in fs:shutil.copy2(f,dst/f.name)
 dst=out/'rust-toolchain';dst.mkdir()
 for n in ('COPYRIGHT-library.html','COPYRIGHT.html'):
  f=args.rust_root/'share/doc/rust'/n
  if f.is_file():shutil.copy2(f,dst/n)
  else:
   # Same release 1.100.1 already verified in historical package; only notices.
   (dst/n).write_bytes(old.read('licenses/rust-toolchain/'+n))
 dst=out/'mingw-toolchain';dst.mkdir()
 for p in sorted((args.mingw/'usr/share/doc').iterdir()):
  if p.name.startswith(('gcc-mingw','g++-mingw','mingw-w64','binutils-mingw')):
   f=p/'copyright'
   if f.is_file():shutil.copy2(f,dst/(p.name+'-copyright.txt'))
 if not list(dst.iterdir()):raise ValueError('missing actual MinGW notices')
 dst=out/'installer-toolchain';dst.mkdir()
 for n in ('nsis','nsis-common'):
  f=args.nsis/'usr/share/doc'/n/'copyright'
  if not f.is_file():raise ValueError('missing verified installer notice '+n)
  shutil.copy2(f,dst/(n+'-copyright.txt'))
 print('Verified license dependency closure:',len(inv))
def main():
 p=argparse.ArgumentParser();p.add_argument('--qualification-drive',required=True,type=lambda v:v.upper() if len(v)==2 and v[0].isascii() and v[0].isalpha() and v[1]==':' else p.error('expected a local fixed drive letter and colon'))
 for k in ('build','output','metadata','cargo-cache','mingw','rust-root','nsis','m04-portable','source-manifest'):p.add_argument('--'+k,required=True,type=Path)
 a=p.parse_args();d=a.output.resolve();d.mkdir(parents=True,exist_ok=False);payload=d/'payload';payload.mkdir()
 for n in ('lpm-desktop.exe','lpm.exe'):
  f=a.build/n
  if f.read_bytes()[:2]!=b'MZ':raise ValueError('not a PE '+n)
  shutil.copy2(f,payload/n)
 source=json.loads(a.source_manifest.read_text())
 for k,h in source.items():
  if sha(ROOT/k)!=h:raise ValueError('source changed '+k)
 with zipfile.ZipFile(a.m04_portable) as old:
  assert old.testzip() is None
  loader=old.read('WebView2Loader.dll')
  assert hashbytes(loader)=='86545b66cdb0603bc26b626fb9ad610cb6e71f28d468f5ea66df23b03dda96d5'
  lock=tomllib.loads((ROOT/'Cargo.lock').read_text());assert any(x['name']=='webview2-com-sys' and x['version']=='0.39.1' and x['checksum']=='b3a07132775117d6065853d9d1178157b8c90e228de47129d6bce2c7edebedfb' for x in lock['package'])
  (payload/'WebView2Loader.dll').write_bytes(loader)
  notices(a,old,payload)
  for n in ('MICROSOFT-WEBVIEW2-SDK-LICENSE.txt','MICROSOFT-WEBVIEW2-SOURCE.txt'):(payload/'licenses'/n).write_bytes(old.read('licenses/'+n))
 (payload/'V90-INSTALLED.marker').write_text('PandianNativeV90Qualification-C9D90B6A\n')
 shutil.copy2(ROOT/'packaging/README-WINDOWS.md',payload/'README-WINDOWS.md')
 shutil.copy2(ROOT/'packaging/WINDOWS-QUALIFICATION.md',payload/'WINDOWS-QUALIFICATION.md')
 shutil.copy2(a.source_manifest,payload/'SOURCE-SHA256.json')
 manifest={'version':'V90-qualification','target':'x86_64-pc-windows-gnu','source_manifest_sha256':sha(a.source_manifest),'verification':'Development packaging only. This packaging step does not verify the input binary provenance or run Windows acceptance.','files':{f.relative_to(payload).as_posix():sha(f) for f in sorted(payload.rglob('*')) if f.is_file()}}
 (payload/'build-info.json').write_text(json.dumps(manifest,indent=2))
 setup=d/'Pandian-V90-Windows-x64-Setup.exe'
 env=os.environ.copy();env['NSISDIR']=str(a.nsis/'usr/share/nsis')
 subprocess.run([str(a.nsis/'usr/bin/makensis'),'-V3',f'-DQUAL_DRIVE={a.qualification_drive}',f'-DOUT={setup}',f'-DPAYLOAD={payload}',str(ROOT/'packaging/setup.nsi')],check=True,env=env)
 assert setup.read_bytes()[:2]==b'MZ'
 portable=d/'Pandian-V90-Windows-x64-Portable.zip'
 with zipfile.ZipFile(portable,'w',zipfile.ZIP_DEFLATED,strict_timestamps=False) as z:
  for f in sorted(payload.rglob('*')):
   if f.is_file() and f.name not in ('V90-INSTALLED.marker','build-info.json'):z.write(f,f.relative_to(payload).as_posix())
  z.writestr('V90-PORTABLE.marker',b'PandianV90PortablePreview\n')
  z.writestr('portable-data/m0-catalog/',b'')
  z.writestr('Start-portable.cmd','@echo off\r\nstart "" "%~dp0lpm-desktop.exe" --portable-data\r\n')
 with zipfile.ZipFile(portable,'a',zipfile.ZIP_DEFLATED) as z:
  data={n:hashbytes(z.read(n)) for n in z.namelist() if not n.endswith('/')}
  z.writestr('build-info.json',json.dumps({'version':'V90-portable-qualification','target':'x86_64-pc-windows-gnu','schema_version':6,'business_source_sha256':'85882576b1a51dcc01a4c48ae20ff24db83e85d386ab2d5ba265e012f0ab8b75','verification':'Cross-built, actual Win launch pending','files':data},indent=2))
 with zipfile.ZipFile(portable) as z:
  assert z.testzip() is None
  rec=json.loads(z.read('build-info.json'));assert all(hashbytes(z.read(k))==h for k,h in rec['files'].items())
  assert z.read('lpm-desktop.exe')==(payload/'lpm-desktop.exe').read_bytes() and z.read('lpm.exe')==(payload/'lpm.exe').read_bytes()
  assert 'V90-INSTALLED.marker' not in z.namelist() and 'portable-data/m0-catalog/' in z.namelist()
 (d/'SHA256SUMS.txt').write_text(''.join(f'{sha(f)}  {f.name}\n' for f in (setup,portable)))
 print((d/'SHA256SUMS.txt').read_text())
if __name__=='__main__':main()
