//! Opt-in qualification host; separate from the production desktop binary.
use lpm_desktop::qualification_projects::QualificationProjects;
use lpm_desktop::volume_preview_host::{
    is_preview_location, launch_paths, PREVIEW_PAGE, PREVIEW_WINDOW,
};
use serde_json::{json, Value};
use std::sync::Arc;
use tauri::{webview::NewWindowResponse, WebviewUrl, WebviewWindowBuilder};

#[tauri::command]
async fn rpc(
    request: Value,
    session: tauri::State<'_, Arc<QualificationProjects>>,
) -> Result<Value, String> {
    // Only the opt-in host session, never DesktopContext.
    let session = Arc::clone(session.inner());
    let id = request.get("id").cloned().unwrap_or(Value::Null);
    Ok(
        match tauri::async_runtime::spawn_blocking(move || session.dispatch(request)).await {
            Ok(reply) => reply,
            Err(_) => json!({
                "jsonrpc":"2.0","id":id,
                "error":{"code":-32603,"message":"本机预览任务异常终止。","data":{"internal_code":"ERR_INTERNAL"}}
            }),
        },
    )
}

fn main() {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    // Validate before even constructing Tauri. Never use a default profile
    // directory, LPM_DATA_DIR, or implicit catalogue creation or migration.
    let (profile,data) = match launch_paths(&args) {
        Ok(paths) => paths,
        Err(message) => {
            eprintln!("{message}");
            std::process::exit(2);
        }
    };
    let saving = data.is_some();
    let session = match data {
        None => QualificationProjects::default(),
        Some(path) => match lpm_core::QualificationCatalog::open(&path) {
            Ok(catalog) => QualificationProjects::with_catalog(catalog),
            Err(error) => { eprintln!("{}", error.message); std::process::exit(2); }
        },
    };
    let result = tauri::Builder::default()
        .manage(Arc::new(session))
        .setup(move |app| {
            WebviewWindowBuilder::new(app, PREVIEW_WINDOW, WebviewUrl::App(PREVIEW_PAGE.into()))
                .title(if saving {"盘点 · 本机盘符暂定库资格预览"} else {"盘点 · 本机盘符只读资格预览"})
                .inner_size(850.0, 720.0)
                .data_directory(profile.clone())
                .on_navigation(|url| {
                    is_preview_location(url.scheme(), url.host_str(), url.path())
                        && url.port().is_none()
                        && url.username().is_empty()
                        && url.password().is_none()
                        && url.query().is_none()
                        && url.fragment().is_none()
                })
                .on_new_window(|_, _| NewWindowResponse::Deny)
                .build()?;
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![rpc])
        .run(tauri::generate_context!(
            "volume-preview-host/tauri.conf.json"
        ));
    if result.is_err() {
        eprintln!("独立盘符预览窗口未启动。");
        std::process::exit(1);
    }
}
