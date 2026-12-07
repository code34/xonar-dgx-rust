use std::{
    env, fs,
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{SystemTime, UNIX_EPOCH},
};

const ID: &str = "PCI\\VEN_13F6&DEV_8788&SUBSYS_85211043";
const ROOT: &str = "XonarDgxRust\\Recovery";
const COMPONENT_ID: &str = "SWC\\VEN_CODE34&CID_DGXAPO";
// Release gate: hardware and rollback validation have not passed.
const INSTALL_ENABLED: bool = false;
// A lab executable is built against the thumbprint of its own ephemeral
// signing certificate. A normal build cannot enter the lab install route.
const LAB_CERT: Option<&str> = option_env!("DGX_LAB_CERT_THUMBPRINT");

const WINRE_SCRIPT: &str = r#"@echo off
setlocal EnableExtensions DisableDelayedExpansion
if "%~1"=="" (
  echo Usage: restore-from-winre.cmd E:\ProgramData\XonarDgxRust\Recovery\backup-...
  exit /b 2
)
set "BACKUPDIR=%~1"
if not exist "%BACKUPDIR%\manifest.txt" goto fail
set "EXPINF="
set "APOINF="
set "ORIGINF="
for /f "tokens=2 delims==" %%A in ('findstr /i /r /x "experimental_inf=oem[0-9][0-9]*\.inf" "%BACKUPDIR%\manifest.txt"') do set "EXPINF=%%A"
for /f "tokens=2 delims==" %%A in ('findstr /i /r /x "component_inf=oem[0-9][0-9]*\.inf" "%BACKUPDIR%\manifest.txt"') do set "APOINF=%%A"
for /f "tokens=2 delims==" %%A in ('findstr /i /r /x "original_inf=oem[0-9][0-9]*\.inf" "%BACKUPDIR%\manifest.txt"') do set "ORIGINF=%%A"
if not defined EXPINF goto fail
if not defined ORIGINF goto fail
if /i "%EXPINF%"=="%ORIGINF%" goto fail
if /i "%APOINF%"=="%ORIGINF%" goto fail
if /i "%APOINF%"=="%EXPINF%" goto fail
set "OSVOL="
set /p OSVOL=Windows volume root (example D:\):
setlocal EnableDelayedExpansion
if not "!OSVOL:~1!"==":\" goto fail
if not exist "!OSVOL!Windows\System32\Config\SYSTEM" goto fail
if not exist "%BACKUPDIR%\asus" goto fail
if not exist "%BACKUPDIR%\original-staged.inf" goto fail
if not exist "%BACKUPDIR%\driver-staged.inf" goto fail
if exist "!OSVOL!Windows\INF\%EXPINF%" (
  fc /b "!OSVOL!Windows\INF\%EXPINF%" "%BACKUPDIR%\driver-staged.inf" >nul
  if errorlevel 1 goto fail
)
if defined APOINF (
  if not exist "%BACKUPDIR%\component-staged.inf" goto fail
  if exist "!OSVOL!Windows\INF\%APOINF%" (
    fc /b "!OSVOL!Windows\INF\%APOINF%" "%BACKUPDIR%\component-staged.inf" >nul
    if errorlevel 1 goto fail
  )
)
if exist "!OSVOL!Windows\INF\%ORIGINF%" (
  fc /b "!OSVOL!Windows\INF\%ORIGINF%" "%BACKUPDIR%\original-staged.inf" >nul
  if errorlevel 1 goto fail
)
echo Staging preserved ASUS package before removing experimental driver ...
dism /Image:"!OSVOL!" /Add-Driver /Driver:"%BACKUPDIR%\asus" /Recurse
if errorlevel 1 goto fail
if exist "!OSVOL!Windows\INF\%EXPINF%" (
  dism /Image:"!OSVOL!" /Remove-Driver /Driver:%EXPINF%
  if errorlevel 1 goto fail
)
if defined APOINF (
  if exist "!OSVOL!Windows\INF\%APOINF%" (
    dism /Image:"!OSVOL!" /Remove-Driver /Driver:%APOINF%
    if errorlevel 1 goto fail
  )
)
echo Offline rollback commands succeeded. Restart Windows and verify ASUS is active.
exit /b 0
:fail
echo Recovery stopped: missing backup, mismatched package identity, or DISM failure.
echo No unverified package may be removed. Keep the ASUS backup.
exit /b 1
"#;

const REBOOT_REQUIRED: &str =
    "PnP operation accepted; restart Windows and verify the binding before continuing.";

fn pnp_reboot_required(code: Option<i32>) -> bool {
    matches!(code, Some(3010 | 1641))
}

fn main() {
    if !cfg!(windows) {
        eprintln!("Windows x64 only");
        std::process::exit(2);
    }
    let args: Vec<String> = env::args().skip(1).collect();
    let result = match args.first().map(String::as_str) {
        None | Some("gui") => gui(),
        Some("control") if args.len() == 1 => control(),
        Some("preflight") if args.len() == 2 => preflight(Path::new(&args[1])),
        Some("status") => status(),
        Some("apo-status") if args.len() == 1 => native_apo_status(),
        Some("activate-apo-lab") if args.len() == 1 => activate_apo_lab(),
        Some("cleanup-legacy-apo") if args.len() == 1 => cleanup_legacy_apo(),
        Some("lab-check") => lab_check(),
        Some("install-lab") if args.len() == 3 && args[2] == "--isolated-test-system" => {
            let root = Path::new(&args[1]);
            lab_check().and_then(|()| {
                install(
                    &root.join("driver").join("xonar_dgx.inf"),
                    Some(&root.join("component").join("dgx_apo.inf")),
                    true,
                )
            })
        }
        Some("backup") => backup().map(|path| println!("Backup: {}", path.display())),
        Some("install") if args.len() == 2 => install(Path::new(&args[1]), None, false),
        Some("install-integrated") if args.len() == 2 => {
            let root = Path::new(&args[1]);
            install(
                &root.join("driver").join("xonar_dgx.inf"),
                Some(&root.join("component").join("dgx_apo.inf")),
                false,
            )
        }
        Some("cleanup-residues") if args.len() == 1 => cleanup_on_asus("migration"),
        Some("restore") | Some("uninstall") => restore_latest(),
        _ => {
            println!("XonarDgxInstaller [gui | control | status | apo-status | activate-apo-lab | cleanup-legacy-apo | cleanup-residues | preflight <folder> | lab-check | backup | install <inf> | install-integrated <folder> | uninstall]");
            Ok(())
        }
    };
    if let Err(error) = result {
        if error == REBOOT_REQUIRED {
            println!("{REBOOT_REQUIRED}");
            std::process::exit(3010);
        }
        eprintln!("ERROR: {error}");
        std::process::exit(1);
    }
}

fn gui() -> Result<(), String> {
    let output = Command::new("powershell.exe")
        .args(["-NoProfile", "-STA", "-Command", include_str!("gui.ps1")])
        .env("DGX_INSTALLER_EXE", env::current_exe().map_err(err)?)
        .status()
        .map_err(err)?;
    if !output.success() {
        return Err("Graphical installer failed.".into());
    }
    Ok(())
}

fn control() -> Result<(), String> {
    lab_check()?;
    // Send the embedded UTF-8 script through a pipe, not the Windows
    // command line (which has a 32767-character length limit).
    let mut child = Command::new("powershell.exe")
        .args([
            "-NoProfile",
            "-STA",
            "-Command",
            "[Console]::InputEncoding=[Text.Encoding]::UTF8; & ([scriptblock]::Create([Console]::In.ReadToEnd()))",
        ])
        .env("DGX_CONTROL_VERSION", env!("CARGO_PKG_VERSION"))
        .env("DGX_INSTALLER_EXE", env::current_exe().map_err(err)?)
        .stdin(Stdio::piped())
        .spawn()
        .map_err(err)?;
    let mut stdin = child.stdin.take().ok_or("Missing control script pipe")?;
    let write = stdin.write_all(include_str!("control.ps1").as_bytes());
    drop(stdin);
    let result = child.wait().map_err(err)?;
    write.map_err(err)?;
    if !result.success() {
        return Err("Audio control panel failed.".into());
    }
    Ok(())
}

fn preflight(root: &Path) -> Result<(), String> {
    let (parent, _) = verified_inf(
        &root.join("driver").join("xonar_dgx.inf"),
        "xonar_dgx.inf",
        ID,
    )?;
    let (component, _) = verified_inf(
        &root.join("component").join("dgx_apo.inf"),
        "dgx_apo.inf",
        COMPONENT_ID,
    )?;
    println!(
        "Catalog signatures valid: {} and {}",
        parent.display(),
        component.display()
    );
    println!("Release gate: installation disabled; no changes made.");
    status()
}

// SystemCodeIntegrityInformation (103) reports the running kernel's flags,
// rather than just the next boot's BCD settings. No system setting is changed.
fn lab_check() -> Result<(), String> {
    if !cfg!(feature = "lab-install") || LAB_CERT.is_none() {
        return Err("This executable is not a certificate-pinned laboratory build.".into());
    }
    admin()?;
    let result = ps(r#"
$ErrorActionPreference = 'Stop'
$os = Get-CimInstance Win32_OperatingSystem
if ($os.BuildNumber -ne '19045' -or -not [Environment]::Is64BitOperatingSystem) {
    throw 'Only Windows 10 22H2 x64 is targeted'
}
Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class DgxCi {
    [StructLayout(LayoutKind.Sequential)]
    public struct Info { public UInt32 Length; public UInt32 Options; }
    [DllImport("ntdll.dll")]
    private static extern int NtQuerySystemInformation(int cls, ref Info info, uint size, out uint returned);
    public static uint Read() {
        Info info = new Info { Length = 8 };
        uint returned;
        int status = NtQuerySystemInformation(103, ref info, 8, out returned);
        if (status != 0 || info.Length != 8) throw new InvalidOperationException("Code integrity query failed");
        return info.Options;
    }
}
'@
$flags = [DgxCi]::Read()
if (($flags -band 3) -ne 3) { throw 'Running kernel must have code integrity and test signing enabled' }
'OK'
"#)?;
    if result.trim() != "OK" {
        return Err("Lab environment validation failed.".into());
    }
    println!("Windows 10 22H2 x64 and active test-signing verified.");
    println!("Independent test OS and recoverable system image must be confirmed by operator.");
    status()
}

fn verify_lab_signature(inf: &Path) -> Result<(), String> {
    let thumbprint = LAB_CERT.ok_or("Missing embedded lab certificate thumbprint.")?;
    if thumbprint.len() != 40 || !thumbprint.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("Invalid embedded lab certificate identity.".into());
    }
    let directory = inf.parent().ok_or("Invalid package directory")?;
    let (catalog, image) = match inf.file_name().and_then(|name| name.to_str()) {
        Some("xonar_dgx.inf") => ("xonar_dgx_apo_probe.cat", "xonar_dgx_probe.sys"),
        Some("dgx_apo.inf") => ("dgx_apo.cat", "DgxApo.dll"),
        _ => return Err("Unexpected lab INF.".into()),
    };
    for file in [catalog, image] {
        let path = directory.join(file);
        let escaped = path.display().to_string().replace("'", "''");
        let command = format!(
            "$s=Get-AuthenticodeSignature -LiteralPath '{escaped}'; if($s.Status -ne 'Valid' -or $s.SignerCertificate.Thumbprint -ne '{thumbprint}') {{ exit 9 }}; 'OK'"
        );
        if ps(&command)?.trim() != "OK" {
            return Err(format!("Lab certificate mismatch: {file}"));
        }
    }
    Ok(())
}

fn status() -> Result<(), String> {
    let command = format!(
        "Get-CimInstance Win32_PnPSignedDriver | Where-Object {{$_.DeviceID -like '{}*'}} | Format-List DeviceName,DeviceID,InfName,DriverProviderName,DriverVersion,IsSigned | Out-String",
        ID
    );
    println!("{}", ps(&command)?);
    Ok(())
}

// Verify signatures before any driver-store mutation. PnP remains the final
// authority on whether the catalog covers the package and satisfies CI policy.
fn verified_inf(
    inf: &Path,
    expected_name: &str,
    expected_id: &str,
) -> Result<(PathBuf, String), String> {
    let inf = inf.canonicalize().map_err(err)?;
    if !inf
        .file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n.eq_ignore_ascii_case(expected_name))
    {
        return Err("Unexpected INF filename.".into());
    }
    let data = read_inf_text(&inf)?;
    if !data
        .to_ascii_uppercase()
        .contains(&expected_id.to_ascii_uppercase())
    {
        return Err("INF does not match the expected hardware/component ID.".into());
    }
    let catalog_name = data
        .lines()
        .find_map(|line| {
            let (key, value) = line.trim().split_once('=')?;
            key.trim()
                .eq_ignore_ascii_case("CatalogFile")
                .then(|| value.trim().trim_matches('"').to_string())
        })
        .ok_or("INF CatalogFile entry missing")?;
    let name = Path::new(&catalog_name);
    if name.components().count() != 1
        || !name
            .extension()
            .is_some_and(|v| v.eq_ignore_ascii_case("cat"))
    {
        return Err("Invalid catalog filename.".into());
    }
    let catalog = inf.parent().ok_or("Invalid INF path")?.join(name);
    if !catalog.is_file() {
        return Err("Catalog file missing; package is not installable.".into());
    }
    let signature_command = format!(
        "(Get-AuthenticodeSignature -LiteralPath '{}').Status",
        catalog.display().to_string().replace("'", "''")
    );
    let signature = ps(&signature_command)?;
    if signature.trim() != "Valid" {
        return Err(format!(
            "Catalog signature is {}. Installation refused.",
            signature.trim()
        ));
    }
    Ok((inf, data))
}

fn valid_published_inf(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    name.strip_prefix("oem")
        .and_then(|v| v.strip_suffix(".inf"))
        .is_some_and(|v| !v.is_empty() && v.len() <= 10 && v.bytes().all(|b| b.is_ascii_digit()))
}

fn published_path(name: &str) -> Result<PathBuf, String> {
    if !valid_published_inf(name) {
        return Err("Invalid published INF identifier.".into());
    }
    Ok(PathBuf::from(env::var("SystemRoot").map_err(err)?)
        .join("INF")
        .join(name))
}

// Confirm the published INF is byte-identical to the preserved input before
// recording it or removing it. Never trust a provider name or oemNN alone.
fn verify_published_inf(name: &str, saved: &Path) -> Result<(), String> {
    if fs::read(published_path(name)?).map_err(err)? != fs::read(saved).map_err(err)? {
        return Err(format!(
            "Published package identity mismatch: {name}. No deletion performed."
        ));
    }
    Ok(())
}

fn record_stage(
    directory: &Path,
    source: &Path,
    key: &str,
    saved_name: &str,
) -> Result<String, String> {
    let saved = directory.join(saved_name);
    fs::copy(source, &saved).map_err(err)?;
    let stage = Command::new("pnputil.exe")
        .args(["/add-driver", source.to_str().ok_or("Bad INF path")?])
        .output()
        .map_err(err)?;
    show(&stage);
    if !stage.status.success() {
        return Err("Windows refused to stage the package. ASUS driver was not changed.".into());
    }
    let published = find_published_inf(&stage)
        .ok_or("Could not identify staged INF; no driver binding attempted.")?;
    verify_published_inf(&published, &saved)?;
    use std::io::Write;
    let mut manifest = fs::OpenOptions::new()
        .append(true)
        .open(directory.join("manifest.txt"))
        .map_err(err)?;
    writeln!(manifest, "{key}={published}").map_err(err)?;
    manifest.sync_all().map_err(err)?;
    Ok(published)
}

fn install(inf: &Path, component: Option<&Path>, lab: bool) -> Result<(), String> {
    if !INSTALL_ENABLED && !lab {
        return Err("Installation disabled until hardware and recovery validation pass.".into());
    }
    admin()?;
    let current = driver()?;
    if !valid_published_inf(&current.0) || !legacy_service()?.eq_ignore_ascii_case("cmudaxp") {
        return Err("Original DGX driver must be active before installation.".into());
    }
    let (inf, data) = verified_inf(inf, "xonar_dgx.inf", ID)?;
    let uses_component = data.lines().any(|line| {
        line.split_once('=')
            .is_some_and(|(key, _)| key.trim().eq_ignore_ascii_case("AddComponent"))
    });
    if uses_component != component.is_some() {
        return Err(
            "Integrated package requires install-integrated and both signed catalogs.".into(),
        );
    }
    let component = component
        .map(|path| verified_inf(path, "dgx_apo.inf", COMPONENT_ID))
        .transpose()?;
    if lab {
        verify_lab_signature(&inf)?;
        let (component_path, _) = component.as_ref().ok_or("Lab package requires APO.")?;
        verify_lab_signature(component_path)?;
        native_apo_command("", true, "preflight")?;
    }
    let recovery = backup()?;
    let original = find_inf(&recovery.join("asus")).ok_or("Missing original INF")?;
    verify_active_original(&current.0, &original)?;
    println!(
        "Verified original DGX catalog and INF: {}",
        recovery.display()
    );
    let inf_path = inf.to_str().ok_or("Bad INF path")?;
    if lab {
        use std::io::Write;
        let mut manifest = fs::OpenOptions::new()
            .append(true)
            .open(recovery.join("manifest.txt"))
            .map_err(err)?;
        writeln!(
            manifest,
            "lab_cert_thumbprint={}",
            LAB_CERT.ok_or("Missing lab signer.")?
        )
        .map_err(err)?;
        manifest.sync_all().map_err(err)?;
    }

    // Stage both packages and durably record exact identities before binding
    // the parent, which creates the software-component child.
    let component_inf = if let Some((component, _)) = component {
        Some(record_stage(
            &recovery,
            &component,
            "component_inf",
            "component-staged.inf",
        )?)
    } else {
        None
    };
    let staged_inf = record_stage(&recovery, &inf, "experimental_inf", "driver-staged.inf")?;
    verify_active_original(&current.0, &original)?;
    if lab {
        ps(
            r#"$ErrorActionPreference='Stop'; $root=[Microsoft.Win32.RegistryKey]::OpenBaseKey([Microsoft.Win32.RegistryHive]::LocalMachine,[Microsoft.Win32.RegistryView]::Registry64); try { $key=$root.CreateSubKey('SOFTWARE\code34\XonarDgxRust'); $key.Dispose() } finally { $root.Dispose() }"#,
        )?;
    }
    let output = Command::new("pnputil.exe")
        .args(["/add-driver", inf_path, "/install"])
        .output()
        .map_err(err)?;
    show(&output);
    // A pending PnP installation is not a failure. The durable recovery
    // manifest is already written; do not start a competing rollback.
    if pnp_reboot_required(output.status.code()) {
        println!("Recovery backup: {}", recovery.display());
        return Err(REBOOT_REQUIRED.into());
    }
    if !output.status.success() {
        restore(&recovery, "rollback")?;
        return Err("Windows rejected package; ASUS driver restored.".into());
    }

    if let Err(error) = wait_binding(&staged_inf, "xonar_dgx_probe") {
        return match restore(&recovery, "rollback") {
            Ok(()) => Err(format!(
                "Experimental binding failed ({error}); ASUS restored."
            )),
            Err(rollback) if rollback == REBOOT_REQUIRED => {
                eprintln!("Experimental binding failed ({error}); rollback pending reboot.");
                Err(rollback)
            }
            Err(rollback) => Err(format!(
                "Experimental binding failed ({error}); rollback failed ({rollback}). Backup: {}",
                recovery.display()
            )),
        };
    }
    verify_published_inf(&staged_inf, &recovery.join("driver-staged.inf"))?;
    if let Some(name) = component_inf {
        if let Err(error) = verify_component(&name, lab) {
            return match restore(&recovery, "rollback") {
                Ok(()) => Err(format!(
                    "APO component verification failed ({error}); ASUS restored."
                )),
                Err(rollback) if rollback == REBOOT_REQUIRED => {
                    eprintln!("APO verification failed ({error}); rollback pending reboot.");
                    Err(rollback)
                }
                Err(rollback) => Err(format!(
                    "APO verification failed ({error}); rollback failed ({rollback}). Backup: {}",
                    recovery.display()
                )),
            };
        }
    }
    println!("Experimental package is bound. Keep the recovery backup.");
    Ok(())
}

fn native_apo_command(name: &str, lab: bool, action: &str) -> Result<String, String> {
    if !name.is_empty() && !valid_published_inf(name) {
        return Err("Invalid component INF.".into());
    }
    let thumbprint = if lab {
        LAB_CERT.ok_or("Missing embedded lab certificate thumbprint.")?
    } else {
        ""
    };
    if !thumbprint.is_empty()
        && (thumbprint.len() != 40 || !thumbprint.bytes().all(|b| b.is_ascii_hexdigit()))
    {
        return Err("Invalid embedded lab certificate identity.".into());
    }
    if !matches!(action, "verify" | "register" | "remove" | "preflight") {
        return Err("Invalid APO action.".into());
    }
    ps(&format!(
        "$expectedInf='{name}'; $expectedThumb='{thumbprint}'; $action='{action}';\n{}",
        include_str!("native_apo.ps1")
    ))
}

fn activate_apo_lab() -> Result<(), String> {
    lab_check()?;
    let result = native_apo_command("", true, "register")?;
    if result.lines().last() != Some("OK") {
        return Err(format!("APO registration failed: {result}"));
    }
    println!(
        "Windows 10 lab APO registration verified. Restart the audio graph and test playback."
    );
    Ok(())
}

fn cleanup_legacy_apo() -> Result<(), String> {
    lab_check()?;
    println!("{}", ps(include_str!("legacy_apo_cleanup.ps1"))?);
    Ok(())
}

fn native_apo_status() -> Result<(), String> {
    admin()?;
    let result = native_apo_command("", cfg!(feature = "lab-install"), "verify")?;
    if result.lines().last() != Some("OK") {
        return Err(format!("Native registration not verified: {result}"));
    }
    println!("{result}");
    println!("APO registration verified. Actual audio-graph activation requires playback testing.");
    Ok(())
}

fn verify_component(name: &str, lab: bool) -> Result<(), String> {
    let mut last_error = String::new();
    for _ in 0..15 {
        match native_apo_command(name, lab, if lab { "register" } else { "verify" }) {
            Ok(value) if value.lines().last() == Some("OK") => {
                println!("{value}");
                return Ok(());
            }
            Ok(value) => last_error = value,
            Err(error) => last_error = error,
        }
        std::thread::sleep(std::time::Duration::from_secs(1));
    }
    Err(format!(
        "Native APO registration verification failed: {last_error}"
    ))
}

fn read_inf_text(path: &Path) -> Result<String, String> {
    let data = fs::read(path).map_err(err)?;
    if let Some(bytes) = data.strip_prefix(&[0xff, 0xfe]) {
        if !bytes.len().is_multiple_of(2) {
            return Err("Malformed UTF-16LE INF.".into());
        }
        let units: Vec<u16> = bytes
            .as_chunks::<2>()
            .0
            .iter()
            .copied()
            .map(u16::from_le_bytes)
            .collect();
        return String::from_utf16(&units).map_err(err);
    }
    let bytes = data.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(&data);
    String::from_utf8(bytes.to_vec()).map_err(err)
}

fn legacy_service() -> Result<String, String> {
    ps(&format!(
        "$p=@(Get-CimInstance Win32_PnPEntity | Where-Object {{$_.DeviceID -like '{}*'}}); if ($p.Count -ne 1) {{ exit 7 }}; $p[0].Service",
        ID
    ))
}

fn original_catalog_declared(body: &str) -> bool {
    body.lines().any(|line| {
        let Some((key, value)) = line.split_once('=') else {
            return false;
        };
        let key = key.trim();
        (key.eq_ignore_ascii_case("CatalogFile") || key.eq_ignore_ascii_case("CatalogFile.NTamd64"))
            && value.split(';').next().is_some_and(|v| {
                v.trim()
                    .trim_matches('"')
                    .eq_ignore_ascii_case("cmudaxp64.cat")
            })
    })
}

// WMI IsSigned may be false for this legacy catalog-signed package.
// The original catalog, exact INF bytes and service are independently checked.
// PnP validates package membership when staging; this is not a WHQL claim.
fn verify_original_catalog(inf: &Path) -> Result<(), String> {
    let body = read_inf_text(inf)?;
    if !original_catalog_declared(&body) {
        return Err("Original DGX x64 catalog declaration not found.".into());
    }
    let dir = inf.parent().ok_or("Invalid original INF path")?;
    let catalog = dir.join("cmudaxp64.cat");
    if !catalog.is_file() || !dir.join("cmudaxp64.sys").is_file() {
        return Err("Original DGX catalog or driver missing from backup.".into());
    }
    let signature = ps(&format!(
        "(Get-AuthenticodeSignature -LiteralPath '{}').Status",
        catalog.display().to_string().replace("'", "''")
    ))?;
    if signature.trim() != "Valid" {
        return Err(format!("Original DGX catalog signature is {signature}."));
    }
    Ok(())
}

fn verify_active_original(published: &str, saved: &Path) -> Result<(), String> {
    let active = pnp_binding()?;
    if !binding_matches(&active, published, "cmudaxp") {
        return Err("Original DGX INF/service is not active and healthy.".into());
    }
    verify_published_inf(published, saved)?;
    verify_original_catalog(saved)
}

fn backup() -> Result<PathBuf, String> {
    admin()?;
    let current = driver()?;
    // Export is read-only with respect to the driver store and device binding.
    // Identify the original driver by its exact board ID and legacy service,
    // not by a localized vendor string or the WMI signature boolean.
    let service = legacy_service()?;
    println!(
        "Active INF: {}; provider: {}; signed: {}; service: {}",
        current.0, current.1, current.2, service
    );
    if !valid_published_inf(&current.0) || !service.eq_ignore_ascii_case("cmudaxp") {
        return Err(
            "Refusing backup: expected legacy DGX service cmudaxp and published OEM INF.".into(),
        );
    }
    if current.2 != "True" {
        println!("Warning: WMI does not report a signed driver. Original catalog will be checked separately before installation.");
    }

    let base = PathBuf::from(env::var("ProgramData").map_err(err)?).join(ROOT);
    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(err)?
        .as_nanos();
    let directory = base.join(format!("backup-{timestamp}"));
    let export = directory.join("asus");
    fs::create_dir_all(&base).map_err(err)?;
    fs::create_dir(&directory).map_err(err)?;
    fs::create_dir(&export).map_err(err)?;

    let output = Command::new("pnputil.exe")
        .args([
            "/export-driver",
            &current.0,
            export.to_str().ok_or("Bad backup path")?,
        ])
        .output()
        .map_err(err)?;
    show(&output);
    if !output.status.success() {
        return Err("pnputil could not export ASUS driver.".into());
    }

    let inf = find_inf(&export).ok_or("Export contains no INF")?;
    verify_published_inf(&current.0, &inf)?;
    fs::copy(&inf, directory.join("original-staged.inf")).map_err(err)?;
    let body = read_inf_text(&inf)?;
    if !body.to_ascii_uppercase().contains(&ID.to_ascii_uppercase()) {
        return Err("Exported INF does not match DGX.".into());
    }

    if !body.lines().any(|line| {
        let Some((key, value)) = line.split_once('=') else {
            return false;
        };
        key.trim().eq_ignore_ascii_case("AddService")
            && value.split(',').next().is_some_and(|name| {
                name.trim()
                    .trim_matches('"')
                    .eq_ignore_ascii_case("cmudaxp")
            })
    }) {
        return Err("Exported INF does not declare the original cmudaxp service.".into());
    }
    fs::write(
        directory.join("manifest.txt"),
        format!("original_inf={}\nbackup_inf={}\n", current.0, inf.display()),
    )
    .map_err(err)?;
    fs::write(directory.join("restore-from-winre.cmd"), WINRE_SCRIPT).map_err(err)?;
    Ok(directory)
}

fn cleanup_residues(mode: &str) -> Result<(), String> {
    let thumbprint = LAB_CERT.ok_or("Missing embedded lab certificate thumbprint.")?;
    let output = Command::new("powershell.exe")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            include_str!("cleanup_residues.ps1"),
        ])
        .env("DGX_CLEANUP_CURRENT_THUMB", thumbprint)
        .env("DGX_CLEANUP_MODE", mode)
        .output()
        .map_err(err)?;
    show(&output);
    if pnp_reboot_required(output.status.code()) {
        return Err(REBOOT_REQUIRED.into());
    }
    if !output.status.success() {
        return Err("DGX residue cleanup incomplete; recovery retained.".into());
    }
    Ok(())
}

fn cleanup_on_asus(mode: &str) -> Result<(), String> {
    admin()?;
    if !cfg!(feature = "lab-install") {
        return Err("DGX residue cleanup requires a pinned laboratory build.".into());
    }
    let current = pnp_binding()?;
    if !binding_matches(&current, &current.0, "cmudaxp") {
        return Err("Healthy ASUS binding required before residue cleanup.".into());
    }
    let directory = backup()?;
    let original = find_inf(&directory.join("asus")).ok_or("Missing ASUS backup.")?;
    verify_active_original(&current.0, &original)?;
    cleanup_residues(mode)
}

fn restore_latest() -> Result<(), String> {
    admin()?;
    let active = pnp_binding()?;
    if cfg!(feature = "lab-install") && binding_matches(&active, &active.0, "cmudaxp") {
        return cleanup_on_asus("uninstall");
    }
    let base = PathBuf::from(env::var("ProgramData").map_err(err)?).join(ROOT);
    let mut directories: Vec<PathBuf> = fs::read_dir(base)
        .map_err(err)?
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.join("manifest.txt").is_file())
        .collect();
    directories.sort();
    let directory = directories
        .into_iter()
        .rev()
        .find(|path| {
            fs::read_to_string(path.join("manifest.txt")).is_ok_and(|manifest| {
                manifest.lines().any(|line| {
                    line.strip_prefix("experimental_inf=")
                        .is_some_and(|name| name.eq_ignore_ascii_case(&active.0))
                }) && verify_published_inf(&active.0, &path.join("driver-staged.inf")).is_ok()
            })
        })
        .ok_or("No recovery manifest matching the active experimental package.")?;
    restore(&directory, "uninstall")
}

fn restore(directory: &Path, cleanup_mode: &str) -> Result<(), String> {
    let manifest = fs::read_to_string(directory.join("manifest.txt")).map_err(err)?;
    let value = |key: &str| {
        manifest
            .lines()
            .find_map(|line| line.strip_prefix(&format!("{key}=")).map(str::to_string))
    };
    let original_inf = value("original_inf").ok_or("Manifest missing original INF")?;
    let saved_inf = value("backup_inf").ok_or("Manifest missing backup INF")?;
    let staged_inf = value("experimental_inf");
    let component_inf = value("component_inf");
    if !valid_published_inf(&original_inf)
        || staged_inf
            .as_ref()
            .is_some_and(|n| !valid_published_inf(n) || n.eq_ignore_ascii_case(&original_inf))
        || component_inf.as_ref().is_some_and(|n| {
            !valid_published_inf(n)
                || n.eq_ignore_ascii_case(&original_inf)
                || staged_inf
                    .as_ref()
                    .is_some_and(|p| p.eq_ignore_ascii_case(n))
        })
    {
        return Err("Invalid or conflicting recovery manifest package identifiers.".into());
    }
    let saved_inf_path = Path::new(&saved_inf).canonicalize().map_err(err)?;
    let export = directory.join("asus").canonicalize().map_err(err)?;
    if !saved_inf_path.starts_with(&export) {
        return Err("ASUS backup path escapes recovery directory.".into());
    }
    if fs::read(&saved_inf_path).map_err(err)?
        != fs::read(directory.join("original-staged.inf")).map_err(err)?
    {
        return Err("ASUS backup identity changed.".into());
    }
    let current = pnp_binding()?;

    verify_original_catalog(&saved_inf_path)?;
    // Remove only the two exact, signed DGX registration trees before PnP
    // removes their local source. No foreign or mismatched key is deleted.
    if cfg!(feature = "lab-install") && current.1.eq_ignore_ascii_case("xonar_dgx_probe") {
        if let Some(name) = &component_inf {
            let result = native_apo_command(name, true, "remove")?;
            if result.lines().last() != Some("OK") {
                return Err(format!("APO global cleanup failed: {result}"));
            }
        }
    }
    if current.0.eq_ignore_ascii_case(&original_inf) {
        verify_active_original(&original_inf, &saved_inf_path)?;
        if cfg!(feature = "lab-install") {
            return cleanup_residues(cleanup_mode);
        }
        if let Some(name) = &staged_inf {
            remove_recorded_package(name, &directory.join("driver-staged.inf"), false)?;
        }
        if let Some(name) = &component_inf {
            remove_recorded_package(name, &directory.join("component-staged.inf"), true)?;
        }
        println!("ASUS driver already active.");
        return Ok(());
    }
    if !current.1.eq_ignore_ascii_case("xonar_dgx_probe") {
        return Err("Active service is not xonar_dgx_probe; refusing to remove any driver.".into());
    }
    let staged_inf = staged_inf.ok_or("Recovery manifest has no staged experimental INF.")?;
    if !current.0.eq_ignore_ascii_case(&staged_inf) {
        return Err(
            "Active code34 INF differs from the recorded package; refusing to remove it.".into(),
        );
    }

    verify_published_inf(&staged_inf, &directory.join("driver-staged.inf"))?;
    let stage_asus = Command::new("pnputil.exe")
        .args(["/add-driver", &saved_inf])
        .output()
        .map_err(err)?;
    show(&stage_asus);
    if !stage_asus.status.success() {
        return Err("Could not stage the ASUS backup; experimental driver was not removed.".into());
    }

    let remove = Command::new("pnputil.exe")
        .args(["/delete-driver", &current.0, "/uninstall"])
        .output()
        .map_err(err)?;
    show(&remove);
    if pnp_reboot_required(remove.status.code()) {
        return Err(REBOOT_REQUIRED.into());
    }
    if !remove.status.success() {
        return Err("Could not remove our package; ASUS package untouched.".into());
    }

    let add = Command::new("pnputil.exe")
        .args(["/add-driver", &saved_inf, "/install"])
        .output()
        .map_err(err)?;
    show(&add);
    // PnP may already have rebound the original package automatically when
    // the experimental package was removed. An add-driver exit code alone
    // cannot establish whether the original driver is active.
    let add_exit = add.status.code();
    println!("PnPUtil ASUS installation exit code: {add_exit:?}");
    if pnp_reboot_required(add_exit) {
        return Err(REBOOT_REQUIRED.into());
    }
    let _ = Command::new("pnputil.exe").args(["/scan-devices"]).output();
    if let Err(error) = wait_binding(&original_inf, "cmudaxp")
        .and_then(|()| verify_active_original(&original_inf, &saved_inf_path))
    {
        return Err(format!(
            "ASUS binding not verified ({error}); PnPUtil exit {add_exit:?}. Backup: {}",
            directory.display()
        ));
    }
    if cfg!(feature = "lab-install") {
        cleanup_residues(cleanup_mode)?;
    } else if let Some(name) = &component_inf {
        remove_recorded_package(name, &directory.join("component-staged.inf"), true)?;
    }
    println!("ASUS driver restored and verified: {original_inf}");
    Ok(())
}

fn remove_recorded_package(name: &str, saved: &Path, uninstall: bool) -> Result<(), String> {
    if !published_path(name)?.exists() {
        return Ok(());
    }
    verify_published_inf(name, saved)?;
    let mut command = Command::new("pnputil.exe");
    command.args(["/delete-driver", name]);
    if uninstall {
        command.arg("/uninstall");
    }
    let output = command.output().map_err(err)?;
    show(&output);
    if pnp_reboot_required(output.status.code()) {
        return Err(REBOOT_REQUIRED.into());
    }
    if !output.status.success() {
        return Err(format!(
            "Removal failed for recorded package {name}. Backup retained."
        ));
    }
    Ok(())
}

// Live device-node state is authoritative for the bound INF/service.
// WMI driver signature metadata is only informational.
fn pnp_binding() -> Result<(String, String, u32), String> {
    let command = format!(
        "$ErrorActionPreference='Stop'; $p=@(Get-PnpDevice -PresentOnly | Where-Object {{$_.InstanceId -like '{}*'}}); if ($p.Count -ne 1) {{ exit 7 }}; $inf=(Get-PnpDeviceProperty -InstanceId $p[0].InstanceId -KeyName DEVPKEY_Device_DriverInfPath).Data; $svc=(Get-PnpDeviceProperty -InstanceId $p[0].InstanceId -KeyName DEVPKEY_Device_Service).Data; $code=(Get-PnpDeviceProperty -InstanceId $p[0].InstanceId -KeyName DEVPKEY_Device_ProblemCode).Data; Write-Output \"$inf|$svc|$code\"",
        ID
    );
    let output = ps(&command)?;
    let fields: Vec<&str> = output.trim().split('|').collect();
    if fields.len() != 3 || !valid_published_inf(fields[0]) || fields[1].is_empty() {
        return Err(format!("Invalid live PnP binding: {output}"));
    }
    Ok((
        fields[0].into(),
        fields[1].into(),
        fields[2].parse::<u32>().map_err(err)?,
    ))
}

fn binding_matches(binding: &(String, String, u32), inf: &str, service: &str) -> bool {
    binding.0.eq_ignore_ascii_case(inf) && binding.1.eq_ignore_ascii_case(service) && binding.2 == 0
}

fn wait_binding(inf: &str, service: &str) -> Result<(), String> {
    let mut last = String::new();
    for _ in 0..15 {
        match pnp_binding() {
            Ok(binding) if binding_matches(&binding, inf, service) => return Ok(()),
            Ok(binding) => last = format!("{binding:?}"),
            Err(error) => last = error,
        }
        std::thread::sleep(std::time::Duration::from_secs(1));
    }
    Err(format!(
        "Expected live binding {inf}/{service}, last state: {last}"
    ))
}

fn driver() -> Result<(String, String, String), String> {
    let command = format!(
        "$a=@(Get-CimInstance Win32_PnPSignedDriver | Where-Object {{$_.DeviceID -like '{}*'}}); if ($a.Count -ne 1) {{ exit 7 }}; $d=$a[0]; Write-Output ($d.InfName + '|' + $d.DriverProviderName + '|' + $d.IsSigned)",
        ID
    );
    let output = ps(&command)?;
    let fields: Vec<&str> = output.trim().split('|').collect();
    if fields.len() != 3 {
        return Err(format!("Could not parse driver information: {output}"));
    }
    Ok((fields[0].into(), fields[1].into(), fields[2].into()))
}

fn admin() -> Result<(), String> {
    let command = "[Security.Principal.WindowsPrincipal]::new([Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)";
    if ps(command)?.trim() == "True" {
        Ok(())
    } else {
        Err("Run as Administrator.".into())
    }
}

fn ps(command: &str) -> Result<String, String> {
    let output = Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", command])
        .output()
        .map_err(err)?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).into_owned());
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().into())
}

fn find_published_inf(output: &std::process::Output) -> Option<String> {
    let text = format!(
        "{} {}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    text.split(|character: char| !character.is_ascii_alphanumeric() && character != '.')
        .find(|token| valid_published_inf(token))
        .map(str::to_string)
}

fn find_inf(directory: &Path) -> Option<PathBuf> {
    for entry in fs::read_dir(directory).ok()?.flatten() {
        let path = entry.path();
        if path.is_dir() {
            if let Some(found) = find_inf(&path) {
                return Some(found);
            }
        } else if path
            .extension()
            .is_some_and(|extension| extension.eq_ignore_ascii_case("inf"))
        {
            return Some(path);
        }
    }
    None
}

fn show(output: &std::process::Output) {
    print!("{}", String::from_utf8_lossy(&output.stdout));
    eprint!("{}", String::from_utf8_lossy(&output.stderr));
}

fn err(error: impl std::fmt::Display) -> String {
    error.to_string()
}

#[cfg(test)]
mod tests {
    use super::{binding_matches, original_catalog_declared, valid_published_inf};

    #[test]
    fn pnp_reboot_codes_are_distinct_from_success_and_failure() {
        for code in [3010, 1641] {
            assert!(super::pnp_reboot_required(Some(code)));
        }
        for code in [0, 1, 259, 5] {
            assert!(!super::pnp_reboot_required(Some(code)));
        }
        assert!(!super::pnp_reboot_required(None));
    }

    #[test]
    fn live_binding_requires_inf_service_and_no_problem() {
        let good = ("oem66.inf".into(), "xonar_dgx_probe".into(), 0);
        assert!(binding_matches(&good, "OEM66.INF", "xonar_dgx_probe"));
        assert!(!binding_matches(&good, "oem22.inf", "xonar_dgx_probe"));
        assert!(!binding_matches(&good, "oem66.inf", "cmudaxp"));
        let failed = (good.0, good.1, 10);
        assert!(!binding_matches(&failed, "oem66.inf", "xonar_dgx_probe"));
    }

    #[test]
    fn legacy_x64_catalog_is_identified() {
        assert!(original_catalog_declared(
            "CatalogFile.NTamd64 = cmudaxp64.cat"
        ));
        assert!(original_catalog_declared(
            "CatalogFile = \"cmudaxp64.cat\" ; comment"
        ));
        assert!(!original_catalog_declared("CatalogFile = cmudaxp.cat"));
        assert!(!original_catalog_declared("CatalogFile = ../cmudaxp64.cat"));
        assert!(!original_catalog_declared("; CatalogFile=cmudaxp64.cat"));
    }

    #[test]
    fn published_inf_identity_is_strict() {
        for name in ["oem0.inf", "OEM123.INF"] {
            assert!(valid_published_inf(name));
        }
        for name in [
            "oem.inf",
            "oem1.inf.bak",
            "../oem1.inf",
            "oem1&2.inf",
            "oem12a.inf",
            "asus.inf",
        ] {
            assert!(!valid_published_inf(name));
        }
    }
}
