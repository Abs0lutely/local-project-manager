//! Configure anonymous jobs; bind only std::process::Child owned by the caller.
use super::ProbeError;
use std::process::Child;

#[derive(Clone,Copy,Debug,Eq,PartialEq)]
pub enum JobPolicy {
    /// Only children this caller expressly assigns are stopped on last job handle close.
    ManagedKillOnClose,
    /// Closing the job handle never requests child termination.
    Detached,
}

#[must_use="the managed Job Object stops its assigned subprocesses when closed"]
pub struct ChildJob {
    policy:JobPolicy,
    #[cfg(windows)]
    handle:isize,
    #[cfg(not(windows))]
    _private:(),
}

impl ChildJob{
    pub fn new(policy:JobPolicy)->Result<Self,ProbeError>{
        #[cfg(windows)] {win::create(policy)}
        #[cfg(not(windows))] {let _=policy;Err(ProbeError::UnsupportedPlatform)}
    }
    pub fn policy(&self)->JobPolicy{self.policy}
    /// Pass the typed Child returned by the caller's own spawn; never open arbitrary PIDs.
    /// Windows can refuse assignment due to an existing enclosing job or lack of rights.
    pub fn assign_child(&self,child:&Child)->Result<(),ProbeError>{
        #[cfg(windows)] {win::assign(self,child)}
        #[cfg(not(windows))] {let _=child;Err(ProbeError::UnsupportedPlatform)}
    }
}

#[cfg(windows)]
mod win{
    use super::*;
    use std::{mem::{size_of,zeroed},os::windows::io::AsRawHandle,ptr::null};
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject,CreateJobObjectW,SetInformationJobObject,JobObjectExtendedLimitInformation,
        JOBOBJECT_EXTENDED_LIMIT_INFORMATION,JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    };
    fn last()->ProbeError{ProbeError::Io(std::io::Error::last_os_error())}
    pub(super) fn create(policy:JobPolicy)->Result<ChildJob,ProbeError>{
        // No name or inheritable security attributes: no other process can select this job.
        let h=unsafe{CreateJobObjectW(null(),null())};
        if h.is_null(){return Err(last());}
        let mut access:JOBOBJECT_EXTENDED_LIMIT_INFORMATION=unsafe{zeroed()};
        if policy==JobPolicy::ManagedKillOnClose {
            access.BasicLimitInformation.LimitFlags=JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        }
        let ok=unsafe{SetInformationJobObject(h,JobObjectExtendedLimitInformation,
            (&access as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32)};
        if ok==0 {
            let err=last();
            unsafe{CloseHandle(h);};
            return Err(err);
        }
        Ok(ChildJob{policy,handle:h as isize})
    }
    pub(super) fn assign(job:&ChildJob,child:&Child)->Result<(),ProbeError>{
        if unsafe{AssignProcessToJobObject(job.handle as _,child.as_raw_handle())}==0{
            Err(last())
        }else{Ok(())}
    }
    impl Drop for ChildJob{fn drop(&mut self){unsafe{CloseHandle(self.handle as _);}}}
}

#[cfg(all(test,not(windows)))]
#[test]
fn jobs_explicitly_unsupported(){
    for policy in [JobPolicy::Detached,JobPolicy::ManagedKillOnClose]{
        assert!(matches!(ChildJob::new(policy),Err(ProbeError::UnsupportedPlatform)));
    }
}

#[cfg(all(test,windows))]
mod tests{
    use super::*;
    use std::{process::{Command,Stdio},thread,time::{Duration,Instant}};
    const FIXTURE:&str="LPM_TEST_SYNTHETIC_JOB_CHILD";

    #[test]
    fn fixture_child_sleep(){
        if std::env::var_os(FIXTURE).is_some(){thread::sleep(Duration::from_secs(15));}
    }
    fn synthetic()->Child{
        Command::new(std::env::current_exe().unwrap())
            .args(["--exact","job::tests::fixture_child_sleep"])
            .env(FIXTURE,"1").stdin(Stdio::null()).stdout(Stdio::null())
            .spawn().unwrap()
    }
    fn verify(policy:JobPolicy,expect_exit:bool){
        let job=ChildJob::new(policy).unwrap();
        let mut own=synthetic();
        let assigned=job.assign_child(&own);
        drop(job);
        let deadline=Instant::now()+if expect_exit{Duration::from_secs(4)}else{Duration::from_millis(350)};
        let mut ended=false;
        while Instant::now()<deadline{
            if own.try_wait().unwrap().is_some(){ended=true;break;}
            thread::sleep(Duration::from_millis(15));
        }
        // Test cleanup only, on this exact Child; the library has no explicit kill API.
        if !ended{let _=own.kill();let _=own.wait();}
        assigned.unwrap();
        assert_eq!(ended,expect_exit);
    }
    #[test]fn managed_close_reaps_own_job_child(){verify(JobPolicy::ManagedKillOnClose,true);}
    #[test]fn detached_close_leaves_own_child_alive(){verify(JobPolicy::Detached,false);}
}
