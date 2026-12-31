// Additive audit for the ordinary dispatcher. The legacy qa/audit-native-rpc
// extractor inspects only the advanced lib.rs map and is intentionally unchanged.
const fs=require('node:fs'), path=require('node:path'), assert=require('node:assert/strict');
const root=path.resolve(__dirname,'../..');
const ts=require(path.join(root,'ui/node_modules/typescript'));
const load=f=>fs.readFileSync(path.join(root,f),'utf8');
const source=load('crates/lpm-desktop/src/simple_inventory.rs'), advanced=load('crates/lpm-desktop/src/lib.rs'), rpc=load('ui/src/rpc.ts');
const expected={
 'scope.simple_batch_visibility_preview':['candidate_ids','ignored','expected_revision'],
 'scope.simple_batch_visibility_apply':['candidate_ids','ignored','expected_revision','digest','confirm'],
 'scope.simple_batch_visibility_undo_preview':[],
 'scope.simple_batch_visibility_undo':['batch_id','expected_revision','confirm'],
};
const parsed=ts.createSourceFile('rpc.ts',rpc,ts.ScriptTarget.Latest,true);
const params=parsed.statements.find(n=>ts.isTypeAliasDeclaration(n)&&n.name.text==='Params').type.members;
const methods=Object.keys(expected);
const recognition=source.slice(source.indexOf('pub fn is_simple_request'),source.indexOf('fn candidate_id'));
const validation=source.slice(source.indexOf('let method = match req.method.as_str()'),source.indexOf('if method=="scope.simple_cancel_cwd"'));
const execution=source.slice(source.indexOf('if matches!(method,"scope.simple_batch_visibility_preview"'),source.indexOf('if matches!(method,"scope.simple_batch_category_preview"'));
const visibilityParser=source.slice(source.indexOf('fn batch_visibility_params('),source.indexOf('fn batch_category_undo_params('));
const undoParser=source.slice(source.indexOf('fn batch_category_undo_params('),source.indexOf('fn resource_assign('));
for(const [m,fields] of Object.entries(expected)){
 const t=params.find(n=>n.name?.text===m);
 assert(t,m+' missing typed method');
 assert.deepEqual(ts.isTypeLiteralNode(t.type)?t.type.members.map(x=>x.name.text).sort():[],fields.slice().sort(),m+' typed mismatch');
 assert(recognition.includes('"'+m+'"'),m+' not recognized by ordinary router');
 assert(validation.includes('"'+m+'"'),m+' missing validation');
 assert(execution.includes('"'+m+'"'),m+' missing execution');
 assert(!advanced.includes('"'+m+'"'),m+' exposed through advanced router');
}
for(const field of ['candidate_ids','ignored','expected_revision','digest','confirm'])assert(visibilityParser.includes('get("'+field+'")'),'parser missing '+field);
for(const field of ['batch_id','expected_revision','confirm'])assert(undoParser.includes('get("'+field+'")'),'undo parser missing '+field);
for(const required of ['len()==if apply{5}else{3}','ids.len()<=500','!seen.insert(id)','as_bool()!=Some(true)','valid_candidate_id','filter(|v|*v>0)'])assert(visibilityParser.includes(required),'missing '+required);
assert(undoParser.includes('o.len()==3')&&undoParser.includes('id.len()==32')&&undoParser.includes('as_bool()!=Some(true)'));
assert(execution.includes('has_active_scan_batch()')&&execution.includes('.normal_cwd_catalog()')&&execution.includes('apply_batch_visibility')&&execution.includes('undo_batch_visibility'));
const calls=[];
const src=ts.createSourceFile('simpleInventory.tsx',load('ui/src/simpleInventory.tsx'),ts.ScriptTarget.Latest,true,ts.ScriptKind.TSX);
function walk(n){
 if(ts.isCallExpression(n)&&ts.isIdentifier(n.expression)&&n.expression.text==='rpc'&&ts.isStringLiteral(n.arguments[0])&&methods.includes(n.arguments[0].text)){
  const method=n.arguments[0].text,obj=n.arguments[1];assert(ts.isObjectLiteralExpression(obj),method+' nonliteral arguments');
  const actual=obj.properties.map(p=>p.name.text).sort();assert.deepEqual(actual,expected[method].slice().sort());calls.push(method);
 }
 ts.forEachChild(n,walk);
}
walk(src);assert.deepEqual([...new Set(calls)].sort(),methods.sort());
console.log(JSON.stringify({ordinary_methods:4,advanced_exposure:0,literal_calls:calls.length,parameter_contracts:expected,notes:'Dynamic malformed and advanced refusal verified separately by Rust'},null,2));
