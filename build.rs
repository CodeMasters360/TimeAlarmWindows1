fn main() {
    println!("cargo:rerun-if-changed=resources");
    println!("cargo:rerun-if-env-changed=ALARM_APP_SKIP_RESOURCES");
    let target_os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    if target_os == "windows" && std::env::var_os("ALARM_APP_SKIP_RESOURCES").is_none() {
        embed_resource::compile("resources/app.rc", embed_resource::NONE);
    }
}
