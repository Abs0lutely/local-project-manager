#![windows_subsystem = "windows"]

use std::fs;
use std::io::{self, BufRead, Write};
use std::path::{Path, PathBuf};
use tauri::{
    DragDropEvent, Manager, PhysicalPosition, PhysicalSize, WebviewUrl, WebviewWindow,
    WebviewWindowBuilder, WindowEvent,
};

fn save_placement(window: &WebviewWindow, file: &Path) {
    if window.is_minimized().unwrap_or(true) || window.is_maximized().unwrap_or(true) {
        return;
    }
    if let (Ok(position), Ok(size)) = (window.outer_position(), window.inner_size()) {
        let _ = fs::write(
            file,
            format!(
                "{} {} {} {}\n",
                position.x, position.y, size.width, size.height
            ),
        );
    }
}

fn restore_placement(window: &WebviewWindow, file: &Path) {
    let Ok(contents) = fs::read_to_string(file) else {
        return;
    };
    let Ok(parts) = contents
        .split_whitespace()
        .map(str::parse::<i32>)
        .collect::<Result<Vec<_>, _>>()
    else {
        return;
    };
    let [x, y, width, height] = parts.as_slice() else {
        return;
    };
    let Ok(monitors) = window.available_monitors() else {
        return;
    };
    if let Some(monitor) = monitors.iter().find(|monitor| {
        let area = monitor.work_area();
        let left = i64::from(area.position.x);
        let top = i64::from(area.position.y);
        let right = left + i64::from(area.size.width);
        let bottom = top + i64::from(area.size.height);
        (left..right.saturating_sub(80)).contains(&i64::from(*x))
            && (top..bottom.saturating_sub(32)).contains(&i64::from(*y))
    }) {
        let area = monitor.work_area();
        let width = (*width).max(560) as u32;
        let height = (*height).max(440) as u32;
        let _ = window.set_size(PhysicalSize::new(
            width.min(area.size.width),
            height.min(area.size.height),
        ));
        let _ = window.set_position(PhysicalPosition::new(*x, *y));
    }
}

fn main() {
    // Keep the session URL out of command lines. EOF means the core exited.
    let mut line = String::new();
    if io::stdin().read_line(&mut line).unwrap_or(0) == 0 {
        return;
    }
    let Ok(url) = line.trim().parse::<tauri::Url>() else {
        return;
    };
    if url.scheme() != "http" || url.host_str() != Some("127.0.0.1") || url.port().is_none() {
        return;
    }
    line.clear();
    if io::stdin().read_line(&mut line).unwrap_or(0) == 0 {
        return;
    }
    let placement = PathBuf::from(line.trim_end_matches(['\r', '\n']));
    let close_placement = placement.clone();
    let origin = url.origin();
    tauri::Builder::default()
        .setup(move |app| {
            let window = WebviewWindowBuilder::new(app, "main", WebviewUrl::External(url))
                .title("盘点")
                .inner_size(1240., 800.)
                .min_inner_size(560., 440.)
                .visible(false)
                .on_navigation(move |target| target.origin() == origin)
                .build()?;
            restore_placement(&window, &placement);
            window.show()?;
            let handle = app.handle().clone();
            std::thread::spawn(move || {
                let _ = io::stdin().lock().lines().next();
                if let Some(window) = handle.get_webview_window("main") {
                    save_placement(&window, &placement);
                }
                handle.exit(0);
            });
            Ok(())
        })
        .on_window_event(move |window, event| match event {
            WindowEvent::CloseRequested { .. } => {
                if let Some(window) = window.get_webview_window("main") {
                    save_placement(&window, &close_placement);
                }
            }
            WindowEvent::Destroyed => {
                let _ = io::stdout().write_all(b"closed\n");
            }
            WindowEvent::DragDrop(DragDropEvent::Drop { paths, .. }) => {
                if let (Some(view), Ok(paths)) = (
                    window.get_webview_window("main"),
                    serde_json::to_string(paths),
                ) {
                    let _ = view.eval(format!(
                        "window.dispatchEvent(new CustomEvent('lpm-drop', {{detail: {paths}}}))"
                    ));
                }
            }
            _ => {}
        })
        .run(tauri::generate_context!())
        .expect("无法启动盘点窗口");
}
