//! Gives the Windows program file the PhoneSpeaketh logo as its icon.

use image::codecs::ico::{IcoEncoder, IcoFrame};
use image::imageops::FilterType;
use std::path::PathBuf;



fn main() {
    println!("cargo:rerun-if-changed=assets/logo.png");
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let logo = image::open("assets/logo.png").expect("assets/logo.png").to_rgba8();
    let frames: Vec<IcoFrame> = [16u32, 24, 32, 48, 64, 128, 256]
        .iter()
        .map(|&s| {
            let img = image::imageops::resize(&logo, s, s, FilterType::Lanczos3);
            IcoFrame::as_png(img.as_raw(), s, s, image::ExtendedColorType::Rgba8).expect("icon frame")
        })
        .collect();
    let ico = out.join("phonespeaketh.ico");
    IcoEncoder::new(std::fs::File::create(&ico).unwrap()).encode_images(&frames).expect("icon");
    let rc = out.join("phonespeaketh.rc");
    let path = ico.display().to_string().replace('\\', "\\\\");
    std::fs::write(&rc, format!("1 ICON \"{path}\"\n")).unwrap();
    // A missing resource compiler only costs the file icon; the window icon still works.
    if let Err(e) = embed_resource::compile(&rc, embed_resource::NONE).manifest_optional() {
        println!("cargo:warning=program icon not embedded: {e}");
    }
}
