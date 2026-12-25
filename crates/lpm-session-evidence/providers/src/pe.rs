//! Bounded PE/COFF embedded version-resource reader. No loader, MUI or imports.
use crate::{bounded_text,VersionEvidence};
use std::io::{Read,Seek,SeekFrom};

const MAX_HEADER:u64=1024*1024;
const MAX_RESOURCE:u32=256*1024*1024;
const MAX_NODE_ENTRIES:usize=256;
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum Error{Unavailable,Malformed,Limit,Changed,Ambiguous}
impl Error{
    pub fn code(self)->&'static str{match self {
        Self::Unavailable=>"pe_version_unavailable",Self::Malformed=>"pe_version_malformed",
        Self::Limit=>"pe_version_budget",Self::Changed=>"pe_observed_size_changed",
        Self::Ambiguous=>"pe_version_conflict",
    }}
}
fn u16_at(b:&[u8],p:usize)->Option<u16>{Some(u16::from_le_bytes(b.get(p..p.checked_add(2)?)?.try_into().ok()?))}
fn u32_at(b:&[u8],p:usize)->Option<u32>{Some(u32::from_le_bytes(b.get(p..p.checked_add(4)?)?.try_into().ok()?))}
fn align4(n:usize)->Option<usize>{Some(n.checked_add(3)?&!3)}
type R<T>=Result<T,Error>;
fn checked<T>(o:Option<T>)->R<T>{o.ok_or(Error::Malformed)}
fn read_at<Rd:Read+Seek>(io:&mut Rd,off:u64,count:usize,size:u64)->R<Vec<u8>>{
    if off.checked_add(count as u64).is_none_or(|n|n>size){return Err(Error::Malformed);}
    io.seek(SeekFrom::Start(off)).map_err(|_|Error::Unavailable)?;
    let mut b=vec![0;count];
    io.read_exact(&mut b).map_err(|_|Error::Changed)?;
    Ok(b)
}
#[derive(Clone,Copy)]
struct Section {rva:u32,raw_off:u32,raw_size:u32}
fn offset(sections:&[Section],rva:u32,len:u32)->R<u64>{
    let mut found=None;
    for s in sections{
        if let Some(delta)=rva.checked_sub(s.rva){
            if delta.checked_add(len).is_some_and(|v|v<=s.raw_size) {
                if found.is_some(){return Err(Error::Ambiguous);}
                found=Some(u64::from(s.raw_off)+u64::from(delta));
            }
        }
    }
    found.ok_or(Error::Malformed)
}
fn resource_at<Rd:Read+Seek>(
    io:&mut Rd,base:u64,pos:usize,count:usize,region:u32,size:u64,
)->R<Vec<u8>>{
    if pos.checked_add(count).is_none_or(|end|end>region as usize){return Err(Error::Malformed);}
    read_at(io,base+pos as u64,count,size)
}
fn directory<Rd:Read+Seek>(io:&mut Rd,base:u64,pos:usize,region:u32,size:u64)->R<Vec<(u32,u32)>>{
    let header=resource_at(io,base,pos,16,region,size)?;
    let named=checked(u16_at(&header,12))? as usize;
    let ids=checked(u16_at(&header,14))? as usize;
    let n=named+ids;
    if n>MAX_NODE_ENTRIES{return Err(Error::Limit);}
    let mut out=Vec::with_capacity(n);
    let entries=resource_at(io,base,pos+16,n*8,region,size)?;
    for i in 0..n{
        let at=i*8;
        out.push((checked(u32_at(&entries,at))?,checked(u32_at(&entries,at+4))?));
    }
    Ok(out)
}
fn subdirectory(x:u32)->R<usize>{
    if x&0x80000000==0{return Err(Error::Malformed);}
    Ok((x&0x7fffffff) as usize)
}
pub fn read<Rd:Read+Seek>(io:&mut Rd,size:u64)->R<VersionEvidence>{
    let dos=read_at(io,0,64,size)?;
    if dos.get(..2)!=Some(b"MZ"){return Err(Error::Unavailable);}
    let pe=checked(u32_at(&dos,60))? as u64;
    if !(64..=MAX_HEADER).contains(&pe){return Err(Error::Limit);}
    let header=read_at(io,pe,24,size)?;
    if header.get(..4)!=Some(b"PE\0\0"){return Err(Error::Unavailable);}
    let sections_n=checked(u16_at(&header,6))? as usize;
    let optsize=checked(u16_at(&header,20))? as usize;
    if sections_n==0||sections_n>96||!(96..=4096).contains(&optsize){return Err(Error::Limit);}
    let opts=read_at(io,pe+24,optsize,size)?;
    let (nd,array)=match checked(u16_at(&opts,0))?{
        0x10b=>(92,96),0x20b=>(108,112),_=>return Err(Error::Unavailable),
    };
    if checked(u32_at(&opts,nd))?<3{return Err(Error::Unavailable);}
    let rva=checked(u32_at(&opts,array+16))?;
    let len=checked(u32_at(&opts,array+20))?;
    if rva==0||len==0{return Err(Error::Unavailable);}
    if len>MAX_RESOURCE{return Err(Error::Limit);}
    let data=read_at(io,pe+24+optsize as u64,sections_n*40,size)?;
    let sections=data.chunks_exact(40).map(|s|Ok(Section{
        rva:checked(u32_at(s,12))?,raw_off:checked(u32_at(s,20))?,raw_size:checked(u32_at(s,16))?,
    })).collect::<R<Vec<_>>>()?;
    let local_base=offset(&sections,rva,len)?;
    let types=directory(io,local_base,0,len,size)?;
    let mut ver=types.into_iter().filter(|(k,_)|*k==16);
    let (_,node)=ver.next().ok_or(Error::Unavailable)?;
    if ver.next().is_some(){return Err(Error::Ambiguous);}
    let names=directory(io,local_base,subdirectory(node)?,len,size)?;
    let mut answer=None;
    let mut checked_variants=0;
    for (id,n) in names{
        if id&0x80000000!=0{return Err(Error::Unavailable);}
        for (language,leaf) in directory(io,local_base,subdirectory(n)?,len,size)?{
            if language&0x80000000!=0||leaf&0x80000000!=0{return Err(Error::Malformed);}
            checked_variants+=1;
            if checked_variants>32{return Err(Error::Limit);}
            let leaf=leaf as usize;
            let record=resource_at(io,local_base,leaf,16,len,size)?;
            let data_rva=checked(u32_at(&record,0))?;
            let data_size=checked(u32_at(&record,4))?;
            if data_size>65535{return Err(Error::Limit);}
            let start=checked(data_rva.checked_sub(rva))? as usize;
            let raw=resource_at(io,local_base,start,data_size as usize,len,size)?;
            let item=version(&raw)?;
            if answer.as_ref().is_some_and(|prev|prev!=&item){return Err(Error::Ambiguous);}
            answer=Some(item);
        }
    }
    answer.ok_or(Error::Unavailable)
}

struct Block<'a> {
    end:usize,child:usize,key:String,typ:u16,value:&'a [u8],
}
fn block(b:&[u8],at:usize,limit:usize)->R<Block<'_>>{
    let size=checked(u16_at(b,at))? as usize;
    let words=checked(u16_at(b,at+2))? as usize;
    let typ=checked(u16_at(b,at+4))?;
    let end=checked(at.checked_add(size))?;
    if size<8||end>limit||end>b.len()||typ>1{return Err(Error::Malformed);}
    let mut end_key=at+6;let mut key=Vec::new();
    loop{
        if end_key+2>end||key.len()>64{return Err(Error::Malformed);}
        let ch=checked(u16_at(b,end_key))?;end_key+=2;
        if ch==0{break;}
        key.push(ch);
    }
    let key=String::from_utf16(&key).map_err(|_|Error::Malformed)?;
    let start=checked(align4(end_key))?;
    let n=words*(if typ==1{2}else{1});
    let value_end=checked(start.checked_add(n))?;
    // Final zero-alignment padding may be absent if there are no values or children.
    let value=if n==0{&[][..]}else{
        if value_end>end{return Err(Error::Malformed);}
        checked(b.get(start..value_end))?
    };
    let child=checked(align4(value_end))?.min(end);
    Ok(Block{end,child,key,typ,value})
}
fn parse_children<'a>(b:&'a [u8],x:&Block<'a>,cap:usize)->R<Vec<Block<'a>>>{
    let mut children=Vec::new();let mut pos=x.child;
    while pos<x.end {
        if x.end-pos<=3&&b[pos..x.end].iter().all(|b|*b==0){break;}
        if children.len()>=cap{return Err(Error::Limit);}
        let item=block(b,pos,x.end)?;
        pos=checked(align4(item.end))?;
        children.push(item);
    }
    Ok(children)
}
fn string(v:&[u8])->R<String>{
    if v.is_empty(){return Err(Error::Unavailable);}
    if v.len()>1026||v.len()%2!=0{return Err(Error::Limit);}
    let units:Vec<_>=v.chunks_exact(2).map(|p|u16::from_le_bytes([p[0],p[1]])).collect();
    let Some(end)=units.iter().position(|&u|u==0)else{return Err(Error::Malformed);};
    if units[end..].iter().any(|&u|u!=0){return Err(Error::Malformed);}
    let s=String::from_utf16(&units[..end]).map_err(|_|Error::Malformed)?;
    if bounded_text(&s).is_none(){return Err(Error::Unavailable);}
    Ok(s.trim().to_owned())
}
fn fixed(v:&[u8],at:usize)->R<String>{
    let ms=checked(u32_at(v,at))?;
    let ls=checked(u32_at(v,at+4))?;
    Ok(format!("{}.{}.{}.{}",ms>>16,ms&65535,ls>>16,ls&65535))
}
fn set(to:&mut Option<String>,text:String)->R<()>{
    if to.as_ref().is_some_and(|old|old!=&text){return Err(Error::Ambiguous);}
    *to=Some(text);Ok(())
}
pub fn version(b:&[u8])->R<VersionEvidence>{
    if b.len()<8||b.len()>65535{return Err(Error::Limit);}
    let root=block(b,0,b.len())?;
    if root.key!="VS_VERSION_INFO"||root.typ!=0||root.value.len()!=52||checked(u32_at(root.value,0))?!=0xfeef04bd {
        return Err(Error::Malformed);
    }
    let mut p=VersionEvidence{file_version:Some(fixed(root.value,8)?),..VersionEvidence::default()};
    for meta in parse_children(b,&root,4)?{
        if meta.key!="StringFileInfo"{continue;}
        for table in parse_children(b,&meta,16)?{
            if table.key.len()!=8||!table.key.bytes().all(|b|b.is_ascii_hexdigit()){return Err(Error::Malformed);}
            for item in parse_children(b,&table,64)?{
                let target=match item.key.as_str() {
                    "ProductName"=>&mut p.product_name,"CompanyName"=>&mut p.company_name,"ProductVersion"=>&mut p.product_version,
                    _=>continue,
                };
                if item.typ!=1 {return Err(Error::Malformed);}
                match string(item.value){
                    Ok(s)=>set(target,s)?,
                    Err(Error::Unavailable)=>{},
                    Err(e)=>return Err(e),
                }
            }
        }
    }
    if p.product_version.is_none(){p.product_version=Some(fixed(root.value,16)?);}
    Ok(p)
}
