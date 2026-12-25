//! App-scoped Generic Credentials only; not connected to IPC/CLI or backup.
const PREFIX: &str = "LocalProjectManager.Native/v1/";
const MAX_BLOB: usize = 2560;
// Code-only failures: never capture raw host/path/target, Win32 messages, or bytes.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Error { InvalidId, InvalidSecret, Unsupported, NotFound, OsFailure }

/// A product-generated opaque ID (not a raw Credential Manager target).
pub struct LogicalId(String);
impl LogicalId {
    pub fn new(id:&str)->Result<Self,Error> {
        if !(8..=64).contains(&id.len()) || !id.bytes().all(|b|b.is_ascii_lowercase()||b.is_ascii_digit()||b==b'-'||b==b'_')
            || !id.as_bytes()[0].is_ascii_alphanumeric() || !id.as_bytes()[id.len()-1].is_ascii_alphanumeric() {
            return Err(Error::InvalidId);
        }
        Ok(Self(id.to_owned()))
    }
    #[cfg(any(windows, test))]
    fn target(&self)->String {format!("{PREFIX}{}", self.0)}
}
/// Small injectable backend: only exact, already validated product IDs.
pub trait Backend {
    fn put(&self,id:&LogicalId,secret:&[u8])->Result<(),Error>;
    fn read_with<T>(&self,id:&LogicalId,call:impl for<'a> FnOnce(&'a [u8])->T)->Result<T,Error>;
    fn delete(&self,id:&LogicalId)->Result<(),Error>;
}
/// Keeps policy checks identical between Windows and a synthetic test backend.
pub struct Store<B>(B);
impl<B:Backend> Store<B> {
    pub fn new(backend:B)->Self {Self(backend)}
    pub fn set(&self,id:&LogicalId,secret:&[u8])->Result<(),Error> {
        if !valid_blob(secret){return Err(Error::InvalidSecret)}
        self.0.put(id,secret)
    }
    pub fn with_secret<T>(&self,id:&LogicalId,call:impl for<'a> FnOnce(&'a [u8])->T)->Result<T,Error> {
        self.0.read_with(id,|bytes| {
            if !valid_blob(bytes){return Err(Error::OsFailure)}
            Ok(call(bytes))
        })?
    }
    pub fn remove(&self,id:&LogicalId)->Result<(),Error> {
        self.0.delete(id)
    }
}
fn valid_blob(bytes:&[u8])->bool {!bytes.is_empty()&&bytes.len()<=MAX_BLOB}
impl AsRef<str> for LogicalId {
    /// Canonical product logical ID, never the native target or its secret.
    fn as_ref(&self)->&str { &self.0 }
}
struct Platform;
impl Backend for Platform {
    fn put(&self,id:&LogicalId,secret:&[u8])->Result<(),Error> {
        #[cfg(windows)]
        {win::set(id,secret)}
        #[cfg(not(windows))]
        {let _=(id,secret,PREFIX);Err(Error::Unsupported)}
    }
    fn read_with<T>(&self,id:&LogicalId,call:impl for<'a> FnOnce(&'a [u8])->T)->Result<T,Error>{
        #[cfg(windows)]
        {win::with_secret(id,call)}
        #[cfg(not(windows))]
        {let _=(id,call);Err(Error::Unsupported)}
    }
    fn delete(&self,id:&LogicalId)->Result<(),Error>{
        #[cfg(windows)]
        {win::remove(id)}
        #[cfg(not(windows))]
        {let _=id;Err(Error::Unsupported)}
    }
}
/// Only a caller-authorized product ID is writable. This replaces that slot only.
/// There is intentionally no enumeration, UI/CLI command, or automatic invocation.
pub fn set(id:&LogicalId,secret:&[u8])->Result<(),Error>{
    Store::new(Platform).set(id,secret)
}
/// The returned value cannot borrow the secret; a caller still must not copy it
/// into logs, an error, a response envelope, an environment dump, or persistence.
pub fn with_secret<T>(id:&LogicalId,call:impl for<'a> FnOnce(&'a [u8])->T)->Result<T,Error>{
    Store::new(Platform).with_secret(id,call)
}
pub fn remove(id:&LogicalId)->Result<(),Error>{
    Store::new(Platform).remove(id)
}

#[cfg(windows)]
mod win {
    use super::{Error,LogicalId,MAX_BLOB};
    use windows_sys::Win32::Foundation::{GetLastError,ERROR_NOT_FOUND};
    use windows_sys::Win32::Security::Credentials::{
        CredDeleteW,CredFree,CredReadW,CredWriteW,CREDENTIALW,CRED_PERSIST_LOCAL_MACHINE,CRED_TYPE_GENERIC
    };
    fn target(id:&LogicalId)->Vec<u16>{id.target().encode_utf16().chain(Some(0)).collect()}
    fn last()->Error {
        if unsafe{GetLastError()}==ERROR_NOT_FOUND {Error::NotFound} else {Error::OsFailure}
    }
    struct Stage(Vec<u8>);
    impl Drop for Stage {
        fn drop(&mut self){
            for b in &mut self.0 {unsafe{std::ptr::write_volatile(b,0);}}
            std::sync::atomic::compiler_fence(std::sync::atomic::Ordering::SeqCst);
        }
    }
    pub fn set(id:&LogicalId, secret:&[u8])->Result<(),Error>{
        let mut key=target(id);
        let mut staged=Stage(secret.to_vec());
        let mut label:Vec<u16>="LocalProjectManager.Native".encode_utf16().chain(Some(0)).collect();
        let c=CREDENTIALW{
            Type:CRED_TYPE_GENERIC, TargetName:key.as_mut_ptr(),
            CredentialBlobSize:staged.0.len() as u32, CredentialBlob:staged.0.as_mut_ptr(),
            Persist:CRED_PERSIST_LOCAL_MACHINE, UserName:label.as_mut_ptr(), ..Default::default()
        };
        if unsafe{CredWriteW(&c,0)}==0 {Err(last())}else{Ok(())}
    }
    struct Cred(*mut CREDENTIALW);
    impl Drop for Cred {fn drop(&mut self){unsafe{CredFree(self.0.cast());}}}
    pub fn with_secret<T>(id:&LogicalId, f:impl for<'a> FnOnce(&'a[u8])->T)->Result<T,Error>{
        let key=target(id);let mut raw=std::ptr::null_mut();
        if unsafe{CredReadW(key.as_ptr(),CRED_TYPE_GENERIC,0,&mut raw)}==0{return Err(last());}
        if raw.is_null(){return Err(Error::OsFailure);}
        let cred=Cred(raw);
        let c=unsafe{&*cred.0};
        let n=c.CredentialBlobSize as usize;
        if n==0||n>MAX_BLOB||c.CredentialBlob.is_null()||c.Type!=CRED_TYPE_GENERIC{return Err(Error::OsFailure);}
        // The Win32-owned allocation stays live until after callback return or unwind.
        Ok(f(unsafe{std::slice::from_raw_parts(c.CredentialBlob,n)}))
    }
    pub fn remove(id:&LogicalId)->Result<(),Error>{
        let key=target(id);
        if unsafe{CredDeleteW(key.as_ptr(),CRED_TYPE_GENERIC,0)}==0{Err(last())}else{Ok(())}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn target_is_fixed_namespace_and_canonical_ascii(){
        let id=LogicalId::new("opaque_123").unwrap();
        assert_eq!(id.target(),"LocalProjectManager.Native/v1/opaque_123");
        for bad in ["","short","../opaque_123","OtherVault/target","opaque\0foo",
            "ｏpaque_123","opaque 123","Opaque_123","-opaque_123","opaque_123-",r"opaque\123","opaque:123"] {
            assert!(matches!(LogicalId::new(bad),Err(Error::InvalidId)));
        }
        assert!(LogicalId::new(&"a".repeat(64)).is_ok());
        assert!(matches!(LogicalId::new(&"a".repeat(65)),Err(Error::InvalidId)));
    }
    #[test]
    #[cfg(windows)]
    fn compile_and_link_contract_never_calls_api() {
        fn discard(_: &[u8]) {}
        std::hint::black_box(set as fn(&LogicalId,&[u8])->Result<(),Error>);
        std::hint::black_box(remove as fn(&LogicalId)->Result<(),Error>);
        let read:fn(&LogicalId)->Result<(),Error>=|id|with_secret(id,discard as fn(&[u8]));
        std::hint::black_box(read);
        std::hint::black_box(discard as fn(&[u8]));
    }
    #[test]
    #[cfg(not(windows))]
    fn unsupported_does_not_read_or_use_secrets() {
        let id=LogicalId::new("fixture_123").unwrap();
        assert_eq!(set(&id,b"synthetic"),Err(Error::Unsupported));
        assert_eq!(with_secret(&id,|_| panic!("must not call")),Err::<(),_>(Error::Unsupported));
        assert_eq!(remove(&id),Err(Error::Unsupported));
    }
}
