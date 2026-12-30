use super::*;

/// Real local read/identity receipt, with explicitly simulated independent
/// native and custom evidence input. Does not invoke Windows providers.
#[test]
fn named_portable_withholds_only_unwitnessed_builtin_entry_guesses(){
    let tmp=tempfile::tempdir().unwrap();
    let root=tmp.path().join("root");let stage=tmp.path().join("stage");
    std::fs::create_dir(&root).unwrap();std::fs::create_dir(&stage).unwrap();
    std::fs::write(root.join("README.md"),"Official portable edition distributed directly by the publisher; run Main.exe.").unwrap();
    for n in ["Main.exe","aaa.cmd","Paths.exe","Menu.exe","Shortcut.exe","Registry.exe","Update.exe","Manual.cmd","Pack.cmd","Unknown.exe"]{
        std::fs::write(root.join(n),b"inert fixture, never execute").unwrap();
    }
    let snapshot=pandian_scanner::scan(&pandian_scanner::Config{root:root.clone(),stage,depth:32,exclude:BTreeSet::new(),cancel_file:None},|_|false).unwrap();
    let id=snapshot["observations"].as_array().unwrap().iter().find(|v|v["path"]==".").unwrap()["identity"].clone();
    let vol=id["volume_id"].as_str().unwrap();
    let native=["Paths.exe","Menu.exe","Shortcut.exe","Registry.exe"];
    let bases=["app_paths_exact","start_menu_exact","explicit_static_shortcut","registry_pe_unique_under_complete_scope"];
    let mut entries=vec![json!({"path":"Main.exe","role":"unknown","requires_review":true}),
        json!({"path":"aaa.cmd","role":"primary","requires_review":false}),
        json!({"path":"Update.exe","role":"maintenance","requires_review":true}),
        json!({"path":"Manual.cmd","role":"primary","requires_review":true,"created_by":"user"}),
        json!({"path":"Pack.cmd","role":"primary","requires_review":true,"created_by":"rule_pack"}),
        json!({"path":"Unknown.exe","role":"unknown","requires_review":true})];
    for (n,basis) in native.iter().zip(bases){
        let identity=pandian_scanner::observe_regular_identity(&root.join(n)).unwrap();
        entries.push(json!({"path":n,"role":"primary","requires_review":true,"source_basis":basis,"identity":identity}));
    }
    let c=json!({"path":".","identity":id,"kind":"app","delivery_form":"portable","primary_purpose":"application","confidence":0.92,
       "tier":"auto_recommended","reason":"rule_evidence","evidence":[{"rule":"portable.declared","source":"builtin"}],
       "declared_evidence":[{"fact":"portable_official","path":"README.md"}],"entries":entries});
    let mut x=json!({"candidates":[c.clone()]});
    project(&root,&snapshot,&mut x,vol,true);
    let got=&x["candidates"][0];assert_eq!(got["source_declaration_state_v111"],"local_statement");
    let receipt=&got["source_claim_v111"];assert!(!receipt["publisher_authenticated"].as_bool().unwrap()&&!receipt["execution_verified"].as_bool().unwrap());
    let by=|n:&str|got["entries"].as_array().unwrap().iter().find(|r|r["path"]==n).unwrap();
    assert_eq!(by("Main.exe")["role"],"primary");assert_eq!(by("Main.exe")["requires_review"],true);
    assert_eq!(by("aaa.cmd")["role"],"unknown");assert_eq!(by("aaa.cmd")["requires_review"],true);
    for n in native.into_iter().chain(["Manual.cmd","Pack.cmd","Update.exe","Unknown.exe"]){
        assert_eq!(by(n),c["entries"].as_array().unwrap().iter().find(|r|r["path"]==n).unwrap());
    }
    let mut custom=c.clone();custom["reason"]=json!("imported_rule_proposal");
    let mut x=json!({"candidates":[custom.clone()]});project(&root,&snapshot,&mut x,vol,true);
    assert_eq!(x["candidates"][0]["entries"],custom["entries"]);
    let mut conflict=c.clone();conflict["tier"]=json!("pending_review");conflict["reason"]=json!("windows_entry_requires_verification");
    let mut x=json!({"candidates":[conflict.clone()]});project(&root,&snapshot,&mut x,vol,true);
    assert_eq!(x["candidates"][0]["entries"],conflict["entries"]);
}
