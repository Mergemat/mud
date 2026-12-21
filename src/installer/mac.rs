use super::*;

pub(super) struct Identity {
    owner: String,
    profile: Option<String>,
}

impl Identity {
    pub(super) fn load(notarize: bool) -> Result<Self> {
        let owner = setting("MUD_DEVELOPER_ID")?;
        ensure!(
            owner.ends_with(')') && owner.contains(" (") && !owner.starts_with("Developer ID"),
            "Use the common certificate suffix for MUD_DEVELOPER_ID, e.g. My Studio (TEAMID)"
        );
        Ok(Self {
            owner,
            profile: notarize
                .then(|| setting("MUD_NOTARY_PROFILE"))
                .transpose()?,
        })
    }

    fn sign(&self, bundle: &Path, app: bool, root: &Path) -> Result<()> {
        let mut cmd = Command::new("/usr/bin/codesign");
        cmd.args(["--force", "--options", "runtime", "--timestamp", "--sign"])
            .arg(format!("Developer ID Application: {}", self.owner));
        if app {
            let entitlements = root.join("audio-entitlements.plist");
            fs::write(
                &entitlements,
                r#"<plist version="1.0"><dict><key>com.apple.security.device.audio-input</key><true/></dict></plist>"#,
            )?;
            cmd.arg("--entitlements").arg(entitlements);
        }
        run_tool(cmd.arg(bundle))
    }

    fn notarize(profile: &str, pkg: &Path) -> Result<()> {
        let submission = command_output(
            Command::new("/usr/bin/xcrun")
                .args(["notarytool", "submit"])
                .arg(pkg)
                .args([
                    "--keychain-profile",
                    profile,
                    "--wait",
                    "--output-format",
                    "json",
                ]),
        )?;
        let result: Value = serde_json::from_slice(&submission.stdout)?;
        ensure!(
            result["status"] == "Accepted",
            "Apple notarization status {}. Inspect submission {} with xcrun notarytool log",
            result["status"],
            result["id"]
        );
        for action in ["staple", "validate"] {
            run_tool(
                Command::new("/usr/bin/xcrun")
                    .args(["stapler", action])
                    .arg(pkg),
            )?;
        }
        run_tool(
            Command::new("/usr/sbin/spctl")
                .args(["--assess", "--type", "install"])
                .arg(pkg),
        )
    }
}

fn location(ext: &str) -> Result<(&'static str, &'static str)> {
    Ok(match ext {
        "vst3" => ("VST3", "/Library/Audio/Plug-Ins/VST3"),
        "component" => ("Audio Unit", "/Library/Audio/Plug-Ins/Components"),
        "app" => ("Standalone", "/Applications"),
        "clap" => ("CLAP", "/Library/Audio/Plug-Ins/CLAP"),
        _ => bail!("Unsupported Mac installer format {ext}"),
    })
}

pub(super) fn create(
    p: &Product,
    files: &[PathBuf],
    root: &Path,
    output: &Path,
    id: Option<&Identity>,
) -> Result<()> {
    let mut choices = String::new();
    let mut outline = String::new();
    for bundle in files {
        let ext = bundle
            .extension()
            .and_then(|x| x.to_str())
            .context("Missing bundle extension")?;
        let (title, dest) = location(ext)?;
        let payload = root.join(ext);
        fs::create_dir(&payload)?;
        let filename = format!("{}.{ext}", p.name);
        let copy = payload.join(&filename);
        run_tool(Command::new("/usr/bin/ditto").arg(bundle).arg(&copy))?;
        if let Some(id) = id {
            id.sign(&copy, ext == "app", root)?;
        }
        run_tool(
            Command::new("/usr/bin/codesign")
                .args(["--verify", "--deep", "--strict"])
                .arg(&copy),
        )?;
        // Bundle relocation could replace a developer's build in another directory.
        let plist = root.join(format!("{ext}.plist"));
        fs::write(
            &plist,
            format!(
                r#"<plist version="1.0"><array><dict>
<key>RootRelativeBundlePath</key><string>{filename}</string>
<key>BundleIsRelocatable</key><false/>
<key>BundleIsVersionChecked</key><true/>
<key>BundleOverwriteAction</key><string>upgrade</string>
</dict></array></plist>"#
            ),
        )?;
        let key = format!("audio.mud.fx.{}.{}", p.code, ext);
        run_tool(
            Command::new("/usr/bin/pkgbuild")
                .arg("--root")
                .arg(payload)
                .arg("--component-plist")
                .arg(plist)
                .args([
                    "--identifier",
                    &key,
                    "--version",
                    p.version,
                    "--install-location",
                    dest,
                ])
                .arg(root.join(format!("{ext}.pkg"))),
        )?;
        outline.push_str(&format!(r#"<line choice="{ext}"/>"#));
        choices.push_str(&format!(r#"<choice id="{ext}" title="{title}" start_selected="true"><pkg-ref id="{key}"/></choice>
<pkg-ref id="{key}" version="{}">#{ext}.pkg</pkg-ref>"#,p.version));
    }
    let xml = root.join("Distribution.xml");
    fs::write(
        &xml,
        format!(
            r#"<installer-gui-script minSpecVersion="2">
<title>{}</title>
<options customize="allow" require-scripts="false" hostArchitectures="arm64,x86_64"/>
<domains enable_anywhere="false" enable_currentUserHome="false" enable_localSystem="true"/>
<choices-outline>{outline}</choices-outline>{choices}
</installer-gui-script>"#,
            p.name
        ),
    )?;
    let mut cmd = Command::new("/usr/bin/productbuild");
    cmd.arg("--distribution")
        .arg(xml)
        .arg("--package-path")
        .arg(root);
    if let Some(id) = id {
        cmd.args(["--timestamp", "--sign"])
            .arg(format!("Developer ID Installer: {}", id.owner));
    }
    run_tool(cmd.arg(output))?;
    if let Some(id) = id {
        run_tool(
            Command::new("/usr/sbin/pkgutil")
                .arg("--check-signature")
                .arg(output),
        )?;
        if let Some(profile) = &id.profile {
            Identity::notarize(profile, output)?;
        }
    }
    Ok(())
}

#[cfg(target_os = "macos")]
#[test]
fn pkg_choices_install_only_in_the_selected_format_locations() -> Result<()> {
    let work = tempfile::tempdir()?;
    let root = work.path();
    let p = Product {
        name: "Orbit",
        code: "Orb1",
        version: "1.2.3",
        vendor: "My Studio",
    };
    let source = root.join("empty.c");
    fs::write(&source, "int main(void) { return 0; }")?;
    let exe = root.join("Orbit");
    run_tool(Command::new("clang").arg(source).arg("-o").arg(&exe))?;
    let mut files = vec![];
    for ext in ["vst3", "component", "app", "clap"] {
        let bundle = root.join(format!("Orbit.{ext}"));
        let contents = bundle.join("Contents");
        fs::create_dir_all(contents.join("MacOS"))?;
        fs::copy(&exe, contents.join("MacOS/Orbit"))?;
        fs::write(
            contents.join("Info.plist"),
            r#"<plist version="1.0"><dict>
<key>CFBundleExecutable</key><string>Orbit</string>
<key>CFBundleVersion</key><string>1.2.3</string>
<key>CFBundleIdentifier</key><string>audio.mud.fx.Orb1</string>
</dict></plist>"#,
        )?;
        run_tool(
            Command::new("/usr/bin/codesign")
                .args(["--force", "--sign", "-"])
                .arg(&bundle),
        )?;
        files.push(bundle);
    }
    let pkg = root.join("Orbit.pkg");
    create(&p, &files, root, &pkg, None)?;
    let expanded = root.join("expanded");
    run_tool(
        Command::new("/usr/sbin/pkgutil")
            .arg("--expand-full")
            .arg(&pkg)
            .arg(&expanded),
    )?;
    let dist = fs::read_to_string(expanded.join("Distribution"))?;
    for (ext, dir) in [
        ("vst3", "/Library/Audio/Plug-Ins/VST3"),
        ("component", "/Library/Audio/Plug-Ins/Components"),
        ("app", "/Applications"),
        ("clap", "/Library/Audio/Plug-Ins/CLAP"),
    ] {
        assert!(dist.contains(&format!(r#"<line choice="{ext}""#)));
        let component = expanded.join(format!("{ext}.pkg"));
        let info = fs::read_to_string(component.join("PackageInfo"))?;
        assert!(info.contains(&format!(r#"install-location="{dir}""#)));
        assert!(info.contains(r#"relocatable="false""#));
        assert!(info.contains(&format!("audio.mud.fx.Orb1.{ext}")));
        run_tool(
            Command::new("/usr/bin/codesign")
                .args(["--verify", "--strict"])
                .arg(component.join(format!("Payload/Orbit.{ext}"))),
        )?;
    }
    Ok(())
}
