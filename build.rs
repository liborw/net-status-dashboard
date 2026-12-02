fn main() {
    println!("cargo:rerun-if-changed=styles.css");
    println!("cargo:rerun-if-changed=src");
    println!("cargo:rerun-if-env-changed=TAILWIND_CLI");
    let mut config = topcoat::tailwind::BuildConfig::new().input("styles.css");
    if let Some(executable) = std::env::var_os("TAILWIND_CLI") {
        config = config.executable(executable);
    }
    config.render().expect("compile the dashboard stylesheet");
}
