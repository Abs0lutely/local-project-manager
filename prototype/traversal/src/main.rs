use serde::{Deserialize, Serialize};
use serde_json::json;
use std::{
    fs::{self, DirEntry},
    io::{self, BufRead, BufWriter, Write},
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc, Arc,
    },
    thread,
    time::Instant,
};

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
enum Request {
    Read {
        path: String,
        #[serde(default)]
        checkpoint: u64,
    },
    Cancel,
}

#[derive(Default)]
struct Control {
    canceled: AtomicBool,
    enumerated: AtomicU64,
    at_signal: AtomicU64,
}

#[derive(Serialize)]
struct Entry {
    name: String,
    kind: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<i32>,
}

fn classify(entry: &DirEntry) -> io::Result<&'static str> {
    let kind = entry.file_type()?;
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if entry.metadata()?.file_attributes() & 0x400 != 0 {
            return Ok("link");
        }
    }
    Ok(if kind.is_symlink() {
        "link"
    } else if kind.is_dir() {
        "dir"
    } else if kind.is_file() {
        "file"
    } else {
        "other"
    })
}

fn send(out: &mut impl Write, message: &impl Serialize) -> io::Result<()> {
    serde_json::to_writer(&mut *out, message)?;
    out.write_all(b"\n")?;
    out.flush()
}

#[cfg(windows)]
fn probe_clock() -> u64 {
    #[link(name = "kernel32")]
    extern "system" {
        fn QueryPerformanceCounter(value: *mut i64) -> i32;
    }
    let mut ticks = 0;
    assert_ne!(unsafe { QueryPerformanceCounter(&mut ticks) }, 0);
    ticks as u64
}

#[cfg(not(windows))]
fn probe_clock() -> u64 {
    use std::time::{SystemTime, UNIX_EPOCH};
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos() as u64
}

fn observe(path: &str, checkpoint: u64, control: &Control, out: &mut impl Write) -> io::Result<()> {
    let start = Instant::now();
    let mut entries = Vec::new();
    let mut timeline = Vec::new();
    let read = (|| -> io::Result<()> {
        let mut directory = fs::read_dir(path)?;
        while !control.canceled.load(Ordering::Acquire) {
            let Some(entry) = directory.next().transpose()? else {
                break;
            };
            let count = control.enumerated.fetch_add(1, Ordering::Relaxed) + 1;
            if checkpoint != 0 {
                timeline.push(probe_clock());
                if count == checkpoint {
                    send(out, &json!({"checkpoint": count}))?;
                }
            }
            if control.canceled.load(Ordering::Acquire) {
                break;
            }
            let name = entry.file_name().into_string().map_err(|_| {
                io::Error::new(io::ErrorKind::InvalidData, "无法传输未配对的 UTF-16 文件名")
            })?;
            entries.push(match classify(&entry) {
                Ok(kind) => Entry {
                    name,
                    kind,
                    error: None,
                },
                Err(error) => Entry {
                    name,
                    kind: "error",
                    error: error.raw_os_error(),
                },
            });
        }
        Ok(())
    })();
    let nanos = start.elapsed().as_nanos() as u64;
    let canceled = control.canceled.load(Ordering::Acquire);
    let failure = read.err();
    if canceled || failure.is_some() {
        entries.clear();
    }
    let mut response = json!({
        "entries": entries, "canceled": canceled, "native_ns": nanos,
        "enumerated": control.enumerated.load(Ordering::Acquire),
        "at_signal": control.at_signal.load(Ordering::Acquire),
        "fault": failure.as_ref().map(|error| json!({"code": error.raw_os_error(), "message": error.to_string()})),
    });
    if checkpoint != 0 {
        response["timeline"] = json!(timeline);
    }
    send(out, &response)
}

fn main() -> io::Result<()> {
    let control = Arc::new(Control::default());
    let (queue, requests) = mpsc::channel();
    let input = Arc::clone(&control);
    thread::spawn(move || {
        for line in io::stdin().lock().lines().map_while(Result::ok) {
            match serde_json::from_str::<Request>(&line) {
                Ok(Request::Cancel) => {
                    input
                        .at_signal
                        .store(input.enumerated.load(Ordering::Acquire), Ordering::Release);
                    input.canceled.store(true, Ordering::Release);
                }
                Ok(request @ Request::Read { .. }) => {
                    input.enumerated.store(0, Ordering::Release);
                    input.at_signal.store(0, Ordering::Release);
                    input.canceled.store(false, Ordering::Release);
                    if queue.send(request).is_err() {
                        break;
                    }
                }
                Err(error) => {
                    eprintln!("无效的原型请求: {error}");
                    break;
                }
            }
        }
    });
    let mut out = BufWriter::new(io::stdout().lock());
    send(&mut out, &json!({"ready": true}))?;
    for request in requests {
        if let Request::Read { path, checkpoint } = request {
            observe(&path, checkpoint, &control, &mut out)?;
        }
    }
    Ok(())
}
