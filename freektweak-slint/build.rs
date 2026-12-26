fn main() {
    let ts = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    println!("cargo:rustc-env=WG_BUILD_TS={ts}");

    slint_build::compile("ui/app.slint").expect("Slint build failed");

    // Dev-only visual tests can skip the requireAdministrator manifest, so the
    // binary starts from a non-elevated shell (FT_DEV_NO_MANIFEST=1).
    #[cfg(windows)]
    if std::env::var("FT_DEV_NO_MANIFEST").is_err() {
        embed_resource::compile("app.rc", embed_resource::NONE)
            .manifest_required()
            .expect("failed to embed the Windows application manifest");
    }
    println!("cargo:rerun-if-env-changed=FT_DEV_NO_MANIFEST");
}
