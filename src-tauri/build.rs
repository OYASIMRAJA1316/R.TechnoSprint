fn main() {
    // Tauri codegen is only needed for the desktop build.
    if std::env::var("CARGO_FEATURE_GUI").is_ok() {
        tauri_build::build()
    }
}
