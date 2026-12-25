//! Narrow, shared, non-executing interpretation of an explicit suite claim.
//! Unknown prose is not an assertion; a positive claim is not publisher authentication.

#[derive(Debug,PartialEq,Eq)]
pub enum Claim { None, Ambiguous, Affirmative(String) }
pub const MAX_DOCUMENTS:usize=16;

pub fn doc_name(n:&str)->bool {
    let n=n.to_lowercase();
    ["readme","使用说明","整合说明","课程说明"].iter().any(|p|n.starts_with(p))
}
fn launcher(s:&str)->bool{
    !s.is_empty()&&s.len()<=255&&!s.ends_with([' ','.'])&&s.chars().all(|c|c.is_alphanumeric()||matches!(c,'_'|'-'|'.'|' '))
    &&s.rsplit_once('.').is_some_and(|(base,e)|!base.trim().is_empty()&&["exe","cmd","bat","sh","ps1"].iter().any(|x|e.eq_ignore_ascii_case(x)))
}
fn publisher(s:&str)->bool{
    !s.is_empty()&&s.len()<=128&&s.chars().all(|c|c.is_alphanumeric()||matches!(c,' '|'-'|'_'|'&'))
}
fn distribution_en(s:&str)->bool{
    ["one integrated suite distributed together","suite distributed together","this suite is distributed together","this integrated suite is distributed together"].iter().any(|p|
        s.strip_prefix(p).is_some_and(|x|x.is_empty()||x.strip_prefix(" by ").is_some_and(publisher)))
}
fn selection_en(s:&str)->bool{
    ["choose one of ","select one of "].iter().any(|p|s.strip_prefix(p).and_then(|v|v.strip_suffix(" tools")).is_some_and(|n|
        ["the","available","two","three","four","five","six","seven","eight","nine","ten","eleven","twelve"].contains(&n)
        ||n.parse::<u8>().is_ok_and(|n|(2..=32).contains(&n))))
        ||["launch all tools","run all tools","choose one tool","select one tool"].contains(&s)
}
fn en_launcher<'a>(clause:&'a str,lower:&str)->Option<&'a str>{
    for pre in ["use the shared ","run the shared ","launch the shared ","use ","run "]{
        if let Some(tail)=lower.strip_prefix(pre){
            let (name,action)=tail.split_once(" to ")?;
            if selection_en(action){
                // Lowercased Unicode can differ in length; recover by splitting
                // the original at the ASCII separator rather than byte indexing.
                let rest=clause.get(pre.len()..)?;
                let (original,_)=rest.split_once(" to ").or_else(||rest.split_once(" TO "))?;
                if original.to_lowercase()==name&&launcher(original){return Some(original)}
            }
        }
    }
    None
}
fn zh_launcher(clause:&str)->Option<&str>{
    for pre in ["使用共享总启动器","使用总启动器","通过总启动器","运行总启动器","使用统一入口","通过统一入口"]{
        if let Some(rest)=clause.strip_prefix(pre){
            for suf in ["选择一个工具","选择其中一个工具","选择任一工具","启动全部工具","运行全部工具"]{
                if let Some(n)=rest.strip_suffix(suf){let n=n.trim();if launcher(n){return Some(n)}}
            }
        }
    } None
}
fn distribution_zh(s:&str)->bool{
    ["共同分发","统一分发","本合集共同分发","本合集统一分发","本套件共同分发","本套件统一分发"].contains(&s)
}
pub fn parse(text:&str)->Claim{
    if text.len()>8192{return Claim::Ambiguous}
    let folded=text.split_whitespace().collect::<Vec<_>>().join(" ");
    let lower=folded.to_lowercase();
    if !["suite","distributed together","共同分发","统一分发","总启动器","统一入口","合集","套件","independent tools","independent tool","separately installed","separate distribution","no common launcher","独立工具","独立安装","各自独立","分别安装","无统一入口"].iter().any(|p|lower.contains(p)){return Claim::None}
    // Quoted examples, negations, discussion, questions and contradictory
    // language cannot be proven by a substring. Withhold on unsupported prose.
    if text.contains(['"','\'','`','“','”','‘','’','「','」','『','』','?','？','>'])
      ||["not ","never ","without ","no shared","no suite","example","quotation","quoted","the phrase","discussion","hypothetical","sample text","independent tool","separately installed","separate distribution","no common launcher","不是","并非","没有","不共同","不统一","无总启动器","示例","引用","仅讨论","独立工具","独立安装","各自独立","分别安装","无统一入口","反例","假设"].iter().any(|p|lower.contains(p)){
        return Claim::Ambiguous
    }
    let normalized=folded.replace(". ","\n").replace(['。','！','!',';','；','，',','],"\n");
    let mut distribution=0;let mut launchers=Vec::new();
    for raw in normalized.lines(){
        let clause=raw.trim().trim_end_matches('.').trim();
        let low=clause.to_lowercase();
        if distribution_en(&low)||distribution_zh(clause){distribution+=1;continue}
        if let Some(name)=en_launcher(clause,&low).or_else(||zh_launcher(clause)){launchers.push(name.to_owned());continue}
        // This finite grammar makes no claim about arbitrary README prose.
        // Only the original explicitly corroborating resource sentence,
        // benign version label and blank clauses are safe additional text.
        if !["","shared model and python environment are supplied for every tool","共享模型和python环境供所有工具使用","version information"].contains(&low.as_str()){return Claim::Ambiguous}
    }
    match (distribution,launchers.as_slice()){
      (1,[name])=>Claim::Affirmative(name.clone()),_=>Claim::Ambiguous
    }
}
#[cfg(test)]
mod tests{
 use super::*;
 #[test] fn explicit_and_exact(){
  for s in [
   "One integrated suite distributed together by Fictional Studio; use the shared launch-all.cmd to choose one of four tools. Shared model and Python environment are supplied for every tool.",
   "This suite is distributed together. Use the shared launch-all.cmd to run all tools.",
   "本合集共同分发；使用总启动器 launch-all.cmd 选择其中一个工具。"
  ]{assert_eq!(parse(s),Claim::Affirmative("launch-all.cmd".into()),"{s}")}
  for s in [
    "These tools are not a suite distributed together. Shared purpose only. Launcher.exe belongs to an individual tool.",
    "这不是共同分发的合集，也没有总启动器。Launcher.exe 是一个独立工具的入口。",
    "The phrase \"suite distributed together\" appears in an example only. Shared topic; Launcher.exe is unrelated.",
    "此处是“共同分发”与“总启动器”的示例文字。Launcher.exe 是独立工具。",
    "Suite distributed together. Shared environment and total launcher Launcher.exe.",
    "共同分发，统一入口和总启动器 Launcher.exe。",
    "Suite distributed together; use the shared launch-all.cmd to run all tools; not\na suite.",
    "Suite distributed together; use the shared launch-all.cmd to run all tools; use the shared second.cmd to run all tools.",
    "Suite distributed together; use the shared ../launch-all.cmd to run all tools.",
    "本合集共同分发；使用总启动器 launch-all.cmd 选择其中一个工具。并非\n共同分发。",
  ]{assert_eq!(parse(s),Claim::Ambiguous,"{s}")}
  assert_eq!(parse("Shared topic and common folders."),Claim::None);
 }
}
