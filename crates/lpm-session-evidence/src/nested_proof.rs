#![forbid(unsafe_code)]
use std::collections::{BTreeMap,BTreeSet};

pub type Node=u32;
#[derive(Clone,Debug,Eq,PartialEq,Ord,PartialOrd)]
pub struct FileId { pub volume:u64,pub file:u128 }
#[derive(Clone,Debug,Eq,PartialEq)]
pub struct Product { pub name:String,pub publisher:String,pub version:[u16;4] }
impl Product {
    fn corroborated(&self,other:&Self)->bool {
        self==other && [&self.name,&self.publisher].iter().all(|s| !s.trim().is_empty() && s.trim()==s.as_str() && !s.chars().any(char::is_control))
            && self.version!=[0;4]
    }
}
#[derive(Clone,Debug)]
pub struct Registered { pub pinned_root:FileId, pub product:Product }
#[derive(Clone,Debug)]
pub enum Boundary {
    Clear, Registered(Registered), IndependentGitOrProduct, ConflictOrUnknown,
}
#[derive(Clone,Debug)]
pub struct Directory {
    pub id:Node,pub parent:Option<Node>,pub pinned:FileId,
    /// True only for a current, ordinary same-scan observation rechecked by handle.
    pub ordinary_rechecked:bool,pub boundary:Boundary,
}
#[derive(Clone,Debug)]
pub struct Scope {
    pub root:Node,pub pinned_root:FileId,pub complete:bool,pub directories:Vec<Directory>,
}
#[derive(Clone,Copy,Debug,Eq,PartialEq)]
pub enum OsSource { AppPathsExact, StaticStartMenu }
#[derive(Clone,Debug)]
pub enum OsEvidence { Confirmed{source:OsSource,target_node:Node,pinned_target:FileId}, Missing, Conflict }
#[derive(Clone,Debug)]
pub struct Executable {
    pub id:Node,pub parent:Node,pub pinned:FileId,pub ordinary_rechecked:bool,
    pub non_maintenance_confirmed:bool,pub pe:Product,pub os:OsEvidence,
}
#[derive(Clone,Debug,Eq,PartialEq)]
pub struct NormalEntryProof { pub install:Node,pub executable:Node,pub source:OsSource }
#[derive(Clone,Debug,Eq,PartialEq)]
pub enum Withheld { IncompleteScope, InvalidScope, InvalidEntry, UnverifiedLaunch, SourceConflict, BrokenChain, Boundary, NotRegistered, IdentityMismatch, ProductMismatch, CompetingEntries }
#[derive(Clone,Debug,Eq,PartialEq)]
pub struct EntryPresentation { pub proof:Option<NormalEntryProof>,pub preferred_by_user:Option<Node> }
/// A preference annotates the result; it cannot alter or create proof.
pub fn present(result:&Result<NormalEntryProof,Withheld>,preferred_by_user:Option<Node>)->EntryPresentation {
    EntryPresentation{proof:result.as_ref().ok().cloned(),preferred_by_user}
}
pub struct Adapter<'a> {
    scope:&'a Scope,nodes:BTreeMap<Node,&'a Directory>,identities:BTreeSet<FileId>,
}
impl<'a> Adapter<'a> {
    pub fn new(scope:&'a Scope)->Result<Self,Withheld> {
        if !scope.complete { return Err(Withheld::IncompleteScope) }
        let mut nodes=BTreeMap::new();
        let mut identities=BTreeSet::new();
        for dir in &scope.directories {
            if nodes.insert(dir.id,dir).is_some() || !identities.insert(dir.pinned.clone()) {
                return Err(Withheld::InvalidScope)
            }
        }
        let r=nodes.get(&scope.root).ok_or(Withheld::InvalidScope)?;
        if !r.ordinary_rechecked || r.parent.is_some() || r.pinned!=scope.pinned_root {
            return Err(Withheld::InvalidScope)
        }
        Ok(Self{scope,nodes,identities})
    }
    fn one(&self,e:&Executable)->Result<NormalEntryProof,Withheld>{
        if !e.ordinary_rechecked || !e.non_maintenance_confirmed || self.nodes.contains_key(&e.id) || self.identities.contains(&e.pinned) {
            return Err(Withheld::InvalidEntry)
        }
        let source=match &e.os {
            OsEvidence::Confirmed{source,target_node,pinned_target} if *target_node==e.id && *pinned_target==e.pinned=>*source,
            OsEvidence::Conflict=>return Err(Withheld::SourceConflict),
            _=>return Err(Withheld::UnverifiedLaunch),
        };
        let mut next=e.parent;
        let mut seen=BTreeSet::new();
        let mut nearest=None;
        loop {
            if seen.len()>=128 || !seen.insert(next) { return Err(Withheld::BrokenChain) }
            let n=self.nodes.get(&next).ok_or(Withheld::BrokenChain)?;
            if !n.ordinary_rechecked || n.pinned.volume!=e.pinned.volume { return Err(Withheld::BrokenChain) }
            if nearest.is_none() {
                match &n.boundary {
                    Boundary::Clear=>{},
                    Boundary::IndependentGitOrProduct|Boundary::ConflictOrUnknown=>return Err(Withheld::Boundary),
                    Boundary::Registered(r)=>{
                        if n.pinned!=r.pinned_root { return Err(Withheld::IdentityMismatch) }
                        if !e.pe.corroborated(&r.product) { return Err(Withheld::ProductMismatch) }
                        nearest=Some(next);
                    }
                }
            }
            if next==self.scope.root { break }
            next=n.parent.ok_or(Withheld::BrokenChain)?;
        }
        let install=nearest.ok_or(Withheld::NotRegistered)?;
        Ok(NormalEntryProof{install,executable:e.id,source})
    }
    /// Supply the full batch of approved-scope executable observations (never just a preference).
    /// Multiple proved entries for one installation are deliberately not ranked here.
    pub fn prove(&self,entries:&[Executable])->BTreeMap<Node,Result<NormalEntryProof,Withheld>> {
        let mut result=BTreeMap::new();
        let mut seen=BTreeSet::new();
        let mut duplicate=BTreeSet::new();
        let mut identities:BTreeMap<&FileId,Vec<Node>>=BTreeMap::new();
        let mut by_root:BTreeMap<Node,Vec<Node>>=BTreeMap::new();
        for e in entries {
            identities.entry(&e.pinned).or_default().push(e.id);
            if !seen.insert(e.id) { duplicate.insert(e.id); }
            let proof=self.one(e);
            if let Ok(p)=&proof { by_root.entry(p.install).or_default().push(e.id); }
            result.insert(e.id,proof);
        }
        for ids in by_root.values().filter(|ids| ids.len()>1 || ids.iter().any(|id|duplicate.contains(id))) {
            for id in ids { result.insert(*id,Err(Withheld::CompetingEntries)); }
        }
        for ids in identities.values().filter(|ids|ids.len()>1) {
            for id in ids { result.insert(*id,Err(Withheld::InvalidEntry)); }
        }
        for id in duplicate { result.insert(id,Err(Withheld::InvalidEntry)); }
        result
    }
}
