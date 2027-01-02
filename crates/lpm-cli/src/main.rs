use serde_json::{json, Value};
use std::{env, io::{self, Write}, path::PathBuf, process::ExitCode};
const HELP: &str = "运行（仅Windows短时前台）：launch entries | launch review-preview JSON | launch review-apply JSON | launch start-preview JSON | launch start JSON | run ID --wait --confirm --revision N --digest SHA256 | ps | launch reconcile\n组合启动配置（不执行）：launch groups JSON | launch group-choices JSON | launch group-get JSON | launch group-plan JSON | launch group-preview JSON | launch group-apply JSON | run --group ID（明确拒启动）\nlpm [--json] [--data-dir PATH] search [QUERY] [--kind K] [--location VOL] [--tag T] [--page N] [--page-size N]\nlpm [--json] [--data-dir PATH] asset show ID\nlpm [--json] --data-dir PATH health\nlpm [--json] --data-dir PATH init\nlpm [--json] --data-dir PATH upgrade --confirm\n定位现有记录：asset locate ABS_LOCAL_PATH（只定位，不执行或扫描）\n发现：root add ABS [--depth N] | root list | discovery scan ROOT_ID --confirm | discovery query JSON\n逐根预算：discovery prepare ROOT [ROOT...] --confirm [--root-budgets JSON] [--batch-max-entries N] [--segmented [--revalidation-max-ms N]]\n独立单根：discovery prepare ROOT --confirm --expected-revision N --single-root JSON --segmented；JSON 的 id/path/depth 须与登记一致，可额外给 effective_depth（0–32，只影响本次扫描）\n分段：discovery pending-segments | discovery step TASK | discovery continue TASK | discovery scoped-preview TASK | discovery deepen TASK --confirm [--depth N]（只拓深，省略默认32） | discovery retry-local TASK --confirm\n分类锁：review pin-preview JSON | review pin-apply JSON | review undo JSON\n本轮跨页分类：review classify-preview JSON | review classify-apply JSON | review classify-undo JSON\n匿名同轮观察：discovery query JSON (discovery.observations)；精确本机核对：discovery observations-join（从 stdin 读 JSON）
逐条排除依据：discovery query JSON (discovery.exclusions)；下次扫描排除：root exclusions ID | root set-exclusions JSON\n规则：rules list | rules import-preview FILE | rules import FILE --revision N --digest SHA256 --confirm（仅存禁用） | rules activation-preview JSON | rules set-enabled JSON | rules simulate --pack FILE --root-id ID [--root-id ID]\n个人草案（仅禁用）：rules personal-list | rules personal-preview JSON | rules personal-save JSON | rules personal-simulate JSON | rules personal-withdraw-preview JSON | rules personal-withdraw JSON\n个人待审建议：rules personal-advice-preview JSON | rules personal-advice-apply JSON | discovery query JSON (discovery.personal_advice)，仅普通单根，不自动归属\n空间：space analyze JSON | space run TASK | tasks get TASK | tasks cancel TASK | space active | space recover JSON（仅同物理台账失联任务标失败未知，不终止进程）
只读盘符预览：scope preview-volumes（不创建台账或扫描）\n只读项目名称预览：discovery preview-projects --root ABS_LOCAL_PATH（单根浅层，不需要台账）\n暂定库（未分类）：--data-dir EXISTING discovery import-shallow --root ABS_LOCAL_PATH | discovery provisional-list | discovery provisional-report SHA256（名称证据，不登记正式资产）\n其他命令：backup create --catalog | backup list | restore preview ID --isolated-trial | restore apply TOKEN | journal list | asset edit ID REV PATCH_JSON\n仅移出台账：asset remove preview ID | asset remove apply TOKEN | asset remove recent（最近可撤销批次）";

fn next(args:&[String], i:&mut usize, flag:&str)->Result<String,String>{
    *i+=1;
    args.get(*i).filter(|s| !s.is_empty() && !s.starts_with("--")).cloned().ok_or_else(|| format!("{flag} 缺少值"))
}
fn parse(args: &[String])->Result<(&'static str,Value),String>{
    match args.first().map(String::as_str) {
        Some("launch") if args.len()==2&&args[1]=="entries"=>Ok(("launch.entries",json!({}))),
        Some("ps") if args.len()==1=>Ok(("launch.instances",json!({}))),
        Some("launch") if args.len()==2&&args[1]=="reconcile"=>Ok(("launch.reconcile",json!({}))),
        Some("launch") if args.len()==3=>{let m=match args[1].as_str(){"groups"=>"launch.groups_list","group-choices"=>"launch.group_choices","group-get"=>"launch.group_get","group-plan"=>"launch.group_plan","group-preview"=>"launch.group_preview","group-apply"=>"launch.group_apply","start-group"=>"launch.start_group","review-preview"=>"launch.review_preview","review-apply"=>"launch.review_apply","preflight"=>"launch.preflight","start-preview"=>"launch.start_preview","start"=>"launch.start_entrypoint","port-permanent-preview"=>"launch.port_permanent_preview","port-permanent-apply"=>"launch.port_permanent_apply","port-undo-preview"=>"launch.port_undo_preview","port-undo-apply"=>"launch.port_undo_apply",_=>return Err("未知运行操作".into())};Ok((m,serde_json::from_str(&args[2]).map_err(|_|"运行配置须为JSON")?))},
        Some("run") if args.len()==3&&args[1]=="--group"=>Ok(("launch.start_group",json!({"group_id":args[2]}))),
        Some("run") if args.len()>=2&&args[1]=="--group"=>Err("组合启动尚未开放；请只使用 run --group ID 查看拒绝说明".into()),
        Some("run") if args.len()>=2=>{
          let mut request=json!({"entrypoint_id":args[1],"wait":false});let mut i=2;
          while i<args.len(){match args[i].as_str(){
            "--wait" if request["wait"]==false=>request["wait"]=json!(true),
            "--confirm" if request.get("confirm").is_none()=>request["confirm"]=json!(true),
            "--revision" if request.get("expected_revision").is_none()=>request["expected_revision"]=json!(next(args,&mut i,"--revision")?.parse::<i64>().map_err(|_|"无效修订号")?),
            "--digest" if request.get("digest").is_none()=>request["digest"]=json!(next(args,&mut i,"--digest")?),
            "--port" if request.get("override_port").is_none()=>request["override_port"]=json!(next(args,&mut i,"--port")?.parse::<u16>().map_err(|_|"无效端口")?),
            _=>return Err("未知或重复运行参数".into())
          }i+=1;}Ok(("launch.start_entrypoint",request))
        },

        Some("scope") if args==["scope","preview-volumes"]=>Ok(("scope.preview_volumes",json!({}))),
        Some("scope") if args==["scope","view"]=>Ok(("scope.view",json!({}))),
        Some("scope") if args==["scope","plan"]=>Ok(("scope.plan",json!({}))),
        Some("scope") if args.len()==3&&args[1]=="save"=>Ok(("scope.save",serde_json::from_str(&args[2]).map_err(|_|"范围参数须为JSON")?)),
        Some("scope") if args.len()==3&&args[1]=="add-folder"=>Ok(("scope.add_folder",json!({"path":args[2],"depth":6}))),
        Some("suite") if args.len()==3=>{let method=match args[1].as_str(){"status"=>"suite.status","preview"=>"suite.preview","apply"=>"suite.apply",_=>return Err("未知合集操作".into())};Ok((method,serde_json::from_str(&args[2]).map_err(|_|"合集参数须为JSON")?))},
        Some("archive") if args.len()==3=>{
          let method=match args[1].as_str(){"status"=>"archive.status","preview"=>"archive.preview","apply"=>"archive.apply",_=>return Err("未知归档操作".into())};
          Ok((method,serde_json::from_str(&args[2]).map_err(|_|"归档参数须为JSON")?))
        },
        Some("product") if args.len()==3=>{
          let method=match args[1].as_str(){"status"=>"product.status","manual-versions-preview"=>"product.manual_versions_preview","manual-versions-apply"=>"product.manual_versions_apply","preview"=>"product.preview","apply"=>"product.apply",_=>return Err("未知软件版本操作".into())};
          Ok((method,serde_json::from_str(&args[2]).map_err(|_|"软件版本参数须为JSON")?))
        },
        Some("git") if args.len()==3=>{
          let method=match args[1].as_str(){"scope"=>"git.scope","inspect"=>"git.inspect","workspace-preview"=>"git.workspace_preview","workspace-apply"=>"git.workspace_apply",_=>return Err("未知Git台账操作".into())};
          Ok((method,serde_json::from_str(&args[2]).map_err(|_|"Git台账参数须为JSON")?))
        },
        Some("resource") if args.len()==3=>{
          let method=match args[1].as_str(){"status"=>"resource.status","preview"=>"resource.preview","apply"=>"resource.apply","undo"=>"resource.undo",_=>return Err("未知资源操作".into())};
          Ok((method,serde_json::from_str(&args[2]).map_err(|_|"资源参数须为JSON")?))
        },
        Some("java-runtime") if args.len()==3=>{let method=match args[1].as_str(){"config-probe"=>"java_runtime.config_probe","environment"=>"java_runtime.environment","status"=>"java_runtime.status","preview"=>"java_runtime.preview","apply"=>"java_runtime.apply",_=>return Err("未知Java随附关系操作".into())};Ok((method,serde_json::from_str(&args[2]).map_err(|_|"Java随附关系参数须为JSON")?))},
        Some("environment") if args.len()==3=>{
          let method=match args[1].as_str(){"status"=>"environment.status","preview"=>"environment.preview","apply"=>"environment.apply","undo"=>"environment.undo",_=>return Err("未知环境操作".into())};
          Ok((method,serde_json::from_str(&args[2]).map_err(|_|"环境参数须为JSON")?))
        },
        Some("review") if args.len()==3=>{
          let method=match args[1].as_str(){"preview"=>"review.preview","apply"=>"review.apply","undo"=>"review.undo_batch","pin-targets"=>"review.pin_targets","pin-preview"=>"review.pin_preview","pin-apply"=>"review.pin_apply","classify-preview"=>"review.classify_preview","classify-apply"=>"review.classify_apply","classify-undo"=>"review.classify_undo",_=>return Err("未知审阅操作".into())};
          Ok((method,serde_json::from_str(&args[2]).map_err(|_|"审阅参数须为JSON")?))
        },
        Some("root") if args.len()==3&&args[1]=="exclusions"=>Ok(("roots.exclusions",json!({"root_id":args[2]}))),
        Some("root") if args.len()==3&&args[1]=="set-exclusions"=>Ok(("roots.set_exclusions",serde_json::from_str(&args[2]).map_err(|_|"排除参数须为JSON")?)),
        Some("root") if args==["root","list"]=>Ok(("roots.list",json!({}))),
        Some("root") if args.get(1).map(String::as_str)==Some("add")&&(args.len()==3||args.len()==5&&args[3]=="--depth")=>{
          let depth=if args.len()==5{args[4].parse::<u8>().map_err(|_|"深度无效")?}else{6};
          Ok(("roots.add",json!({"path":args[2],"depth":depth})))
        },
        Some("discovery") if args.len()==4&&args[1]=="import-shallow"&&args[2]=="--root"&&PathBuf::from(&args[3]).is_absolute()=>Ok(("discovery.import_shallow",json!({"root":args[3]}))),
        Some("discovery") if args==["discovery","provisional-list"]=>Ok(("discovery.provisional_list",json!({}))),
        Some("discovery") if args.len()==3&&args[1]=="provisional-report"=>Ok(("discovery.provisional_report",json!({"report_digest":args[2]}))),
        Some("discovery") if args.len()>=4&&args[1]=="prepare"=>{
          let (mut confirmed,mut installation,mut menu)=(false,false,false);let mut ids=vec![];
          let mut root_budgets=None;let mut batch_max_entries=None;let mut segmented=false;let mut validate_ms=None;let mut expected_revision=None;let mut single_root=None;let mut it=args[2..].iter();
          while let Some(arg)=it.next(){match arg.as_str(){
             "--confirm"=>confirmed=true,"--windows-installation"=>installation=true,"--start-menu"=>menu=true,"--segmented" if !segmented=>segmented=true,
             "--revalidation-max-ms" if validate_ms.is_none()=>{
               let n=it.next().ok_or("--revalidation-max-ms 缺少时间")?.parse::<u64>().map_err(|_|"--revalidation-max-ms 须为正整数")?;
               validate_ms=Some(n);
             },
             "--expected-revision" if expected_revision.is_none()=>{expected_revision=Some(it.next().and_then(|s|s.parse::<i64>().ok()).filter(|n|*n>0).ok_or("--expected-revision 须为正整数")?);},
             "--single-root" if single_root.is_none()=>{
               let raw=it.next().filter(|s|s.len()<=65536).ok_or("--single-root 缺少明确单根 JSON")?;
               single_root=Some(serde_json::from_str::<Value>(raw).map_err(|_|"--single-root 须为编号、路径、深度 JSON")?);
             },
             "--root-budgets" if root_budgets.is_none()=>{
               let raw=it.next().filter(|s|s.len()<=16384).ok_or("--root-budgets 缺少有效 JSON 数组")?;
               root_budgets=Some(serde_json::from_str::<Value>(raw).map_err(|_|"--root-budgets 须为 JSON 数组")?);
             },
             "--batch-max-entries" if batch_max_entries.is_none()=>{
               let n=it.next().ok_or("--batch-max-entries 缺少数量")?.parse::<u64>().map_err(|_|"--batch-max-entries 须为正整数")?;
               batch_max_entries=Some(n);
             },
             v if !v.starts_with('-')=>ids.push(v),_=>return Err("未知或重复的扫描选项".into())
          }}
          if !confirmed||ids.is_empty()||menu&&!installation{return Err("须明确确认范围，开始菜单需要Windows安装来源".into())}
          let mut payload=json!({"root_ids":ids,"confirm":confirmed,"windows_installation_evidence":installation,"windows_start_menu":menu});
          if let Some(v)=expected_revision{payload["expected_revision"]=json!(v);}
          if let Some(v)=single_root{payload["single_root"]=v;}
          if segmented{payload["segmented"]=json!(true);}
          if let Some(v)=root_budgets{payload["root_budgets"]=v;}
          if let Some(v)=validate_ms{payload["revalidation_max_ms"]=json!(v);}
          if let Some(v)=batch_max_entries{payload["batch_max_entries"]=json!(v);}
          Ok(("discovery.prepare",payload))
        },
        Some("discovery") if args.len()==3&&matches!(args[1].as_str(),"step"|"continue")=>Ok(("discovery.step",json!({"task_id":args[2]}))),
        Some("discovery") if args.len()==3&&args[1]=="scoped-preview"=>Ok(("discovery.scoped_preview",json!({"task_id":args[2]}))),
        Some("discovery") if args.len()==4&&args[1]=="retry-local"&&args[3]=="--confirm"=>Ok(("discovery.retry_local",json!({"task_id":args[2]}))),
        Some("discovery") if (args.len()==4||args.len()==6&&args[4]=="--depth")&&args[1]=="deepen"&&args[3]=="--confirm"=>{
          let mut request=json!({"task_id":args[2]});
          if args.len()==6{request["effective_depth"]=json!(args[5].parse::<u8>().map_err(|_|"--depth 须为 0 到 32 的整数")?);}
          Ok(("discovery.deepen",request))
        },
        Some("discovery") if args.len()==2&&args[1]=="pending-segments"=>Ok(("discovery.pending_segments",json!({}))),
        Some("discovery") if args.len()==3&&args[1]=="run"=>Ok(("discovery.run",json!({"task_id":args[2]}))),
        Some("discovery") if args.len()==3&&args[1]=="status"=>Ok(("discovery.status",json!({"task_id":args[2]}))),
        Some("discovery") if args.len()==3&&args[1]=="cancel"=>Ok(("discovery.cancel",json!({"task_id":args[2]}))),
        Some("discovery") if args.len()==4&&args[1]=="scan"&&args[3]=="--confirm"=>Ok(("discovery.scan",json!({"root_id":args[2],"confirm":true}))),
        Some("discovery") if args.len()==2&&args[1]=="observations-join"=>{
          use std::io::Read;
          const CAP:u64=512*1024;
          let mut buf=Vec::new();
          std::io::stdin().lock().take(CAP+1).read_to_end(&mut buf).map_err(|_|"无法读取本机核对 JSON")?;
          if buf.len()>CAP as usize{return Err("本机核对请求超出上限".into())}
          let request:Value=serde_json::from_slice(&buf).map_err(|_|"本机核对请求须为 JSON")?;
          Ok(("discovery.observations_join_local",request))
        },
        Some("discovery") if args.len()==3&&args[1]=="query"=>{
          let request:Value=serde_json::from_str(&args[2]).map_err(|_|"查询须为 JSON")?;
          let method=match request["method"].as_str(){Some("discovery.personal_advice")=>"discovery.personal_advice",Some("discovery.learning_suggestions")=>"discovery.learning_suggestions",Some("discovery.cache_refs")=>"discovery.cache_refs",Some("discovery.entry_leads")=>"discovery.entry_leads",Some("discovery.review_questions")=>"discovery.review_questions",Some("discovery.question_validate")=>"discovery.question_validate",Some("discovery.observations")=>"discovery.observations",Some("discovery.exclusions")=>"discovery.exclusions",Some("discovery.environments")=>"discovery.environments",Some("discovery.relations")=>"discovery.relations",Some("discovery.overview")=>"discovery.overview",Some("discovery.list")=>"discovery.list",Some("discovery.selection_preview")=>"discovery.selection_preview",_=>return Err("只允许发现查询".into())};
          Ok((method,request["params"].clone()))
        },
        Some("rules") if args.len()==3&&matches!(args[1].as_str(),"activation-preview"|"set-enabled")=>{
          Ok((if args[1]=="activation-preview"{"rules.activation_preview"}else{"rules.set_enabled"},serde_json::from_str(&args[2]).map_err(|_|"启停规则请求须为JSON")?))
        },
        Some("rules") if args.len()==3&&matches!(args[1].as_str(),"personal-advice-preview"|"personal-advice-apply")=>Ok((if args[1]=="personal-advice-preview"{"rules.personal_advice_preview"}else{"rules.personal_advice_apply"},serde_json::from_str(&args[2]).map_err(|_|"个人配套建议启停请求须为JSON")?)),
        Some("rules") if args==["rules","personal-list"]=>Ok(("rules.personal_list",json!({}))),
        Some("rules") if args.len()==3&&matches!(args[1].as_str(),"personal-preview"|"personal-save"|"personal-simulate"|"personal-withdraw-preview"|"personal-withdraw")=>{
          let method=match args[1].as_str(){"personal-preview"=>"rules.personal_preview","personal-save"=>"rules.personal_save","personal-simulate"=>"rules.personal_simulate","personal-withdraw-preview"=>"rules.personal_withdraw_preview",_=>"rules.personal_withdraw"};
          Ok((method,serde_json::from_str(&args[2]).map_err(|_|"个人草案请求须为JSON")?))
        },
        Some("rules") if args==["rules","list"]=>Ok(("rules.list",json!({}))),
        Some("rules") if args.len()==2&&matches!(args[1].as_str(),"import-preview-json"|"import-pack-json")=>{
          use std::io::Read;const CAP:u64=4*1024*1024;let mut buf=Vec::new();
          std::io::stdin().lock().take(CAP+1).read_to_end(&mut buf).map_err(|_|"无法读取规则导入请求")?;
          if buf.len()>CAP as usize{return Err("规则导入请求超限".into())}
          Ok((if args[1]=="import-preview-json"{"rules.import_preview"}else{"rules.import_pack"},serde_json::from_slice(&buf).map_err(|_|"规则导入请求须为JSON")?))
        },
        Some("rules") if args.len()>=3&&matches!(args[1].as_str(),"import-preview"|"import")=>{
          let file=PathBuf::from(&args[2]);let raw=lpm_core::read_rule_package_file(&file).map_err(|e|e.message)?;
          let mut p=json!({"yaml_content":raw});
          if args[1]=="import-preview"{if args.len()!=3{return Err("未知导入预览参数".into())}return Ok(("rules.import_preview",p))}
          let mut i=3;while i<args.len(){match args[i].as_str(){
            "--revision" if p["expected_revision"].is_null()=>{p["expected_revision"]=json!(next(args,&mut i,"--revision")?.parse::<i64>().map_err(|_|"修订号无效")?);},
            "--digest" if p["digest"].is_null()=>{p["digest"]=json!(next(args,&mut i,"--digest")?);},
            "--confirm" if p["confirm"].is_null()=>{p["confirm"]=json!(true);},_=>return Err("未知或重复的导入参数".into()),
          }i+=1}Ok(("rules.import_pack",p))
        },
        Some("rules") if args.get(1).map(String::as_str)==Some("simulate") => {
          use std::io::Read;
          let (mut pack,mut roots)=(None,vec![]);let mut i=2;
          while i<args.len(){match args[i].as_str(){
            "--pack" if pack.is_none()=>pack=Some(next(args,&mut i,"--pack")?),
            "--root-id"=>roots.push(next(args,&mut i,"--root-id")?),
            _=>return Err("未知或重复模拟参数".into()),
          }i+=1}
          let path=PathBuf::from(pack.ok_or("缺少 --pack")?);
          if !std::fs::symlink_metadata(&path).map(|m|m.is_file()&&!m.file_type().is_symlink()).unwrap_or(false){return Err("规则包不是普通可读文件".into())}
          let mut buf=Vec::new();std::fs::File::open(path).map_err(|_|"规则包不可读")?.take(512*1024+1).read_to_end(&mut buf).map_err(|_|"规则包读取失败")?;
          if buf.len()>512*1024{return Err("规则包超限".into())}
          Ok(("rules.simulate",json!({"pack_yaml":String::from_utf8(buf).map_err(|_|"规则包必须UTF-8")?,"target_root_ids":roots})))
        },
        Some("init") if args.len()==1 => Ok(("catalog.initialize",json!({}))),
        Some("upgrade") if args==["upgrade","--confirm"] => Ok(("catalog.upgrade",json!({"confirm":true}))),
        Some("upgrade") if args.len()==1 => Ok(("catalog.upgrade",json!({}))),
        Some("health") if args.len()==1 => Ok(("system.health",json!({}))),
        Some("asset") if args.len()==4&&args[1]=="remove"&&args[2]=="preview"=>Ok(("assets.remove_preview",json!({"asset_ids":[args[3]]}))),
        Some("asset") if args.len()==4&&args[1]=="remove"&&args[2]=="apply"=>Ok(("assets.remove_from_catalog",json!({"confirm_token":args[3],"confirm":true}))),
        Some("asset") if args.len()==3&&args[1]=="remove"&&args[2]=="recent"=>Ok(("assets.remove_recent",json!({}))),
        Some("asset") if args.len()==3&&matches!(args[1].as_str(),"remove-preview"|"remove-apply")=>Ok((if args[1]=="remove-preview"{"assets.remove_preview"}else{"assets.remove_from_catalog"},serde_json::from_str(&args[2]).map_err(|_|"移出台账请求须为JSON")?)),
        Some("asset") if args.len()==3&&matches!(args[1].as_str(),"parent-choices"|"split-choices"|"merge-choices"|"component-choices"|"shared-dependency-choices"|"relation-preview"|"adjust-relation")=>{
 let method=match args[1].as_str(){"parent-choices"=>"assets.parent_choices","split-choices"=>"assets.split_choices","merge-choices"=>"assets.merge_choices","component-choices"=>"assets.component_choices","shared-dependency-choices"=>"assets.shared_dependency_choices","relation-preview"=>"assets.relation_preview",_=>"assets.adjust_relation"};Ok((method,serde_json::from_str(&args[2]).map_err(|_|"关系请求须为JSON")?))},
 Some("asset") if args.len()==3&&matches!(args[1].as_str(),"manual-preview"|"create-manual")=>{
          Ok((if args[1]=="manual-preview"{"assets.manual_preview"}else{"assets.create_manual"},serde_json::from_str(&args[2]).map_err(|_|"人工登记参数须为JSON")?))
        },
        Some("asset") if args.len()==3 && args[1]=="show" && !args[2].is_empty() =>
            Ok(("assets.get",json!({"asset_id":args[2]}))),
        Some("asset") if args.len()==3&&matches!(args[1].as_str(),"tag-view"|"tag-preview"|"tag-apply")=>{
          let method=match args[1].as_str(){"tag-view"=>"assets.tag_view","tag-preview"=>"assets.tag_preview",_=>"assets.tag_apply"};
          Ok((method,serde_json::from_str(&args[2]).map_err(|_|"标签请求须为JSON")?))
        },
        Some("asset") if args.len()==3 && args[1]=="browse-locations" => Ok(("assets.browse_locations",serde_json::from_str(&args[2]).map_err(|_|"登记位置浏览参数须为JSON")?)),
        Some("asset") if args.len()==3 && args[1]=="locate" => Ok(("assets.locate",json!({"path":args[2]}))),
        Some("backup") if args.len()==3&&matches!(args[1].as_str(),"project-trial-preview"|"project-trial-apply"|"project-trial-discard"|"project-trial-recover")=>Ok((match args[1].as_str(){"project-trial-preview"=>"backup.project_trial_preview","project-trial-apply"=>"backup.project_trial_apply","project-trial-discard"=>"backup.project_trial_discard",_=>"backup.project_trial_recover"},serde_json::from_str(&args[2]).map_err(|_|"文件试恢复参数须为JSON")?)),
        Some("backup") if args.len()==3&&args[1]=="project-trial-run"=>Ok(("backup.project_trial_run",json!({"task_id":args[2]}))),
        Some("backup") if args==["backup","project-trial-list"]=>Ok(("backup.project_trial_list",json!({}))),
        Some("backup") if args==["backup","list-project-files"] => Ok(("backup.project_files_list",json!({}))),
        Some("backup") if args.len()==3 && args[1]=="list-project-files" => Ok(("backup.project_files_list",serde_json::from_str(&args[2]).map_err(|_|"成果备份列表参数须为JSON")?)),
        Some("backup") if args.len()==6 && args[1]=="verify-project-file" && args[3]=="--receipt" && args[5]=="--confirm-read" => Ok(("backup.project_file_verify",json!({"backup_id":args[2],"receipt_digest":args[4],"confirm_read":true}))),
        Some("backup") if args==["backup","list"] => Ok(("backup.list",json!({}))),
        Some("backup") if args.len()==3 && args[1]=="verify-upgrade" => Ok(("backup.verify_upgrade",json!({"backup_id":args[2]}))),
        Some("backup") if args==["backup","create","--catalog"] => Ok(("backup.create",json!({"scope":"catalog"}))),
        Some("restore") if args.len()==4 && args[1]=="preview" && args[3]=="--isolated-trial" => Ok(("backup.preview_restore",json!({"backup_id":args[2],"mode":"isolated_trial"}))),
        Some("restore") if args.len()==3 && args[1]=="apply" => Ok(("backup.execute_restore",json!({"confirm_token":args[2]}))),
        Some("journal") if args.len()==3 && args[1]=="inspect" => Ok(("journal.inspect_trial",json!({"job_id":args[2]}))),
        Some("journal") if args.len()==4 && args[1]=="finalize" && args[3]=="--confirm-log-only" => Ok(("journal.finalize_trial",json!({"job_id":args[2],"confirm":true}))),
        Some("journal") if args==["journal","list"] => Ok(("journal.list",json!({}))),
        Some("asset") if args.len()==5 && args[1]=="edit" => {
            let rev=args[3].parse::<i64>().map_err(|_|"修订号必须为整数")?;
            let patch:Value=serde_json::from_str(&args[4]).map_err(|_|"更新字段必须是JSON对象")?;
            Ok(("assets.update",json!({"asset_id":args[2],"expected_revision":rev,"patch":patch})))},
        Some("space") if args.len()==3&&matches!(args[1].as_str(),"user-backup-preview"|"user-backup-apply"|"user-backup-discard"|"user-backup-recover")=>Ok((match args[1].as_str(){"user-backup-preview"=>"space.user_backup_preview","user-backup-apply"=>"space.user_backup_apply","user-backup-discard"=>"space.user_backup_discard",_=>"space.user_backup_recover"},serde_json::from_str(&args[2]).map_err(|_|"成果备份参数须为JSON")?)),
        Some("space") if args.len()==3&&args[1]=="user-backup-run"=>Ok(("space.user_backup_run",json!({"task_id":args[2]}))),
        Some("space") if args.len()==2&&args[1]=="user-backup-active"=>Ok(("space.user_backup_active",json!({}))),
        Some("space") if args.len()==3&&matches!(args[1].as_str(),"recovery-sources"|"recovery-verify")=>Ok((if args[1]=="recovery-sources"{"space.recovery_sources"}else{"space.recovery_verify"},serde_json::from_str(&args[2]).map_err(|_|"恢复来源核验参数须为JSON")?)),
        Some("cleanup") if args==["cleanup","volumes"]=>Ok(("space.cleanup_volumes",json!({}))),
        Some("cleanup") if args.len()==3&&args[1]=="advice"=>Ok(("space.cleanup_advice",serde_json::from_str(&args[2]).map_err(|_|"只读清理建议参数须为JSON")?)),
        Some("space") if args.len()==3&&matches!(args[1].as_str(),"protection-preview"|"protection-apply"|"protection-undo"|"protection-history")=>Ok((match args[1].as_str(){"protection-preview"=>"space.protection_preview","protection-apply"=>"space.protection_apply","protection-history"=>"space.protection_history",_=>"space.protection_undo"},serde_json::from_str(&args[2]).map_err(|_|"保护标记参数须为JSON")?)),
        Some("space") if args==["space","active"]=>Ok(("space.active",json!({}))),
        Some("space") if args.len()==3&&args[1]=="recover"=>Ok(("space.recover",serde_json::from_str(&args[2]).map_err(|_|"失联任务参数须为JSON")?)),
        Some("space") if args.len()==3&&matches!(args[1].as_str(),"prepare"|"analyze")=>Ok(("space.analyze",serde_json::from_str(&args[2]).map_err(|_|"空间统计参数须为JSON")?)),
        Some("tasks") if args.len()==3&&matches!(args[1].as_str(),"get"|"cancel")=>Ok((if args[1]=="get"{"tasks.get"}else{"tasks.cancel"},json!({"task_id":args[2]}))),
        Some("space") if args.len()==3&&matches!(args[1].as_str(),"run"|"status"|"cancel")=>Ok((match args[1].as_str(){"run"=>"space.run","status"=>"space.status",_=>"space.cancel"},json!({"task_id":args[2]}))),
        Some("size") if args.len()==3&&args[1]=="status"=>Ok(("assets.size_status",json!({"asset_id":args[2]}))),
        Some("size") if args.len()==3&&args[1]=="measure"=>Ok(("assets.measure_size",serde_json::from_str(&args[2]).map_err(|_|"体积核验参数须为JSON")?)),
        Some("views") if args==["views","list"]=>Ok(("views.list",json!({}))),
        Some("views") if args.len()==3&&args[1]=="save"=>Ok(("views.save",serde_json::from_str(&args[2]).map_err(|_|"保存集合参数须为JSON")?)),
        Some("search") if args.len()==3&&args[1]=="--json-filter"=>Ok(("assets.search",serde_json::from_str(&args[2]).map_err(|_|"查询条件须为JSON")?)),
        Some("search") => {
            let (mut kinds,mut volumes,mut tags)=(vec![],vec![],vec![]);
            let mut page=1u64;let mut page_size=25u64;let mut query=None;
            let (mut verified,mut favorites)=(false,false);
            let mut saved=None;let mut sort=None;
            let mut literal=false; let mut i=1;
            while i<args.len() {
                let a=args[i].as_str();
                if literal {
                    if query.replace(args[i].clone()).is_some(){return Err("只能提供一个查询字符串".into())}
                } else {
                    match a {
                        "--" => literal=true,
                        "--kind"=>kinds.push(next(args,&mut i,a)?),
                        "--location"=>volumes.push(next(args,&mut i,a)?),
                        "--tag"=>tags.push(next(args,&mut i,a)?),
                        "--page" | "--page-size" => {
                            let n=next(args,&mut i,a)?.parse::<u64>().ok().filter(|n|*n>0)
                                .ok_or_else(||format!("{a} 必须为正整数"))?;
                            if a=="--page"{page=n;}else{page_size=n;}
                        },
                        "--verified-purpose"=>verified=true,
                        "--favorites-only"=>favorites=true,
                        "--saved-view"=>saved=Some(next(args,&mut i,a)?),
                        "--sort-by"=>sort=Some(next(args,&mut i,a)?),
                        _ if !a.starts_with('-') && query.is_none()=>query=Some(args[i].clone()),
                        _=>return Err(format!("无法识别搜索参数：{a}"))
                    }
                }
                i+=1;
            }
            let mut p=json!({"page":page,"page_size":page_size});
            if let Some(q)=query {p["query"]=json!(q);}
            if !kinds.is_empty(){p["kinds"]=json!(kinds);}
            if !volumes.is_empty(){p["volumes"]=json!(volumes);}
            if !tags.is_empty(){p["tags"]=json!(tags);}
            if verified {p["verified_purpose"]=json!(true);}
            if favorites {p["favorites_only"]=json!(true);}
            if let Some(s)=saved {p["saved_view_id"]=json!(s);}
            if let Some(s)=sort {p["sort_by"]=json!(s);}
            Ok(("assets.search",p))
        }
        _=>Err("未知命令或参数，请运行 lpm --help".into())
    }
}
fn output(json_out:bool,quiet:bool,cmd:&str,data:Value,error:Value,code:u8)->ExitCode{
    if json_out {
        let envelope=json!({"ok":code==0,"api_version":"1.0","command":cmd,"data":data,"error":error});
        if writeln!(io::stdout().lock(),"{envelope}").is_err(){return ExitCode::from(8);}
    } else if code!=0 {
        let _=writeln!(io::stderr().lock(),"{}: {}",error["code"].as_str().unwrap_or("ERR_UNKNOWN"),error["message"].as_str().unwrap_or(""));
    } else if !quiet {
        let _=writeln!(io::stdout().lock(),"{}",serde_json::to_string_pretty(&data).unwrap_or_default());
    }
    ExitCode::from(code)
}
fn main()->ExitCode {
    let raw_os:Vec<_>=env::args_os().skip(1).collect();
    if raw_os.len()==1 && raw_os[0]=="--version" {
        println!("lpm {}",env!("CARGO_PKG_VERSION"));
        return ExitCode::SUCCESS;
    }
    let raw:Vec<String>=raw_os.iter().map(|s|s.to_string_lossy().into_owned()).collect();
    let mut args=vec![]; let mut data=None;
    let (mut machine,mut quiet,mut verbose,mut literal,mut help)=(false,false,false,false,false);
    let mut i=0; let mut error=None;
    while i<raw.len() {
        if literal{args.push(raw[i].clone());i+=1;continue}
        match raw[i].as_str(){
            "--" => {literal=true;args.push("--".into());}
            "--json"=>machine=true,"--quiet"=>quiet=true,"--verbose"=>verbose=true,"--help"|"-h"=>help=true,
            "--data-dir"=>match next(&raw,&mut i,"--data-dir"){
                Ok(d)=>data=Some(PathBuf::from(d)),
                Err(e)=>{error=Some(e);i=i.saturating_sub(1);}
            },
            a if a.starts_with("--data-dir=")=>{
                let path=&a["--data-dir=".len()..];
                if path.is_empty(){error=Some("--data-dir 缺少值".to_owned())}
                else{data=Some(PathBuf::from(path));}
            },
            _=>args.push(raw[i].clone()),
        }
        i+=1;
    }
    // This explicit command bypasses catalogue dispatch, not other methods.
    if args.first().map(String::as_str)==Some("discovery") && args.get(1).map(String::as_str)==Some("preview-projects") {
        let cmd="discovery preview-projects";
        if error.is_none() && help {
            if machine{return output(true,quiet,"help",json!({"usage":HELP}),Value::Null,0);}
            println!("{HELP}");return ExitCode::SUCCESS;
        }
        let parsed=error.map_or_else(||preview_project_root(&args,raw_os.iter().all(|arg|arg.to_str().is_some())),Err);
        return match parsed {
            Err(message)=>output(machine,quiet,cmd,Value::Null,json!({"code":"ERR_VALIDATION","message":message}),2),
            Ok(root)=> {
                if verbose && !quiet{eprintln!("lpm: {cmd}");}
                match lpm_core::preview_shallow_projects(&root) {
                    Ok(report)=>output(machine,quiet,cmd,report,Value::Null,0),
                    Err(err)=>output(machine,quiet,cmd,Value::Null,json!({"code":err.code,"message":err.message}),err.exit_code() as u8),
                }
            }
        };
    }
    if args.first().map(String::as_str)==Some("discovery") && args.get(1).is_some_and(|s|matches!(s.as_str(),"import-shallow"|"provisional-list"|"provisional-report")) {
        let data_flags=raw.iter().filter(|s|s.as_str()=="--data-dir"||s.starts_with("--data-dir=")).count();
        if !raw_os.iter().all(|arg|arg.to_str().is_some()) || data_flags!=1 {
            return output(machine,quiet,"discovery",Value::Null,json!({"code":"ERR_VALIDATION","message":"暂定库须明确指定一个可无损表示的 --data-dir。"}),2);
        }
    }
    let cmd=if args.first().map(String::as_str)==Some("rules") && args.get(1).map(String::as_str)==Some("simulate"){"rules simulate"}else if args.first().map(String::as_str)==Some("asset") && args.get(1).map(String::as_str)==Some("show"){"asset show"}else if args.first().map(String::as_str)==Some("asset") && args.get(1).map(String::as_str)==Some("locate"){"asset locate"}else{args.first().map(String::as_str).unwrap_or("")};
    let parsed=if let Some(e)=error {Err(e)} else if help || args.is_empty() {
        if machine{return output(true,quiet,"help",json!({"usage":HELP}),Value::Null,0);}
        println!("{HELP}");return ExitCode::SUCCESS;
    } else {parse(&args).and_then(|(method,p)|Ok((method,p,data.ok_or_else(|| "请明确指定 --data-dir".to_owned())?)))};
    match parsed {
        Err(message)=>output(machine,quiet,cmd,Value::Null,json!({"code":"ERR_VALIDATION","message":message}),2),
        Ok((method,params,data_dir))=>{
            if verbose && !quiet{eprintln!("lpm: {method}");}
            match lpm_core::invoke(&data_dir,method,params){
                Ok(data) if method=="launch.start_entrypoint"&&data["status"]=="failed"=>{
                    let msg=format!("{}；实际退出码：{}；运行记录：{}",data["error_summary"].as_str().unwrap_or("本次运行未成功"),data["exit_code"],data["instance_id"]);
                    output(machine,quiet,cmd,data,json!({"code":"ERR_RUNTIME_EXIT","message":msg}),1)
                },
                Ok(data)=>output(machine,quiet,cmd,data,Value::Null,0),
                Err(err)=>output(machine,quiet,cmd,Value::Null,json!({"code":err.code,"message":err.message}),err.exit_code() as u8),
            }
        }
    }
}

// No lossy root conversion, implicit path, extra argument, or repeated root.
// Global --data-dir is accepted for CLI compatibility but never accessed here.
fn preview_project_root(args: &[String], lossless: bool) -> Result<PathBuf, String> {
    if !lossless {
        return Err("项目预览参数必须可无损表示为 Unicode。".into());
    }
    if args.len() != 4 || args[0] != "discovery" || args[1] != "preview-projects" || args[2] != "--root" {
        return Err("请明确指定一个 --root ABS_LOCAL_PATH；不接受其他扫描参数。".into());
    }
    let root = PathBuf::from(&args[3]);
    if !root.is_absolute() {
        return Err("根目录须为本机绝对路径。".into());
    }
    Ok(root)
}

#[cfg(test)]
mod preview_project_cli_tests {
    use super::*;

    #[test]
    fn explicit_single_root_only() {
        let root = if cfg!(windows) { r"C:\demo folder" } else { "/demo folder" };
        let parse = |args: &[&str], ok| {
            preview_project_root(&args.iter().map(|s| s.to_string()).collect::<Vec<_>>(), ok)
        };
        assert_eq!(parse(&["discovery","preview-projects","--root",root],true).unwrap(),PathBuf::from(root));
        for args in [
            vec!["discovery","preview-projects"],
            vec!["discovery","preview-projects","--root"],
            vec!["discovery","preview-projects","--root","relative"],
            vec!["discovery","preview-projects","--root",root,"--root",root],
            vec!["discovery","preview-projects","--unknown",root],
            vec!["discovery","preview-projects","--root",root,"--confirm"],
        ] {
            assert!(parse(&args,true).is_err());
        }
        assert!(parse(&["discovery","preview-projects","--root",root],false).is_err());
    }
}
