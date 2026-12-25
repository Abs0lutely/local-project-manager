const fs=require('node:fs'),path=require('node:path');
const ts=require(path.resolve(__dirname,'../ui/node_modules/typescript'));
const root=path.resolve(__dirname,'..');const rust=fs.readFileSync(path.join(root,'crates/lpm-desktop/src/lib.rs'),'utf8');
const span=rust.slice(rust.indexOf('let permitted:'),rust.indexOf('if args.keys().any'));
const allowed={};for(const line of span.split('\n')){const b=line.match(/=>\s*&\[([^\]]*)\]/);if(!b)continue;const ms=[...line.slice(0,line.indexOf('=>')).matchAll(/"([a-z_]+\.[a-z_]+)"/g)].map(x=>x[1]);const fields=[...b[1].matchAll(/"([^"]+)"/g)].map(x=>x[1]);for(const m of ms)allowed[m]=fields}
const read=f=>ts.createSourceFile(f,fs.readFileSync(f,'utf8'),ts.ScriptTarget.Latest,true,f.endsWith('.tsx')?ts.ScriptKind.TSX:ts.ScriptKind.TS);
const params=read(path.join(root,'ui/src/rpc.ts')).statements.find(n=>ts.isTypeAliasDeclaration(n)&&n.name.text==='Params').type.members;
const typed={};for(const m of params){if(!m.name||!ts.isStringLiteral(m.name))continue;typed[m.name.text]=ts.isTypeLiteralNode(m.type)?m.type.members.filter(p=>p.name).map(p=>({name:p.name.text,optional:!!p.questionToken})):null}
const missing=[],badTyped=[],badLiteral=[],requiredMissing=[],dynamic=[],spread=[],calls=new Set();
const deliberate=['discovery.scan'];for(const [m,p] of Object.entries(typed)){if(!allowed[m]&&!deliberate.includes(m))missing.push(m);if(allowed[m]&&p)for(const k of p)if(!allowed[m].includes(k.name))badTyped.push([m,k.name])}
for(const f of fs.readdirSync(path.join(root,'ui/src')).filter(n=>/\.tsx?$/.test(n))){
 const sf=read(path.join(root,'ui/src',f));function walk(n){if(ts.isCallExpression(n)&&ts.isIdentifier(n.expression)&&n.expression.text==='rpc'){
  const args=n.arguments;const method=args[0];const obj=args[1];const loc=f+':'+(sf.getLineAndCharacterOfPosition(n.getStart()).line+1);
  if(!method||!ts.isStringLiteral(method)){dynamic.push({loc,expression:method?.getText(sf)});}
  else{const m=method.text;calls.add(m);if(!allowed[m])badLiteral.push({loc,m,reason:'method denied'});if(obj&&ts.isObjectLiteralExpression(obj)){if(typed[m]&&!obj.properties.some(p=>ts.isSpreadAssignment(p))){const keys=new Set(obj.properties.map(p=>p.name?.text));for(const k of typed[m])if(!k.optional&&!keys.has(k.name))requiredMissing.push({loc,m,field:k.name})}for(const prop of obj.properties){
   if(ts.isSpreadAssignment(prop)){spread.push({loc,m,expression:prop.expression.getText(sf)});continue}
   const field=prop.name?.text;if(field&&allowed[m]&&!allowed[m].includes(field))badLiteral.push({loc,m,field})}}}
 }ts.forEachChild(n,walk)}walk(sf)
}
const output={typedMethods:Object.keys(typed).length,nativeMethods:Object.keys(allowed).length,calledLiteralMethods:calls.size,deliberateDeniedNotUsed:deliberate.filter(m=>!calls.has(m)),missing,badTyped,badLiteral,requiredMissing,dynamic,spread,allowedOnly:Object.keys(allowed).filter(m=>!(m in typed))};
console.log(JSON.stringify(output,null,2));if(missing.length||badTyped.length||badLiteral.length||requiredMissing.length)process.exit(1);
