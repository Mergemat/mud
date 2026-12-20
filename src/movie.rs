//! Encode isolated rehearsal frames without capturing the user's desktop.
use crate::{audio, product, sdk};
use anyhow::{Context, Result};
use std::{fs, path::Path, process::Command};

pub fn encode(capture: &Path, path: &Path) -> Result<()> {
    let parent = audio::parent_dir(path);
    fs::create_dir_all(parent)?;
    let temp = tempfile::tempdir_in(parent)?;
    let helper = sdk::Resources::stage(sdk::MOVIE)?;
    let dest = temp.path().join("render.mov");
    product::command_output(
        Command::new(helper.file("scripts/apple-helper.sh"))
            .env("MUD_TOOLS_DIR", sdk::toolchain()?)
            .arg("movie")
            .arg(capture.canonicalize()?)
            .arg(&dest),
    )
    .context("encoding movie, raw frames retained")?;
    fs::hard_link(dest, path).context("publishing movie without overwriting an existing file")?;
    Ok(())
}

#[cfg(all(test, target_os = "macos"))]
#[test]
fn odd_size_movie_requires_complete_frames_and_audio() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let dir = temp.path();
    fs::write(
        dir.join("manifest.json"),
        r#"{"width":161,"height":91,"frames":2,"fps":10,"duration":0.18}"#,
    )?;
    let output = dir.join("with audio.mov");
    let mut pixels = vec![0; 161 * 91 * 3];
    for i in 0..2 {
        let file = fs::File::create(dir.join(format!("{i:06}.png")))?;
        let mut encoder = png::Encoder::new(file, 161, 91);
        encoder.set_color(png::ColorType::Rgb);
        pixels.fill(i * 180);
        encoder.write_header()?.write_image_data(&pixels)?;
    }
    assert!(encode(dir, &output).is_err());
    assert!(!output.exists());
    audio::Audio {
        left: vec![0.0; 8640],
        right: vec![0.0; 8640],
        rate: 48000,
    }
    .write(&dir.join("audio.wav"))?;
    encode(dir, &output)?;
    let movie = fs::read(&output)?;
    for tag in [b"ftyp", b"vide", b"soun", b"avc1"] {
        assert!(movie.windows(4).any(|w| w == tag));
    }
    fs::remove_file(dir.join("000001.png"))?;
    assert!(encode(dir, &dir.join("incomplete.mov")).is_err());
    assert!(!dir.join("incomplete.mov").exists());
    Ok(())
}
