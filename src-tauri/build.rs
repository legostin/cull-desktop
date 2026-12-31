fn main() {
    println!("cargo:rerun-if-changed=../locales");
    println!("cargo:rerun-if-changed=tauri.conf.json");
    let conf = std::fs::read_to_string("tauri.conf.json").expect("tauri.conf.json");
    let v = conf.split("\"version\": \"").nth(1).and_then(|s| s.split('"').next()).expect("версия");
    println!("cargo:rustc-env=CULL_VERSION={v}");
    tauri_build::build()
}
