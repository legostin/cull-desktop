fn main() {
    println!("cargo:rerun-if-changed=../locales");
    tauri_build::build()
}
