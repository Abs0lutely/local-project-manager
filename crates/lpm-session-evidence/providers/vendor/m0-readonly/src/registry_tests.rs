//! Synthetic, in-memory registry provider only. These tests do not call Win32.
use super::*;
use std::collections::HashMap;

type Slot=(RegistryHive,RegistryView);
const CU32:Slot=(RegistryHive::CurrentUser,RegistryView::Wow32);
const CU64:Slot=(RegistryHive::CurrentUser,RegistryView::Wow64);
const LM32:Slot=(RegistryHive::LocalMachine,RegistryView::Wow32);
const LM64:Slot=(RegistryHive::LocalMachine,RegistryView::Wow64);

#[derive(Default)]
struct Entry {
    name: Vec<u16>,
    open_error: Option<u32>,
    values: HashMap<Field,Result<RawValue,u32>>,
}
impl Entry {
    fn new(name:&str)->Self {Self{name:name.encode_utf16().collect(),..Self::default()}}
    fn named(name:&str,display:&str)->Self{Self::new(name).with(Field::DisplayName,Ok(sz(display)))}
    fn with(mut self,f:Field,v:Result<RawValue,u32>)->Self{self.values.insert(f,v);self}
}
#[derive(Default)]
struct ViewFixture { open_error:Option<u32>, entries:Vec<Result<Entry,u32>> }
#[derive(Default)]
struct Memory {
    views: HashMap<Slot,ViewFixture>,
    opened: Vec<Slot>,
    queried: Vec<(Slot,usize,Field)>,
}
impl Memory {
    fn view(&mut self,slot:Slot,entries:Vec<Result<Entry,u32>>) {
        self.views.insert(slot,ViewFixture{entries,..Default::default()});
    }
    fn unavailable(&mut self,slot:Slot,error:u32){
        self.views.insert(slot,ViewFixture{open_error:Some(error),entries:vec![]});
    }
    fn entries(&self,slot:&Slot)->&[Result<Entry,u32>] {
        self.views.get(slot).map(|v|v.entries.as_slice()).unwrap_or(&[])
    }
}
impl RegistryProvider for Memory {
    type View=Slot;
    type Key=(Slot,usize);
    fn open_view(&mut self,h:RegistryHive,v:RegistryView)->Result<Slot,u32>{
        let s=(h,v);self.opened.push(s);
        match self.views.get(&s).and_then(|x|x.open_error){Some(e)=>Err(e),None=>Ok(s)}
    }
    fn next_key(&mut self,s:&Slot,index:u32)->Result<Option<Vec<u16>>,u32>{
        match self.entries(s).get(index as usize){
            Some(Ok(entry))=>Ok(Some(entry.name.clone())),Some(Err(e))=>Err(*e),None=>Ok(None),
        }
    }
    fn open_key(&mut self,s:&Slot,name:&[u16])->Result<Self::Key,u32>{
        let (idx,entry)=self.entries(s).iter().enumerate().find_map(|(i,e)|e.as_ref().ok().filter(|x|x.name==name).map(|e|(i,e))).ok_or(FILE_NOT_FOUND)?;
        match entry.open_error{Some(e)=>Err(e),None=>Ok((*s,idx))}
    }
    fn value(&mut self,key:&Self::Key,f:Field)->Result<Option<RawValue>,u32>{
        self.queried.push((key.0,key.1,f));
        match self.entries(&key.0)[key.1].as_ref().unwrap().values.get(&f) {
            Some(Ok(value))=>Ok(Some(value.clone())),Some(Err(e))=>Err(*e),None=>Ok(None),
        }
    }
}
fn value(kind:u32,bytes:Vec<u8>)->RawValue{RawValue{kind,bytes}}
fn words(kind:u32,w:&[u16])->RawValue{value(kind,w.iter().flat_map(|x|x.to_le_bytes()).collect())}
fn sz(s:&str)->RawValue{words(REG_SZ_KIND,&s.encode_utf16().chain(Some(0)).collect::<Vec<_>>())}
fn dword(n:u32)->RawValue{value(REG_DWORD_KIND,n.to_le_bytes().to_vec())}
fn issue(slot:Slot,phase:&'static str,status:u32)->RegistryIssue{
    RegistryIssue{hive:slot.0,view:slot.1,phase,status}
}
#[test]
fn empty_views_are_normal_and_all_four_are_attempted() {
    let mut p=Memory::default();
    assert_eq!(collect(&mut p),UninstallInventory::default());
    assert_eq!(p.opened,vec![CU32,CU64,LM32,LM64]);
    assert!(p.queried.is_empty());
}
#[test]
fn equal_names_across_views_are_distinct_evidence_not_merged() {
    let mut p=Memory::default();
    for s in [CU32,CU64,LM32,LM64]{p.view(s,vec![Ok(Entry::named("key","Same Label"))]);}
    let out=collect(&mut p);
    assert!(out.issues.is_empty());
    assert_eq!(out.records.len(),4);
    assert_eq!(out.records.iter().map(|x|(x.hive,x.view)).collect::<Vec<_>>(),vec![CU32,CU64,LM32,LM64]);
    assert!(out.records.iter().all(|x|x.display_name=="Same Label"));
}
#[test]
fn missing_blank_and_bad_required_names_do_not_make_records() {
    let mut p=Memory::default();
    p.view(CU32,vec![
        Ok(Entry::new("absent").with(Field::InstallLocation,Ok(sz("C:\\fake")))),
        Ok(Entry::named("blank"," \t")),
        Ok(Entry::named("empty","")),
        Ok(Entry::new("odd").with(Field::DisplayName,Ok(value(REG_SZ_KIND,vec![65])))),
        Ok(Entry::new("surrogate").with(Field::DisplayName,Ok(words(REG_SZ_KIND,&[0xd800,0])))),
        Ok(Entry::new("wrongkind").with(Field::DisplayName,Ok(dword(1)))),
        Ok(Entry::new("hidden").with(Field::DisplayName,Ok(words(REG_SZ_KIND,&[65,0,66,0])))),
        Ok(Entry::new("zero_bytes").with(Field::DisplayName,Ok(value(REG_SZ_KIND,vec![])))),
        Ok(Entry::new("no_permission").with(Field::DisplayName,Err(5))),
        Ok(Entry::named("good","Valid Name")),
    ]);
    let inv=collect(&mut p);
    assert_eq!(inv.records.len(),1);
    assert_eq!(inv.records[0].display_name,"Valid Name");
    assert_eq!(inv.issues,vec![issue(CU32,"value_invalid",INVALID_DATA);6].into_iter()
        .chain([issue(CU32,"value_read",5)]).collect::<Vec<_>>());
    // No additional fields queried on rows without valid DisplayName.
    assert!(p.queried.iter().all(|(_,i,f)|*i==9||*f==Field::DisplayName));
}
#[test]
fn malformed_optional_values_report_error_without_discarding_valid_name() {
    let mut p=Memory::default();
    p.view(LM64,vec![Ok(Entry::named("good","Valid")
        .with(Field::Publisher,Ok(words(REG_SZ_KIND,&[0xd800])))
        .with(Field::DisplayVersion,Err(5))
        .with(Field::InstallLocation,Ok(words(REG_EXPAND_SZ_KIND,&"%ProgramFiles%\\Fake".encode_utf16().chain(Some(0)).collect::<Vec<_>>())))
        .with(Field::SystemComponent,Ok(dword(2)))
        .with(Field::WindowsInstaller,Ok(dword(0))))]);
    let out=collect(&mut p);
    let r=&out.records[0];
    assert_eq!(r.publisher,None);
    assert_eq!(r.display_version,None);
    assert_eq!(r.install_location.as_deref(),Some("%ProgramFiles%\\Fake")); // no expansion
    assert_eq!(r.system_component,None);
    assert_eq!(r.windows_installer,Some(false));
    assert_eq!(out.issues,vec![issue(LM64,"value_invalid",INVALID_DATA),issue(LM64,"value_read",5),issue(LM64,"value_invalid",INVALID_DATA)]);
    assert_eq!(p.queried.iter().map(|(_,_,f)|*f).collect::<Vec<_>>(),vec![
        Field::DisplayName,Field::Publisher,Field::DisplayVersion,Field::InstallLocation,Field::SystemComponent,Field::WindowsInstaller
    ]);
}
#[test]
fn missing_inaccessible_and_partial_views_keep_other_evidence() {
    let mut p=Memory::default();
    p.unavailable(CU32,FILE_NOT_FOUND);
    p.unavailable(CU64,5);
    let mut denied=Entry::named("deny","Unreachable");denied.open_error=Some(5);
    p.view(LM32,vec![Ok(denied),Ok(Entry::named("valid","Read Before Enum Error")),Err(123),Ok(Entry::named("after","Not Observed"))]);
    p.view(LM64,vec![Ok(Entry::named("other","Read After Other View Error").with(Field::WindowsInstaller,Ok(dword(1))))]);
    let out=collect(&mut p);
    assert_eq!(p.opened,vec![CU32,CU64,LM32,LM64]);
    assert_eq!(out.issues,vec![issue(CU32,"view_missing",FILE_NOT_FOUND),issue(CU64,"view_unavailable",5),
        issue(LM32,"key_open",5),issue(LM32,"enumerate",123)]);
    assert_eq!(out.records.iter().map(|x|x.display_name.as_str()).collect::<Vec<_>>(),vec!["Read Before Enum Error","Read After Other View Error"]);
    assert_eq!(out.records[1].windows_installer,Some(true));
}
#[test]
fn bounds_and_provider_size_change_do_not_become_clean_absence() {
    let mut p=Memory::default();
    p.view(CU64,vec![Ok(Entry::named("bounded","Bounded")
        .with(Field::Publisher,Ok(value(REG_SZ_KIND,vec![0;16_386])))
        .with(Field::DisplayVersion,Err(MORE_DATA))
        .with(Field::SystemComponent,Ok(value(REG_DWORD_KIND,vec![0;8])))
        .with(Field::WindowsInstaller,Ok(value(REG_SZ_KIND,vec![1,0,0,0]))))]);
    let out=collect(&mut p);
    assert_eq!(out.records.len(),1);
    let r=&out.records[0];
    assert_eq!((r.publisher.as_ref(),r.display_version.as_ref(),r.system_component,r.windows_installer),(None,None,None,None));
    assert_eq!(out.issues,vec![issue(CU64,"value_invalid",MORE_DATA),issue(CU64,"value_read",MORE_DATA),
        issue(CU64,"value_invalid",MORE_DATA),issue(CU64,"value_invalid",INVALID_DATA)]);
}
#[test]
fn invalid_enumerated_names_are_never_opened_and_do_not_halt_view() {
    let mut p=Memory::default();
    let invalid1=Entry{name:vec![],..Default::default()};
    let invalid2=Entry{name:vec![65,0,66],..Default::default()};
    let invalid3=Entry::new("nested\\not-one-child");
    let invalid4=Entry{name:vec![65;256],..Default::default()};
    p.view(CU32,vec![Ok(invalid1),Ok(invalid2),Ok(invalid3),Ok(invalid4),Ok(Entry::named("valid","Subkey"))]);
    let out=collect(&mut p);
    assert_eq!(out.issues,vec![issue(CU32,"key_name_invalid",INVALID_DATA);4]);
    assert_eq!(out.records.len(),1);
    assert!(p.queried.iter().all(|(_,i,_)|*i==4));
}
#[test]
fn string_termination_and_boolean_decode_are_precise() {
    assert_eq!(text(words(REG_SZ_KIND,&[65])).unwrap(),Some("A".into())); // no NUL required to decode length
    assert_eq!(text(words(REG_SZ_KIND,&[65,0,0])).unwrap(),Some("A".into()));
    assert_eq!(text(words(REG_SZ_KIND,&[0])).unwrap(),None);
    assert_eq!(text(words(REG_SZ_KIND,&[32,32,0])).unwrap(),None);
    assert_eq!(text(words(REG_SZ_KIND,&[65,0,66])).unwrap_err(),INVALID_DATA);
    assert_eq!(boolean(dword(0)).unwrap(),Some(false));
    assert_eq!(boolean(dword(1)).unwrap(),Some(true));
    assert_eq!(boolean(dword(2)).unwrap_err(),INVALID_DATA);
    assert_eq!(boolean(value(REG_DWORD_KIND,vec![1])).unwrap_err(),INVALID_DATA);
}
#[cfg(not(windows))]
#[test]
fn native_registry_remains_explicitly_unsupported_off_windows(){
    assert!(matches!(read_uninstall_registry_scoped(&|_|false),Err(ProbeError::UnsupportedPlatform)));
}

#[test]
fn scoped_provider_never_reads_private_product_fields_of_outside_entries(){
    let mut p=Memory::default();
    p.view(CU32,vec![
        Ok(Entry::named("outside","not authorized").with(Field::InstallLocation,Ok(sz("C:/Other")))),
        Ok(Entry::named("in_scope","Example product").with(Field::InstallLocation,Ok(sz("C:/OwnedFixture")))),
        Ok(Entry::named("unknown_location","not authorized")),
    ]);
    let got=collect_with(&mut p,Some(&|location|location=="C:/OwnedFixture"));
    assert_eq!(got.records.len(),1);
    assert_eq!(got.records[0].display_name,"Example product");
    assert!(p.queried.iter().all(|(_,i,f)|*i==1||*f==Field::InstallLocation));
    assert_eq!(p.opened,vec![CU32,CU64,LM32,LM64]);
}
