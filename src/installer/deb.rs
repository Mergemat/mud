use super::*;

pub(super) fn create(p: &Product, files: &[PathBuf], root: &Path, output: &Path) -> Result<()> {
    let tree = root.join("deb");
    fs::create_dir_all(tree.join("DEBIAN"))?;
    for src in files {
        let dir = match src.extension().and_then(|s| s.to_str()) {
            Some("vst3") => "usr/lib/vst3",
            Some("clap") => "usr/lib/clap",
            None => "usr/bin",
            _ => bail!("Unsupported Linux product {}", src.display()),
        };
        copy(
            src,
            &tree
                .join(dir)
                .join(src.file_name().context("Missing file name")?),
        )?;
    }
    let arch = if cfg!(target_arch = "aarch64") {
        "arm64"
    } else {
        "amd64"
    };
    let name = p.name.to_ascii_lowercase().replace('_', "-");
    let control = format!(
        "Package: mud-{name}-{}
Version: {}
Architecture: {arch}
Section: sound
Priority: optional
Maintainer: {}
Depends: libasound2, libatomic1, libc6, libgcc-s1, libfontconfig1, libfreetype6, libx11-6, libxext6, libxinerama1, libxrandr2, libxcursor1, libstdc++6, libvulkan1
Description: {} audio plugin and standalone application
",
        p.code.to_ascii_lowercase(), p.version, p.vendor, p.name,
    );
    fs::write(tree.join("DEBIAN/control"), control)?;
    run_tool(
        Command::new("dpkg-deb")
            .args(["--root-owner-group", "--build"])
            .arg(tree)
            .arg(output),
    )?;
    run_tool(Command::new("dpkg-deb").arg("--info").arg(output))
}
