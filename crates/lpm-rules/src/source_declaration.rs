//! Narrow local README source statements. A statement is not verified
//! publisher authenticity, actual use, independent ownership or execution.
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum Source { Portable, SelfDeployed, StandaloneCli }
impl Source {
 pub fn fact(self)->&'static str{match self{Self::Portable=>"portable_official",Self::SelfDeployed=>"self_deployed",Self::StandaloneCli=>"independent_cli"}}
}
#[derive(Clone,Debug,PartialEq,Eq)]
pub struct Positive{pub source:Source,pub entry:Option<String>,pub named_product:Option<String>}
#[derive(Clone,Debug,PartialEq,Eq)]
pub enum Claim{None,Ambiguous,Positive(Positive)}
#[derive(Clone,Debug,PartialEq,Eq)]
pub enum Resolution{None,Ambiguous,Positive{document:usize,claim:Positive}}
pub const MAX_DOCUMENTS:usize=16;
pub fn doc_name(n:&str)->bool{super::suite_declaration::doc_name(n)}
fn english_prefix<'a>(s:&'a str,pre:&str)->Option<&'a str>{
 let (a,b)=(s.get(..pre.len())?,s.get(pre.len()..)?);a.eq_ignore_ascii_case(pre).then_some(b)
}
fn polite_name(s:&str)->bool{
 !s.is_empty()&&s.len()<=128&&s.chars().all(|c|c.is_alphanumeric()||matches!(c,' '|'-'|'_'|'&'))
}
fn launcher(s:&str)->bool{
 !s.is_empty()&&s.len()<=255&&!s.ends_with([' ','.'])&&s.chars().all(|c|c.is_alphanumeric()||matches!(c,' '|'-'|'_'|'.'))
 &&s.rsplit_once('.').is_some_and(|(b,e)|!b.trim().is_empty()&&["exe","cmd","bat","sh","ps1"].iter().any(|x|e.eq_ignore_ascii_case(x)))
}
fn entry_clause(s:&str)->Option<String>{
 for pre in ["unzip and run ","run ","launch ","use "]{if let Some(n)=english_prefix(s,pre){return launcher(n).then(||n.to_owned())}}
 for pre in ["解压后运行","解压并运行","运行","启动"]{if let Some(n)=s.strip_prefix(pre){let n=n.trim();return launcher(n).then(||n.to_owned())}}
 None
}
fn portable(s:&str)->bool{
 let low=s.to_lowercase();
 ["official portable edition distributed directly by the publisher","official portable edition by the publisher","official portable edition distributed by the publisher",
  "官方便携版，由发布方直接分发","官方便携版，由发布方分发","官方便携版由发布方直接分发","官方便携版，发布方直接分发"].contains(&low.as_str())
 ||english_prefix(s,"official portable edition by ").is_some_and(|p|p.to_lowercase().ends_with(" publisher")&&polite_name(p))
}
fn self_deployed(s:&str)->bool{
 let low=s.to_lowercase();
 ["locally self-deployed from source by the owner of this workspace","self-deployed from source by the owner of this workspace",
  "this project is self-deployed from source by its owner","本工作区由用户自行从源码部署","本项目由用户自行从源码部署","本项目自行从源码部署","本地源码部署由用户完成"].contains(&low.as_str())
}
fn independent(s:&str)->Option<Option<String>>{
 let low=s.to_lowercase();
 if ["standalone command-line distribution","standalone command-line distribution for use on path",
   "standalone command-line distribution converting scripts","独立命令行发行","本工具为独立命令行发行","本工具独立命令行发行"].contains(&low.as_str()){return Some(None)}
 english_prefix(s,"standalone command-line distribution of ").and_then(|x|{
   let suffix=" for use on path";
   let split=x.len().checked_sub(suffix.len())?;
   x.get(split..).filter(|s|s.eq_ignore_ascii_case(suffix))?;
   x.get(..split)
 }).filter(|n|polite_name(n)).map(|n|Some(n.to_owned()))
}
pub fn mentions_source(text:&str)->bool{
 let lower=text.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase();
 ["official portable edition","self-deployed from source","standalone command-line distribution","官方便携版","自行从源码部署","本地源码部署","独立命令行发行"].iter().any(|q|lower.contains(q))
}
// A product-named local claim is narrower than the original publisher clause:
// require the declared product and the directly named executable stem to match.
// A warning against downloading repacks is not an affirmative source claim.
fn named_portable_statement(clause: &str) -> Option<String> {
    let (label, instruction) = clause.split_once(['，', ','])?;
    // Treat the edition as its own label. Without a word boundary, a suffix
    // such as 非官方便携版 ("unofficial portable edition") must not be parsed
    // as product "… 非" + a positive claim, even if a file has that name.
    let product_field = label.trim().strip_suffix("官方便携版")?;
    if !product_field.ends_with(char::is_whitespace) { return None; }
    let product = product_field.trim();
    if matches!(product.split_whitespace().last(), Some("非" | "不" | "假" | "伪")) { return None; }
    let instruction = instruction.trim();
    let action = instruction.strip_prefix("解压后").or_else(|| instruction.strip_prefix("解压并"))?.trim();
    let action = action.strip_prefix("直接").unwrap_or(action).trim();
    let file = action.strip_prefix("运行").or_else(|| action.strip_prefix("启动"))?.trim();
    let (stem, extension) = file.rsplit_once('.')?;
    (polite_name(product) && launcher(file) && extension.eq_ignore_ascii_case("exe")
        && product == stem).then(|| file.to_owned())
}
fn repack_download_warning(clause: &str) -> bool {
    let Some(prohibition) = clause.strip_prefix("请勿").or_else(|| clause.strip_prefix("勿")) else { return false };
    let prohibition = prohibition.trim();
    prohibition.strip_prefix("下载").or_else(|| prohibition.strip_prefix("使用"))
        .is_some_and(|object| object.trim() == "第三方整合包")
}
pub fn parse(text:&str)->Claim{
 if text.len()>8192{return Claim::Ambiguous}
 let folded=text.split_whitespace().collect::<Vec<_>>().join(" ");let lower=folded.to_lowercase();
 if !mentions_source(&lower){return Claim::None}
 // No quoted/example/trial/future/negative source declaration. Unknown
 // prose accompanying a claimed statement is withheld, not interpreted.
 if text.contains(['"','\'','`','“','”','‘','’','「','」','『','』','?','？','>'])||
   ["not ","never ","without ","cannot ","can not ","example","quotation","quoted","the phrase","discussion","hypothetical","sample text"," if ","if ","would ","could ","will ","future","plan to ","supposed","maybe ","might ","whether ","不是","并非","没有","不得","不要","未确认","示例","引用","仅讨论","反例","假设","如果","将来","计划","可能","也许"].iter().any(|x|lower.contains(x)){
     return Claim::Ambiguous
 }
 let normalized=folded.replace(". ","\n").replace(['。','！','!',';','；'],"\n");
 // Only accept this two-part Chinese form as a complete document, optionally
 // followed by an explicitly scoped download warning. Do not discard arbitrary
 // prose, negation or a competing declaration to salvage a positive.
 let mut clauses=normalized.lines().map(|v|v.trim().trim_end_matches('.').trim()).filter(|v|!v.is_empty());
 if let Some(file)=clauses.next().and_then(named_portable_statement){
    let ancillary=clauses.next();
    return if ancillary.is_none_or(repack_download_warning)&&clauses.next().is_none(){
        Claim::Positive(Positive{source:Source::Portable,entry:Some(file),named_product:None})
    }else{Claim::Ambiguous};
 }
 let mut source=None;let mut named=None;let mut named_product=None;let mut local_manifest=false;
 for raw in normalized.lines(){
   let clause=raw.trim().trim_end_matches('.').trim();if clause.is_empty(){continue}
   let kind=if portable(clause){Some(Source::Portable)}else if self_deployed(clause){Some(Source::SelfDeployed)}else if let Some(p)=independent(clause){named_product=p;Some(Source::StandaloneCli)}else{None};
   if let Some(k)=kind{if source.replace(k).is_some(){return Claim::Ambiguous}continue}
   if let Some(n)=entry_clause(clause){if named.replace(n).is_some(){return Claim::Ambiguous}continue}
   if ["follow the local deployment manifest","使用本地部署清单","依本地部署清单"].contains(&clause.to_lowercase().as_str()){
     if local_manifest{return Claim::Ambiguous}local_manifest=true;continue
   }
   if ["version information","版本信息"].contains(&clause.to_lowercase().as_str()){continue}
   return Claim::Ambiguous
 }
 match source{
   Some(Source::Portable) if named.is_some()&&!local_manifest=>Claim::Positive(Positive{source:Source::Portable,entry:named,named_product:None}),
   Some(Source::SelfDeployed) if local_manifest&&named.is_none()=>Claim::Positive(Positive{source:Source::SelfDeployed,entry:None,named_product:None}),
   Some(Source::StandaloneCli) if !local_manifest=>Claim::Positive(Positive{source:Source::StandaloneCli,entry:named,named_product}),
   _=>Claim::Ambiguous
 }
}
// We have a positive grammar, not a general multilingual entailment model.
// An additional unparsed local source document is not corroboration. Only
// structurally neutral metadata headings/versions may coexist with a positive
// claim. In particular absence of the exact English keywords in a second
// document cannot prove that it agrees with the first one.
pub fn neutral_metadata(text:&str)->bool{
 text.lines().all(|line|{
   let t=line.trim().trim_start_matches('#').trim().trim_end_matches(['.','。',':','：']).trim().to_lowercase();
   if t.is_empty() || matches!(t.as_str(),"release notes"|"plain release notes"|"version information"|"changelog"|"notes"|"版本说明"|"版本信息"|"发行说明"|"更新日志"){return true}
   let version=t.strip_prefix("version ").or_else(||t.strip_prefix("版本 ")).unwrap_or(&t).trim_start_matches('v');
   !version.is_empty() && version.len()<=32 && version.split('.').all(|c|!c.is_empty()&&c.len()<=8&&c.bytes().all(|b|b.is_ascii_digit()))
 })
}
/// Entries are exact, directly observed ordinary normal-entry names (not
/// path substrings); caller independently verifies current physical identities.
/// A standalone statement without a named launcher requires a unique direct
/// entry. A self-deployment needs an actual local manifest/source-entry pair.
pub fn resolve(docs:&[Option<&str>],entries:&[&str],source_manifest:bool)->Resolution{
 if docs.len()>MAX_DOCUMENTS{return Resolution::Ambiguous}
 let mut positive=None;let mut unknown=false;let mut ambiguous=false;
 for (i,d) in docs.iter().take(MAX_DOCUMENTS).enumerate(){
   match d.map(parse){
    None=>unknown=true,
    Some(Claim::None)=>{if !d.is_some_and(neutral_metadata){unknown=true}},
    Some(Claim::Ambiguous)=>ambiguous=true,
    Some(Claim::Positive(p))=>{if positive.replace((i,p)).is_some(){ambiguous=true}}
   }
 }
 let Some((document,mut claim))=positive else{return if ambiguous{Resolution::Ambiguous}else{Resolution::None}};
 if ambiguous||unknown||docs.len()>MAX_DOCUMENTS{return Resolution::Ambiguous}
 match claim.source{
   Source::Portable=>{if !claim.entry.as_deref().is_some_and(|n|entries.iter().filter(|x|**x==n).count()==1){return Resolution::Ambiguous}},
   Source::StandaloneCli=>{let [only]=entries else{return Resolution::Ambiguous};if !launcher(only)||claim.entry.as_deref().is_some_and(|n|n!=*only)||claim.named_product.as_deref().is_some_and(|n|only.rsplit_once('.').is_none_or(|(stem,_)|!stem.eq_ignore_ascii_case(n))){return Resolution::Ambiguous}claim.entry=Some((*only).into());},
   Source::SelfDeployed=>{if !source_manifest{return Resolution::Ambiguous}},
 }
 Resolution::Positive{document,claim}
}
#[cfg(test)]
mod tests{
 use super::*;
 #[test]fn examples_and_boundaries(){
  for text in ["Official portable edition distributed directly by the publisher; unzip and run Draw.exe.","Official portable edition by independent publisher. Run main.cmd.","官方便携版，由发布方直接分发；解压后运行 Main.exe。","Locally self-deployed from source by the owner of this workspace; follow the local deployment manifest.","Standalone command-line distribution of FFmpeg for use on PATH.","Standalone command-line distribution converting scripts.","独立命令行发行；运行 tool.exe。"]{assert!(matches!(parse(text),Claim::Positive(_)),"{text}")}
  for text in ["This is not an official portable edition from publisher; run Draw.exe.","Example: official portable edition by independent publisher. Run main.cmd.","We haven't self-deployed from source.","If standalone command-line distribution is used later.","官方便携版，由发布方直接分发；解压后运行 Main.exe.backup。","并非自行从源码部署。"]{assert_eq!(parse(text),Claim::Ambiguous,"{text}")}
  assert_eq!(parse("Neutral prose."),Claim::None);
  let doc=Some("Official portable edition by independent publisher. Run Main.cmd.");
  assert!(matches!(resolve(&[doc],&["Main.cmd"],false),Resolution::Positive{..}));
  assert_eq!(resolve(&[doc],&["main.cmd"],false),Resolution::Ambiguous);
  assert_eq!(resolve(&[doc,None],&["Main.cmd"],false),Resolution::Ambiguous);
  assert_eq!(resolve(&[doc,doc],&["Main.cmd"],false),Resolution::Ambiguous);
 }
}
