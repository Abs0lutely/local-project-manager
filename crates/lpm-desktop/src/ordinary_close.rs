//! Native window-close handshake for the ordinary scanner. This does not
//! own scan execution: the existing simple_inventory batch and its stop token
//! retain that responsibility.
use std::sync::{Arc,Mutex};

#[derive(Debug,Default)]
struct State { listener_ready:bool, pending:bool, permitted:bool, workers:usize }

#[derive(Debug,Default)]
pub struct OrdinaryClose { state:Mutex<State> }
#[derive(Debug,PartialEq,Eq)]
pub enum CloseRequest { Allow, Notify, Hold }

pub struct ScanWorker(Arc<OrdinaryClose>);
impl Drop for ScanWorker{
    fn drop(&mut self){if let Ok(mut state)=self.0.state.lock(){state.workers=state.workers.saturating_sub(1);}}
}

impl OrdinaryClose{
    pub fn listener_ready(&self)->Result<(),&'static str>{
        let mut state=self.state.lock().map_err(|_|"关窗状态不可用。")?;
        if state.permitted{return Err("窗口已在关闭。")}
        state.listener_ready=true;Ok(())
    }
    /// Count the lifetime of dispatched workers, including the interval
    /// before a begin has produced its batch ID. Dropped by the blocking task,
    /// not by a potentially disconnected renderer future.
    pub fn worker(self:&Arc<Self>)->Result<ScanWorker,&'static str>{
        let mut state=self.state.lock().map_err(|_|"关窗状态不可用。")?;
        if state.permitted{return Err("窗口已在关闭，不再开启盘点。")}
        state.workers=state.workers.checked_add(1).ok_or("本机任务数量异常。")?;
        Ok(ScanWorker(Arc::clone(self)))
    }
    pub fn request(&self,active_batch:impl FnOnce()->bool)->CloseRequest{
        let Ok(mut state)=self.state.lock()else{return CloseRequest::Hold};
        if state.permitted{return CloseRequest::Allow}
        if !state.listener_ready{
            // Initial native window can close normally before the UI is
            // initialized, but never while a native batch/worker is present.
            if state.workers==0&&!active_batch(){state.permitted=true;return CloseRequest::Allow}
            return CloseRequest::Hold
        }
        if state.pending{return CloseRequest::Hold}
        state.pending=true;CloseRequest::Notify
    }
    pub fn continue_window(&self)->Result<(),&'static str>{
        let mut state=self.state.lock().map_err(|_|"关窗状态不可用。")?;
        if state.permitted{return Err("窗口已在关闭。")}
        state.pending=false;Ok(())
    }
    /// A fresh permission check is required even when the renderer claims it
    /// has finished. No scan worker can begin after this linearization point.
    pub fn approve_exit(&self,active_batch:impl FnOnce()->bool)->Result<(),&'static str>{
        let mut state=self.state.lock().map_err(|_|"关窗状态不可用。")?;
        if state.permitted{return Err("窗口已在关闭。")}
        if !state.pending{return Err("没有待处理的关闭请求。")}
        if state.workers!=0||active_batch(){return Err("本机盘点或收尾尚未结束，窗口没有关闭。请等待后重试。")}
        state.permitted=true;Ok(())
    }
    /// Only an explicit second exit choice after an uncertain receipt may
    /// retire an orphaned batch with no dispatched native worker. Holding
    /// this lock prevents any subsequent worker from entering during recovery.
    pub fn approve_recovery_exit(&self,retire_idle_batch:impl FnOnce()->Result<(),&'static str>)->Result<(),&'static str>{
        let mut state=self.state.lock().map_err(|_|"关窗状态不可用。")?;
        if state.permitted||!state.pending{return Err("没有待处理的关闭请求。")}
        if state.workers!=0{return Err("本机盘点仍在进行，窗口没有关闭。请等待后重试。")}
        retire_idle_batch()?;
        state.permitted=true;Ok(())
    }
    pub fn close_failed(&self){if let Ok(mut state)=self.state.lock(){state.permitted=false;state.pending=true;}}
}

#[cfg(test)]
mod tests{
    use super::*;
    #[test]
    fn idle_startup_close_allowed_and_late_worker_cannot_start(){
        let gate=Arc::new(OrdinaryClose::default());
        assert_eq!(gate.request(||false),CloseRequest::Allow);
        assert!(gate.worker().is_err());
        assert_eq!(gate.request(||false),CloseRequest::Allow);
    }
    #[test]
    fn beginning_worker_and_not_yet_returned_batch_prevent_exit(){
        let gate=Arc::new(OrdinaryClose::default());gate.listener_ready().unwrap();
        let start=gate.worker().unwrap();
        assert_eq!(gate.request(||false),CloseRequest::Notify);
        assert_eq!(gate.request(||false),CloseRequest::Hold);
        assert!(gate.approve_exit(||false).is_err());
        drop(start);
        assert!(gate.approve_exit(||true).is_err());
        assert!(gate.worker().is_ok());
        gate.continue_window().unwrap();
        assert_eq!(gate.request(||false),CloseRequest::Notify);
        gate.approve_exit(||false).unwrap();
        assert!(gate.worker().is_err());
        assert_eq!(gate.request(||false),CloseRequest::Allow);
    }
    #[test]
    fn natural_completion_while_dialog_open_and_retry_after_failure(){
        let gate=Arc::new(OrdinaryClose::default());gate.listener_ready().unwrap();
        let ongoing=gate.worker().unwrap();assert_eq!(gate.request(||false),CloseRequest::Notify);
        assert!(gate.approve_exit(||true).is_err());
        drop(ongoing);assert!(gate.approve_exit(||true).is_err());
        gate.continue_window().unwrap();
        assert_eq!(gate.request(||false),CloseRequest::Notify);
        gate.approve_exit(||false).unwrap();
        gate.close_failed();
        assert!(gate.worker().is_ok());
        assert_eq!(gate.request(||false),CloseRequest::Hold);
        // The same visible error dialog can explicitly retry safe exit,
        // without requiring the user to press X again.
        gate.approve_recovery_exit(||Ok(())).unwrap();
    }
    #[test]
    fn explicit_recovery_cannot_retire_live_worker_but_can_confirm_idle_orphan(){
        let gate=Arc::new(OrdinaryClose::default());gate.listener_ready().unwrap();
        let worker=gate.worker().unwrap();assert_eq!(gate.request(||false),CloseRequest::Notify);
        assert!(gate.approve_recovery_exit(||panic!("live worker must not be retired")).is_err());
        drop(worker);
        assert!(gate.approve_recovery_exit(||Err("still not idle")).is_err());
        assert!(gate.approve_recovery_exit(||Ok(())).is_ok());
        assert!(gate.worker().is_err());
    }
    #[test]
    fn no_listener_does_not_bypass_active_native_batch(){
        let gate=Arc::new(OrdinaryClose::default());
        let worker=gate.worker().unwrap();assert_eq!(gate.request(||false),CloseRequest::Hold);
        drop(worker);assert_eq!(gate.request(||true),CloseRequest::Hold);
        gate.listener_ready().unwrap();assert_eq!(gate.request(||true),CloseRequest::Notify);
        assert!(gate.approve_exit(||true).is_err());
    }
}
