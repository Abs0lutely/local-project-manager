/* Run from ui after npm ci: node ../qa/check-issue5-ordinary-renderer.mjs /absolute/actual-core-receipts */
// Uses the actual catalog JSON and production renderer; no Tauri RPC or Windows simulation.
import fs from 'node:fs';
import path from 'node:path';
import assert from 'node:assert/strict';
import {pathToFileURL} from 'node:url';
const cwd=process.cwd();
const {build}=await import(pathToFileURL(path.join(cwd,'node_modules/esbuild/lib/main.js')));
const input=path.join(cwd,'src/simpleInventory.tsx');
const result=await build({stdin:{contents:fs.readFileSync(input,'utf8')+'\nexport {displayRows,confirmed};',sourcefile:input,resolveDir:path.dirname(input),loader:'tsx'},
 bundle:true,loader:{'.css':'empty'},platform:'node',format:'cjs',write:false,logLevel:'warning'});
const {tmpdir}=await import('node:os');
const outfile=path.join(fs.mkdtempSync(path.join(tmpdir(),'pandian-r07-renderer-')),'real-renderer.cjs');
fs.writeFileSync(outfile,result.outputFiles[0].text);
const {createRequire}=await import('node:module');
globalThis.CSS={supports:()=>false}; // Node-only platform capability; no classification data is mocked.
const {displayRows}=createRequire(import.meta.url)(outfile);
const receiptDir=process.argv[2];
let id;
for(let stage=1;stage<=5;stage++){
 const raw=JSON.parse(fs.readFileSync(path.join(receiptDir,`stage-${stage}-list.json`),'utf8'));
 const view=displayRows(raw);
 const rows=view.rows.filter(r=>r.name==='PhotoKit');
 assert.equal(rows.length,1);
 const row=rows[0];id??=row.id;assert.equal(id,row.id);
 assert.equal(row.mainEntry,undefined,'No automatic launch authorization');
 assert.equal(row.installedBasis,undefined,'No installed registration');
 assert.equal(row.category,stage===5?'unclassified':'independent');
 assert.equal(Boolean(row.portableStatement),stage!==5);
 if(stage<4){assert.match(row.archiveBasis,/本地说明 README.md/);assert.match(row.archiveBasis,/未验证发布方或运行/);}
 if(stage===4){assert.equal(row.historical,true);assert.match(row.archiveBasis,/上次来源声明/);}
 if(stage>1){const h=view.rows.find(r=>r.name==='NewHoldout');assert.equal(h.manualCategory,'resource');assert.equal(h.manualIgnored,true);}
 console.log(JSON.stringify({stage,category:row.category,historical:row.historical,id,launch:row.mainEntry??null,registration:row.installedBasis??null,proof_text:row.archiveBasis??null}));
}
