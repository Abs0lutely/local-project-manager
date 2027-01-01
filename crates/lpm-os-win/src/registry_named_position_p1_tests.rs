//! P1: real audit reported observed program root but no_exact_position. This
//! fixture models the official upstream MSI contract (literal product Path /
//! Version, missing standard InstallLocation); no actual user registry is
//! available in the sanitized audit. Provider input is deliberately synthetic.
use super::*;
struct Fixture {
    product: &'static str,
    version: &'static str,
    location: Option<&'static str>,
    named: [Option<(&'static str, &'static str)>; 2],
    error: Option<RegistryView>,
    component: bool,
    msi: bool,
    named_calls: usize,
}
fn fixture()->Fixture {
    Fixture{product:"Example Basic",version:"5.4.5",location:None,
        named:[Some((r"F:\Programs\Example Basic","5.4.5")),None],error:None,
        component:false,msi:true,named_calls:0}
}
fn sz(s:&str)->RawValue{RawValue{kind:REG_SZ_KIND,bytes:s.encode_utf16().chain(Some(0)).flat_map(u16::to_le_bytes).collect()}}
fn boolean_value(b:bool)->RawValue{RawValue{kind:REG_DWORD_KIND,bytes:vec![b as u8,0,0,0]}}
impl RegistryProvider for Fixture {
    type View=(RegistryHive,RegistryView);
    type Key=();
    fn open_view(&mut self,h:RegistryHive,v:RegistryView)->Result<Self::View,u32>{Ok((h,v))}
    fn next_key(&mut self,v:&Self::View,i:u32)->Result<Option<Vec<u16>>,u32>{
        Ok((i==0&&*v==(RegistryHive::LocalMachine,RegistryView::Wow64)).then(||"{AABBCCDD-EEFF-AAAA-BBBB-CCCCDDDD1111}".encode_utf16().collect()))
    }
    fn open_key(&mut self,_:&Self::View,_:&[u16])->Result<(),u32>{Ok(())}
    fn value(&mut self,_:&(),field:Field)->Result<Option<RawValue>,u32>{
        Ok(match field{
            Field::DisplayName=>Some(sz(self.product)),
            Field::DisplayVersion=>Some(sz(self.version)),
            Field::Publisher=>Some(sz("Example Publisher")),
            Field::InstallLocation=>self.location.map(sz),
            Field::WindowsInstaller=>Some(boolean_value(self.msi)),
            Field::SystemComponent=>Some(boolean_value(self.component)),
            _=>None,
        })
    }
    fn named_msi_location(&mut self,product:&str,view:RegistryView)->Result<Option<(String,String)>,u32>{
        self.named_calls+=1;
        assert_eq!(product,self.product);
        if self.error==Some(view){return Err(5)}
        let i=if view==RegistryView::Wow32{0}else{1};
        Ok(self.named[i].map(|(p,v)|(p.to_owned(),v.to_owned())))
    }
}
#[test]
fn p1_absent_install_location_recovers_literal_same_product_version(){
    let mut f=fixture();
    let s=collect_installations(&mut f,8);
    assert_eq!(s.observations.len(),1,"the registered program must no longer disappear before directory matching");
    assert_eq!(s.observations[0].location,r"F:\Programs\Example Basic");
    let p=s.observations[0].product.as_ref().expect("eligible MSI");
    assert!(s.named_location_digests.contains(&p.key_digest));
    assert_eq!(p.display_name,"Example Basic");
    assert_eq!(f.named_calls,2);
}
#[test]
fn p1_named_location_does_not_replace_present_position_or_promote_conflicts(){
    let mut f=fixture();f.location=Some(r"F:\Actual");
    let s=collect_installations(&mut f,8);
    assert_eq!(s.observations[0].location,r"F:\Actual");
    assert!(s.named_location_digests.is_empty());
    assert_eq!(f.named_calls,0);
    for mut f in [
        Fixture{named:[None,None],..fixture()},
        Fixture{named:[Some((r"F:\Programs\Example Basic","5.4.4")),None],..fixture()},
        Fixture{named:[Some((r"F:\Programs\Example Basic","5.4.5")),Some((r"G:\Other","5.4.5"))],..fixture()},
        Fixture{named:[Some((r"F:\%TEMP%\Example","5.4.5")),None],..fixture()},
        Fixture{named:[Some((r"F:\Programs\..\Other","5.4.5")),None],..fixture()},
        Fixture{error:Some(RegistryView::Wow64),..fixture()},
        Fixture{component:true,..fixture()},
        Fixture{msi:false,..fixture()},
        Fixture{product:r"Example\Subkey",..fixture()},
    ]{
        let s=collect_installations(&mut f,8);
        assert!(s.observations.is_empty(),"{:?}",s.counts);
        assert!(s.named_location_digests.is_empty());
    }
}

#[test]
fn p1_msi_omitted_zero_build_label_matches_but_other_versions_do_not(){
    // Microsoft's MSI ProductVersion contract ignores the optional fourth
    // field; the upstream installer explicitly writes the four-part version
    // ending in .0 to its private key. Only that zero omission is accepted.
    let mut f=Fixture{named:[Some((r"F:\Programs\Example Basic","5.4.5.0")),None],..fixture()};
    let s=collect_installations(&mut f,8);
    assert_eq!(s.observations.len(),1,"recognized MSI zero-label form");
    let mut wrong=Fixture{named:[Some((r"F:\Programs\Example Basic","5.4.5.1")),None],..fixture()};
    assert!(collect_installations(&mut wrong,8).observations.is_empty());
}
