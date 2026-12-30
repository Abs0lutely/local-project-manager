/* Run from ui: node ../qa/check-issue5-overlap-renderer.mjs /absolute/actual-overlap-receipts */
import fs from 'node:fs';
import path from 'node:path';
import assert from 'node:assert/strict';
import {tmpdir} from 'node:os';
import {pathToFileURL} from 'node:url';
import {createRequire} from 'node:module';
const cwd=process.cwd();
const {build}=await import(pathToFileURL(path.join(cwd,'node_modules/esbuild/lib/main.js')));
const input=path.join(cwd,'src/simpleInventory.tsx');
const result=await build({stdin:{contents:fs.readFileSync(input,'utf8')+'\nexport {displayRows};',sourcefile:input,resolveDir:path.dirname(input),loader:'tsx'},
 bundle:true,loader:{'.css':'empty'},platform:'node',format:'cjs',write:false,logLevel:'warning'});
const out=path.join(fs.mkdtempSync(path.join(tmpdir(),'pandian-r07-overlap-renderer-')),'render.cjs');
fs.writeFileSync(out,result.outputFiles[0].text);
globalThis.CSS={supports:()=>false};
const {displayRows}=createRequire(import.meta.url)(out);
const receiptDir=process.argv[2],ids=new Map();
const stages=['selected','selected-unavailable','parent-positive','selected-negative','selected-no-recheck','parent-positive-again','selected-positive'];
for (const scenario of ['new-positive','new-negative','manual-preserved']) for (const stage of stages){
 const data=JSON.parse(fs.readFileSync(path.join(receiptDir,`${scenario}-${stage}.json`),'utf8'));
 const rows=displayRows(data.after).rows.filter(r=>r.name==='PhotoKit');assert.equal(rows.length,1);
 const row=rows[0],initial=displayRows(data.initial).rows.find(r=>r.name==='PhotoKit');
 assert.equal(row.id,initial.id,'existing display ID must not change');
 assert.equal(row.category,data.expected?'independent':'unclassified');
 assert.equal(Boolean(row.portableStatement),data.expected);
 if(data.expected){assert.equal(row.historical,data.historical);assert.match(row.archiveBasis,/本地说明 README.md/);}
 else if(stage==="selected-no-recheck"||(scenario==="new-negative"&&stage==="selected-unavailable")){
    assert.match(row.archiveBasis,/上次有效复查未确认便携来源，之后未重核/);
 }
 if(scenario==='manual-preserved'){assert.equal(row.manualCategory,'resource');assert.equal(row.manualIgnored,true);}
 assert.equal(row.mainEntry,undefined);assert.equal(row.installedBasis,undefined);
 assert.equal(row.crossScopeObservations.length,1);
 console.log(JSON.stringify({scenario,stage,id:row.id,category:row.category,historical:row.historical,
  alias_count:row.crossScopeObservations.length,proof_text:row.archiveBasis??null,manual_category:row.manualCategory??null,ignored:row.manualIgnored??null}));
}
const install=JSON.parse(fs.readFileSync(path.join(receiptDir,'install-priority.json'),'utf8'));
const strong=displayRows(install).rows.filter(r=>r.name==='PhotoKit');
// The frontend deliberately requires native Windows volume-GUID evidence
// for installation registration. The Linux synthetic-registry priority test
// must not be passed off as a Windows installed display.
assert.equal(strong.length,1);assert.equal(strong[0].category,'unclassified');assert.equal(strong[0].portableStatement,undefined);
assert.equal(install.items[0].group_evidence.automatic_installed_classification.category,'installed');
console.log(JSON.stringify({scenario:'install-priority',synthetic_registration_core_priority:true,category:strong[0].category,native_registry_verified:false}));
