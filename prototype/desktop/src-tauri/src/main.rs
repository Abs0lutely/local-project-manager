#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::{
    env,
    io::{self, BufRead, BufReader, Write},
    mem::size_of,
    os::windows::{
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
        process::CommandExt,
    },
    path::{Path, PathBuf},
    process::{Child, ChildStdin, ChildStdout, Command, Stdio},
    ptr,
    sync::{Arc, Mutex},
    thread,
    time::{Duration, Instant},
};

use serde_json::Value;
use tauri::{Manager, RunEvent, State, WebviewWindowBuilder, WindowEvent};
use windows_sys::Win32::System::{
    JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation,
        SetInformationJobObject, TerminateJobObject, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
        JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    },
    Threading::{GetCurrentProcess, CREATE_NO_WINDOW},
};

struct Core {
    job: OwnedHandle,
    pipes: Mutex<Pipes>,
}

struct Pipes {
    child: Child,
    input: Option<ChildStdin>,
    output: BufReader<ChildStdout>,
}

impl Core {
    fn start(session: &Path) -> io::Result<Self> {
        let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
        let python = env::var_os("LPM_D06_PYTHON")
            .map(PathBuf::from)
            .unwrap_or_else(|| repo.join(".venv/Scripts/python.exe"));
        let job = create_job()?;
        let mut child = Command::new(python)
            .arg("-u")
            .arg(repo.join("prototype/desktop/core.py"))
            .arg(session)
            .current_dir(&repo)
            .env("PYTHONPATH", &repo)
            .env("PYTHONUTF8", "1")
            .env("PYTHONDONTWRITEBYTECODE", "1")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()?;
        // The bridge waits for its first request before opening the fixture.
        if unsafe { AssignProcessToJobObject(job.as_raw_handle(), child.as_raw_handle()) } == 0 {
            let error = io::Error::last_os_error();
            let _ = child.kill();
            let _ = child.wait();
            return Err(error);
        }
        let pipes = Pipes {
            input: child.stdin.take(),
            output: BufReader::new(child.stdout.take().expect("piped stdout")),
            child,
        };
        Ok(Self {
            job,
            pipes: Mutex::new(pipes),
        })
    }

    fn request(&self, request: Value) -> Result<Value, String> {
        let mut pipes = self.pipes.lock().map_err(|error| error.to_string())?;
        let mut record = serde_json::to_vec(&request).map_err(|error| error.to_string())?;
        record.push(b'\n');
        pipes
            .input
            .as_mut()
            .ok_or("Python 核心正在退出。")?
            .write_all(&record)
            .map_err(|error| error.to_string())?;
        let mut response = String::new();
        if pipes
            .output
            .read_line(&mut response)
            .map_err(|error| error.to_string())?
            == 0
        {
            return Err("Python 核心已退出。".into());
        }
        let value: Value = serde_json::from_str(&response).map_err(|error| error.to_string())?;
        if let Some(message) = value["error"].as_str() {
            return Err(message.into());
        }
        Ok(value["value"].clone())
    }

    fn stop(&self) {
        if let Ok(mut pipes) = self.pipes.try_lock() {
            drop(pipes.input.take());
            let deadline = Instant::now() + Duration::from_millis(650);
            while let Ok(None) = pipes.child.try_wait() {
                if Instant::now() >= deadline {
                    break;
                }
                thread::sleep(Duration::from_millis(20));
            }
        }
        unsafe { TerminateJobObject(self.job.as_raw_handle(), 0) };
    }
}

fn create_job() -> io::Result<OwnedHandle> {
    let handle = unsafe { CreateJobObjectW(ptr::null(), ptr::null()) };
    if handle.is_null() {
        return Err(io::Error::last_os_error());
    }
    // A non-inheritable Job handle makes Windows reclaim the tree on parent exit.
    let job = unsafe { OwnedHandle::from_raw_handle(handle) };
    let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
    limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
    let ok = unsafe {
        SetInformationJobObject(
            job.as_raw_handle(),
            JobObjectExtendedLimitInformation,
            ptr::from_ref(&limits).cast(),
            size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
        )
    };
    if ok == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(job)
}

fn own_window_tree() -> io::Result<OwnedHandle> {
    let job = create_job()?;
    // The fixture window never starts user projects. Its private WebView may
    // outlive the window briefly, so the OS also owns its final cleanup.
    if unsafe { AssignProcessToJobObject(job.as_raw_handle(), GetCurrentProcess()) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(job)
}

#[tauri::command]
async fn core_request(request: Value, core: State<'_, Arc<Core>>) -> Result<Value, String> {
    let core = Arc::clone(core.inner());
    tauri::async_runtime::spawn_blocking(move || core.request(request))
        .await
        .map_err(|error| error.to_string())?
}

fn main() {
    let session = env::args_os()
        .nth(1)
        .map(PathBuf::from)
        .expect("请使用 run.ps1 创建隔离样本");
    if !session.is_absolute() || !session.join(".d06-fixture").is_file() {
        eprintln!("请传入由 D06 创建的隔离样本目录。");
        std::process::exit(2);
    }
    let _window_job = own_window_tree().expect("不能为原型创建独立的 Windows 进程组");
    let app = tauri::Builder::default()
        .setup(move |app| {
            app.manage(Arc::new(Core::start(&session)?));
            let window = &app.config().app.windows[0];
            WebviewWindowBuilder::from_config(app.handle(), window)?
                .data_directory(session.join("webview"))
                .build()?;
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![core_request])
        .on_window_event(|window, event| {
            if matches!(event, WindowEvent::CloseRequested { .. }) {
                window.state::<Arc<Core>>().stop();
            }
        })
        .build(tauri::generate_context!())
        .expect("不能启动原型，请确认本机有 WebView2 Runtime");
    app.run(|app, event| {
        if matches!(event, RunEvent::Exit) {
            if let Some(core) = app.try_state::<Arc<Core>>() {
                core.stop();
            }
        }
    });
}
