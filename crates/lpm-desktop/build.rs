fn main() {
    #[cfg(feature = "desktop")]
    tauri_build::build();
    #[cfg(all(not(feature = "desktop"), feature = "volume-preview-host"))]
    tauri_build::try_build(tauri_build::Attributes::new().config_path("volume-preview-host/tauri.conf.json"))
        .expect("failed to build the isolated volume preview host");
}
