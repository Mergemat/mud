use super::*;

pub(super) struct Identity {
    thumbprint: String,
    timestamp: String,
}
impl Identity {
    pub(super) fn load() -> Result<Self> {
        let thumbprint = setting("MUD_CERT_SHA1")?;
        let timestamp = setting("MUD_TIMESTAMP_URL")?;
        ensure!(
            thumbprint.len() == 40 && thumbprint.bytes().all(|c| c.is_ascii_hexdigit()),
            "MUD_CERT_SHA1 must be a 40-digit certificate thumbprint"
        );
        // The Inno compiler expands $f in its signing command. Allow only a literal timestamp endpoint.
        ensure!(
            regex::Regex::new(r"^https?://[a-zA-Z0-9][a-zA-Z0-9.:/_-]*$")?.is_match(&timestamp),
            "Expected an HTTP(S) timestamp endpoint"
        );
        Ok(Self {
            thumbprint,
            timestamp,
        })
    }
    fn args(&self) -> [&str; 10] {
        [
            "sign",
            "/sha1",
            &self.thumbprint,
            "/fd",
            "SHA256",
            "/tr",
            &self.timestamp,
            "/td",
            "SHA256",
            "/v",
        ]
    }
    fn verify(path: &Path) -> Result<()> {
        run_tool(
            Command::new("signtool.exe")
                .args(["verify", "/pa", "/tw"])
                .arg(path),
        )
    }
}

fn script(p: &Product, clap: bool, sign: bool) -> String {
    let Product {
        name,
        code,
        version,
        vendor,
    } = p;
    let signing = if sign {
        "SignTool=mud\nSignedUninstaller=yes"
    } else {
        ""
    };
    let mut result = format!(
        r#"[Setup]
AppId=audio.mud.fx.{code}
AppName={name}
AppPublisher={vendor}
AppVersion={version}
DefaultDirName={{autopf}}\{name}
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
PrivilegesRequired=admin
OutputDir=.
OutputBaseFilename=installer
WizardStyle=modern
{signing}
[Types]
Name: "full"; Description: "Full installation"
Name: "custom"; Description: "Custom installation"; Flags: iscustom
[Components]
Name: "vst3"; Description: "VST3"; Types: full
Name: "standalone"; Description: "Standalone"; Types: full
"#
    );
    if clap {
        result.push_str("Name: \"clap\"; Description: \"CLAP\"; Types: full\n");
    }
    result.push_str(&format!(r#"[Files]
Source: "files\{name}.vst3\*"; DestDir: "{{commoncf64}}\VST3\{name}.vst3"; Components: vst3; Flags: recursesubdirs ignoreversion
Source: "files\{name}.exe"; DestDir: "{{app}}"; Components: standalone; Flags: ignoreversion
"#));
    if clap {
        result.push_str(&format!(r#"Source: "files\{name}.clap"; DestDir: "{{commoncf64}}\CLAP"; Components: clap; Flags: ignoreversion
"#));
    }
    result.push_str(&format!(
        r#"[Icons]
Name: "{{commonprograms}}\{name}"; Filename: "{{app}}\{name}.exe"; Components: standalone
"#
    ));
    result
}

pub(super) fn create(
    p: &Product,
    files: &[PathBuf],
    root: &Path,
    output: &Path,
    id: Option<&Identity>,
) -> Result<()> {
    let mut clap = false;
    for src in files {
        let dest = root
            .join("files")
            .join(src.file_name().context("Missing file name")?);
        copy(src, &dest)?;
        let binary = match src.extension().and_then(|s| s.to_str()) {
            Some("vst3") => dest.join(format!("Contents/x86_64-win/{}.vst3", p.name)),
            Some("exe") => dest,
            Some("clap") => {
                clap = true;
                dest
            }
            _ => bail!("Unsupported Windows product {}", src.display()),
        };
        ensure!(binary.is_file(), "Missing binary {}", binary.display());
        if let Some(id) = id {
            run_tool(Command::new("signtool.exe").args(id.args()).arg(&binary))?;
            Identity::verify(&binary)?;
        }
    }
    let iss = root.join("package.iss");
    fs::write(&iss, script(p, clap, id.is_some()))?;
    let mut cmd = Command::new("ISCC.exe");
    if let Some(id) = id {
        cmd.arg(format!("/Smud=signtool.exe {} $f", id.args().join(" ")));
    }
    run_tool(cmd.arg(iss)).context("Install Inno Setup 6.3+ and put ISCC.exe on PATH")?;
    if id.is_some() {
        Identity::verify(output)?;
    }
    Ok(())
}

#[test]
fn inno_setup_keeps_plugin_formats_separate_and_signs_uninstall() {
    let p = Product {
        name: "Orbit",
        code: "Orb1",
        version: "1.2.3",
        vendor: "My Studio",
    };
    let base = script(&p, false, false);
    assert!(base.contains("AppId=audio.mud.fx.Orb1"));
    assert!(base.contains("AppVersion=1.2.3"));
    assert!(base.contains(r"{commoncf64}\VST3\Orbit.vst3"));
    assert!(!base.contains("SignTool=") && !base.contains(".clap"));
    let signed = script(&p, true, true);
    assert!(signed.contains("SignTool=mud\nSignedUninstaller=yes"));
    assert!(signed.contains(r"{commoncf64}\CLAP"));
}

#[cfg(windows)]
#[test]
#[ignore = "requires Inno Setup, exercised on the Windows release runner"]
fn compile_setup() -> Result<()> {
    let work = tempfile::tempdir()?;
    let root = work.path();
    let p = Product {
        name: "Orbit",
        code: "Orb1",
        version: "1.2.3",
        vendor: "My Studio",
    };
    let vst = root.join("Orbit.vst3");
    let exe = root.join("Orbit.exe");
    let clap = root.join("Orbit.clap");
    let binaries = vst.join("Contents/x86_64-win");
    fs::create_dir_all(&binaries)?;
    // Small fixtures exercise the actual staging and ISCC commands without installing.
    for path in [binaries.join("Orbit.vst3"), exe.clone(), clap.clone()] {
        fs::write(path, b"installer fixture")?;
    }
    let output = root.join("installer.exe");
    create(&p, &[vst, exe, clap], root, &output, None)?;
    assert!(fs::read(output)?.starts_with(b"MZ"));
    Ok(())
}
