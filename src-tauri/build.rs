fn main() {
    // Build timestamp — lets the UI show which binary is actually running,
    // so a stale installed copy can never be confused with a fresh build.
    let ts = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    println!("cargo:rustc-env=WG_BUILD_TS={ts}");

    // Embed an application manifest that requests administrator elevation.
    // Firewall rules, service control and policy writes all require it.
    #[cfg(windows)]
    {
        let mut res = tauri_build::WindowsAttributes::new();
        res = res.app_manifest(include_str!("freektweak.manifest"));
        tauri_build::try_build(
            tauri_build::Attributes::new().windows_attributes(res),
        )
        .expect("failed to run tauri-build");
    }
    #[cfg(not(windows))]
    tauri_build::build();
}
