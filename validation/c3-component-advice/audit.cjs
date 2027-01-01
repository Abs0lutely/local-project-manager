const fs=require('node:fs'),path=require('node:path'),assert=require('node:assert/strict');
const root=path.resolve(__dirname,'../..'),ts=require(path.join(root,'ui/node_modules/typescript'));
const load=f=>fs.readFileSync(path.join(root,f),'utf8');
const src=load('crates/lpm-desktop/src/simple_inventory.rs'),adv=load('crates/lpm-desktop/src/lib.rs');
const method='scope.simple_component_rule_advice';
const rpc=ts.createSourceFile('rpc.ts',load('ui/src/rpc.ts'),ts.ScriptTarget.Latest,true);
const type=rpc.statements.find(n=>ts.isTypeAliasDeclaration(n)&&n.name.text==='Params').type.members.find(n=>n.name?.text===method);
assert(type);assert.deepEqual(type.type.members.map(m=>m.name.text),['expected_revision']);
assert(src.slice(src.indexOf('pub fn is_simple_request'),src.indexOf('fn candidate_id')).includes(method));
assert(src.includes('"scope.simple_component_rule_advice" if explicit && component_advice_revision(&req.params).is_some()'));
assert(src.slice(src.indexOf('fn component_advice_revision'),src.indexOf('fn launch_params')).includes('o.len()==1'));
const execute=src.slice(src.indexOf('if method=="scope.simple_component_rule_advice"'),src.indexOf('if matches!(method,"scope.simple_assign_component"'));
assert(execute.includes('!self.normal_location')&&execute.includes('has_active_scan_batch()')&&execute.includes('component_rule_advice(revision)')&&!execute.includes('assign_exclusive_component'));
assert(!adv.includes(method));
let calls=0;const ui=ts.createSourceFile('componentRuleAdvice.tsx',load('ui/src/componentRuleAdvice.tsx'),ts.ScriptTarget.Latest,true,ts.ScriptKind.TSX);
function walk(n){if(ts.isCallExpression(n)&&ts.isIdentifier(n.expression)&&n.expression.text==='rpc'&&ts.isStringLiteral(n.arguments[0])&&n.arguments[0].text===method){assert(ts.isObjectLiteralExpression(n.arguments[1]));assert.deepEqual(n.arguments[1].properties.map(p=>p.name.text),['expected_revision']);calls++;}ts.forEachChild(n,walk)}
walk(ui);assert.equal(calls,1);
console.log(JSON.stringify({ordinary_methods:1,advanced_exposure:0,literal_calls:calls,params:['expected_revision'],authorization:'normal-only; active-scan busy',scope:'read only, no rules or relation applications'},null,2));
