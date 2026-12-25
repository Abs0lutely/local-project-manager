//! Entirely synthetic: no platform backend is ever constructed here.
use lpm_os_win::credential::{Backend, Error, LogicalId, Store};
use std::{cell::{Cell, RefCell}, collections::BTreeMap};

#[derive(Default)]
struct Synthetic {
    vault: RefCell<BTreeMap<String, Vec<u8>>>,
    operations: Cell<usize>,
    bad_key: Cell<bool>,
}
impl Synthetic {
    fn touch(&self, id:&LogicalId)->Result<(),Error> {
        self.operations.set(self.operations.get()+1);
        if self.bad_key.get() && id.as_ref()=="blocked_123" {Err(Error::OsFailure)} else {Ok(())}
    }
}
impl Backend for &Synthetic {
    fn put(&self,id:&LogicalId,secret:&[u8])->Result<(),Error>{
        self.touch(id)?;
        self.vault.borrow_mut().insert(id.as_ref().into(),secret.into());
        Ok(())
    }
    fn read_with<T>(&self,id:&LogicalId,call:impl for<'a> FnOnce(&'a [u8])->T)->Result<T,Error>{
        self.touch(id)?;
        self.vault.borrow().get(id.as_ref()).map(|bytes|call(bytes)).ok_or(Error::NotFound)
    }
    fn delete(&self,id:&LogicalId)->Result<(),Error>{
        self.touch(id)?;
        self.vault.borrow_mut().remove(id.as_ref()).map(|_|()).ok_or(Error::NotFound)
    }
}
fn id(s:&str)->LogicalId {LogicalId::new(s).ok().unwrap()}

#[test]
fn per_slot_write_read_overwrite_remove_and_missing_are_independent() {
    let mem=Synthetic::default();
    let store=Store::new(&mem);
    let x=id("fixture_a");
    let y=id("fixture_b");
    assert_eq!(store.with_secret(&x,|_| panic!()),Err::<(),_>(Error::NotFound));
    store.set(&x,b"fixture a v1").unwrap();
    store.set(&y,b"fixture b").unwrap();
    store.set(&x,b"fixture a v2").unwrap();
    assert!(store.with_secret(&x,|s|s==b"fixture a v2").unwrap());
    assert!(store.with_secret(&y,|s|s==b"fixture b").unwrap());
    store.remove(&x).unwrap();
    assert_eq!(store.remove(&x),Err(Error::NotFound));
    assert_eq!(store.with_secret(&x,|_| panic!()),Err::<(),_>(Error::NotFound));
    assert!(store.with_secret(&y,|s|s==b"fixture b").unwrap());
}

#[test]
fn invalid_input_does_not_contact_backend_or_overwrite_prior_secret() {
    let mem=Synthetic::default();
    let store=Store::new(&mem);
    let x=id("fixture_a");
    for bad in ["../fixture_a", "LocalProjectManager.Native/v1/fixture_a", "*", "FIXTURE_A",
        "résumé_id","fixture_a\0b","fixture_a/else","fixture_a:other","short","-fixture_a"] {
        assert!(matches!(LogicalId::new(bad),Err(Error::InvalidId)));
    }
    assert_eq!(store.set(&x,b""),Err(Error::InvalidSecret));
    assert_eq!(store.set(&x,&[12;2561]),Err(Error::InvalidSecret));
    assert_eq!(mem.operations.get(),0);
    store.set(&x,&[0;2560]).unwrap();
    assert_eq!(store.set(&x,b""),Err(Error::InvalidSecret));
    assert!(store.with_secret(&x,|s|s==[0;2560]).unwrap());
}

#[test]
fn one_backend_failure_does_not_remove_or_change_other_slot() {
    let mem=Synthetic::default();
    let store=Store::new(&mem);
    let blocked=id("blocked_123");
    let other=id("fixture_b");
    store.set(&blocked,b"preserve on error").unwrap();
    store.set(&other,b"fixture b").unwrap();
    mem.bad_key.set(true);
    assert_eq!(store.set(&blocked,b"blocked"),Err(Error::OsFailure));
    assert_eq!(store.remove(&blocked),Err(Error::OsFailure));
    assert_eq!(store.with_secret(&blocked,|_| panic!()),Err::<(),_>(Error::OsFailure));
    assert!(store.with_secret(&other,|s|s==b"fixture b").unwrap());
    mem.bad_key.set(false);
    assert!(store.with_secret(&blocked,|s|s==b"preserve on error").unwrap());
}

#[test]
fn malformed_backend_buffers_are_never_given_to_consumer_or_reported() {
    let mem=Synthetic::default();
    let store=Store::new(&mem);
    let x=id("fixture_a");
    for size in [0,2561] {
        mem.vault.borrow_mut().insert(x.as_ref().into(),vec![42;size]);
        let err=store.with_secret(&x,|_| panic!("must not run")).unwrap_err();
        assert_eq!(err,Error::OsFailure);
        assert_eq!(format!("{err:?}"),"OsFailure");
    }
}
