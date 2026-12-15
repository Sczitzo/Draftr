use image::imageops::FilterType;
use image::{codecs::png::PngEncoder, ImageEncoder};
use std::{
    env, fs,
    fs::File,
    path::{Path, PathBuf},
};

fn main() {
    println!("cargo:rerun-if-changed=assets/draftr-icon.png");
    println!("cargo:rerun-if-changed=assets/draftr-icon-small.png");
    let hero_src = image::open("assets/draftr-icon.png")
        .expect("open assets/draftr-icon.png")
        .to_rgba8();
    #[cfg(windows)]
    let small_src = image::open("assets/draftr-icon-small.png")
        .expect("open assets/draftr-icon-small.png")
        .to_rgba8();
    let output = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        stage_live_input_payload(&output);
    }
    let logo_rgba = image::imageops::resize(&hero_src, 128, 128, FilterType::Triangle);
    let logo = File::create(output.join("draftr.png")).expect("create dashboard logo");
    PngEncoder::new(logo)
        .write_image(
            logo_rgba.as_raw(),
            128,
            128,
            image::ExtendedColorType::Rgba8,
        )
        .expect("encode dashboard logo");

    #[cfg(windows)]
    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        embed_windows_icon(&hero_src, &small_src, &output);
    }
}

fn stage_live_input_payload(output: &Path) {
    const ENV: &str = "DRAFTR_LIVE_INPUT_PAYLOAD_DIR";
    println!("cargo:rerun-if-env-changed={ENV}");
    let payload_dir = env::var_os(ENV).map(PathBuf::from);
    if let Some(directory) = &payload_dir {
        assert!(directory.is_absolute(), "{ENV} must be an absolute path");
    }
    for name in [
        "draftr-live-input-setup.exe",
        "draftr_live_input_service.dll",
    ] {
        let destination = output.join(name);
        if let Some(directory) = &payload_dir {
            let source = directory.join(name);
            println!("cargo:rerun-if-changed={}", source.display());
            let bytes = fs::read(&source).unwrap_or_else(|error| {
                panic!("read live input payload {}: {error}", source.display())
            });
            assert!(
                bytes.starts_with(b"MZ"),
                "invalid Windows payload: {}",
                source.display()
            );
            fs::write(destination, bytes)
                .expect("stage live input payload for the signed executable");
        } else {
            // Unpackaged development builds use adjacent test binaries if supplied.
            fs::write(destination, []).expect("clear optional live input payload");
        }
    }
}

#[cfg(windows)]
fn embed_windows_icon(
    hero_src: &image::RgbaImage,
    small_src: &image::RgbaImage,
    output: &std::path::Path,
) {
    use image::codecs::ico::{IcoEncoder, IcoFrame};
    use std::{fs, process::Command};

    let frames = [16, 24, 32, 48, 64, 128, 256].map(|size| {
        let src = if size <= 32 { small_src } else { hero_src };
        let resized = image::imageops::resize(src, size, size, FilterType::Triangle);
        IcoFrame::as_png(
            resized.as_raw(),
            size,
            size,
            image::ExtendedColorType::Rgba8,
        )
        .expect("encode Windows icon frame")
    });
    let icon = File::create(output.join("draftr.ico")).expect("create Windows icon");
    IcoEncoder::new(icon)
        .encode_images(&frames)
        .expect("write Windows icon");
    fs::write(
        output.join("draftr.rc"),
        "1 ICON \"draftr.ico\"\n",
    )
    .expect("write Windows icon resource script");

    let sdk = find_msvc_tools::find_windows_sdk(env::consts::ARCH);
    let rc = sdk
        .as_ref()
        .and_then(|sdk| {
            sdk.path()
                .map(|bin| bin.join("rc.exe"))
                .find(|path| path.is_file())
        })
        .unwrap_or_else(|| PathBuf::from("rc.exe"));
    let status = Command::new(rc)
        .current_dir(output)
        .args(["/nologo", "/fo", "draftr.res", "draftr.rc"])
        .status()
        .expect("run the Windows SDK resource compiler (rc.exe)");
    assert!(
        status.success(),
        "could not compile the Windows icon resource"
    );
    println!(
        "cargo:rustc-link-arg-bin=draftr={}",
        output.join("draftr.res").display()
    );
}
