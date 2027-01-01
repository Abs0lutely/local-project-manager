const fs=require("fs");
const assert=require("assert/strict");
const read=p=>fs.readFileSync(p,"utf8");
const ordinary=read("crates/lpm-desktop/src/simple_inventory.rs");
const advanced=read("crates/lpm-desktop/src/lib.rs");
const cli=read("crates/lpm-cli/src/main.rs");
const core=read("crates/lpm-core/src/lib.rs");
const types=read("ui/src/rpc.ts");
const ui=read("ui/src/componentRuleAdvice.tsx");
const names=["scope.simple_component_draft_preview","scope.simple_component_draft_save"];
for(const name of names){
 assert.ok(ordinary.split('"'+name+'"').length-1>=4,name);
 for(const content of [advanced,cli,core])assert.ok(!content.includes('"'+name+'"'),"ordinary method exposed outside adapter");
 assert.ok(types.includes('"'+name+'"'),name);
 assert.ok(ui.includes('rpc("'+name+'"'),name);
}
assert.ok(types.includes('"scope.simple_component_draft_preview":{expected_revision:number}'));
assert.ok(types.includes('"scope.simple_component_draft_save":{expected_revision:number;digest:string;confirm:true}'));
assert.ok(ordinary.includes('o=p.as_object().filter(|o|o.len()==3)?;'));
assert.ok(ordinary.includes('catalog.component_rule_draft_save(revision,digest,confirm)'));
console.log(JSON.stringify({ordinary_methods:names,advanced_cli_core_exposure:false,strict_preview_and_confirmation_fields:true,actual_ui_methods:true}));
