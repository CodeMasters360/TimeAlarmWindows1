fn main() {
    println!("cargo:rerun-if-changed=resources");
    println!("cargo:rerun-if-changed=ui");
    println!("cargo:rerun-if-env-changed=ALARM_APP_SKIP_RESOURCES");
    let target_os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    if target_os != "windows" {
        return;
    }
    let config = slint_build::CompilerConfiguration::new().with_style("fluent".to_string());
    slint_build::compile_with_config("ui/app.slint", config).expect("slint compile failed");
    if std::env::var_os("ALARM_APP_SKIP_RESOURCES").is_none() {
        embed_resource::compile("resources/app.rc", embed_resource::NONE);
    }
}
