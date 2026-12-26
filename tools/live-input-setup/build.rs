#[cfg(windows)]
#[path = "../version_resource.rs"]
mod version_resource;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=../version_resource.rs");
    #[cfg(windows)]
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        use version_resource::{compile, script, shared_version, Kind};

        let version = shared_version(std::path::Path::new("../../Cargo.toml"));
        let details = script(
            Kind::App,
            "draftr-live-input-setup.exe",
            "Draftr live dictation setup",
            &version,
        );
        let output = std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap());
        let resource = compile(&output, "version", &details);
        println!("cargo:rustc-link-arg-bins={}", resource.display());
    }
}
