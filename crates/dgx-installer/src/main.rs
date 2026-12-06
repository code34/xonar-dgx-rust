use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
    time::{SystemTime, UNIX_EPOCH},
};

const ID: &str = "PCI\\VEN_13F6&DEV_8788&SUBSYS_85211043";
const ROOT: &str = "XonarDgxRust\\Recovery";

const WINRE_SCRIPT: &str = r#"@echo off
setlocal
if "%~1"=="" (
  echo Usage: restore-from-winre.cmd E:\ProgramData\XonarDgxRust\Recovery\backup-...
  pause
  exit /b 2
)
set "BACKUPDIR=%~1"
if not exist "%BACKUPDIR%\manifest.txt" (
  echo Recovery manifest not found.
  pause
  exit /b 3
)
set "EXPINF="
for /f "tokens=2 delims==" %%A in ('findstr /b "experimental_inf=" "%BACKUPDIR%\manifest.txt"') do set "EXPINF=%%A"
if not defined EXPINF (
  echo Experimental INF identifier missing. Do not guess; use DISM /Get-Drivers.
  pause
  exit /b 4
)
set /p OSVOL=Windows volume root (example D:\):
dism /Image:"%OSVOL%" /Get-Drivers /Format:Table
echo.
echo Removing only the recorded experimental package %EXPINF% ...
dism /Image:"%OSVOL%" /Remove-Driver /Driver:%EXPINF%
if errorlevel 1 (
  echo Removal failed. ASUS backup has not been changed.
  pause
  exit /b 5
)
echo Restoring the exported ASUS package ...
dism /Image:"%OSVOL%" /Add-Driver /Driver:"%BACKUPDIR%\asus" /Recurse
if errorlevel 1 (
  echo ASUS package is still preserved at %BACKUPDIR%\asus
  pause
  exit /b 6
)
echo Offline driver rollback completed. Restart Windows.
pause
endlocal
"#;

fn main() {
    if !cfg!(windows) {
        eprintln!("Windows x64 only");
        std::process::exit(2);
    }
    let args: Vec<String> = env::args().skip(1).collect();
    let result = match args.first().map(String::as_str) {
        Some("status") => status(),
        Some("backup") => backup().map(|path| println!("Backup: {}", path.display())),
        Some("install") if args.len() == 2 => install(Path::new(&args[1])),
        Some("restore") | Some("uninstall") => restore_latest(),
        _ => {
            println!("XonarDgxInstaller [status | backup | install <inf> | uninstall]");
            Ok(())
        }
    };
    if let Err(error) = result {
        eprintln!("ERROR: {error}");
        std::process::exit(1);
    }
}

fn status() -> Result<(), String> {
    admin()?;
    let command = format!(
        "Get-CimInstance Win32_PnPSignedDriver | Where-Object {{$_.DeviceID -like '{}*'}} | Format-List DeviceName,DeviceID,InfName,DriverProviderName,DriverVersion,IsSigned | Out-String",
        ID
    );
    println!("{}", ps(&command)?);
    Ok(())
}

fn install(inf: &Path) -> Result<(), String> {
    admin()?;
    let current = driver()?;
    if !current.1.to_ascii_lowercase().contains("asus") || current.2 != "True" {
        return Err(
            "A signed ASUS driver must be active before installation. No changes made.".into(),
        );
    }

    let inf = inf.canonicalize().map_err(err)?;
    let data = fs::read_to_string(&inf).map_err(err)?;
    if !data.to_ascii_uppercase().contains(&ID.to_ascii_uppercase()) {
        return Err("INF does not match the exact Xonar DGX hardware ID.".into());
    }

    let catalog = data
        .lines()
        .find_map(|line| {
            if line.trim().to_ascii_lowercase().starts_with("catalogfile=") {
                line.split_once('=')
                    .map(|(_, value)| value.trim().trim_matches('"').to_string())
            } else {
                None
            }
        })
        .ok_or("INF CatalogFile entry missing")?;
    let catalog = inf.parent().ok_or("Invalid INF path")?.join(catalog);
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
            "Catalog signature is {}. Installation refused. No test mode or Secure Boot changes.",
            signature.trim()
        ));
    }

    let recovery = backup()?;
    println!("Verified ASUS backup: {}", recovery.display());
    let inf_path = inf.to_str().ok_or("Bad INF path")?;

    // Stage first and record the published INF before PnP can start the driver.
    let stage = Command::new("pnputil.exe")
        .args(["/add-driver", inf_path])
        .output()
        .map_err(err)?;
    show(&stage);
    if !stage.status.success() {
        return Err("Windows refused to stage the package. ASUS driver was not changed.".into());
    }
    let staged_inf = find_published_inf(&stage)
        .ok_or("Could not identify staged INF; ASUS driver was not changed.")?;
    let manifest_path = recovery.join("manifest.txt");
    let mut manifest = fs::read_to_string(&manifest_path).map_err(err)?;
    manifest.push_str(&format!("experimental_inf={}\n", staged_inf));
    fs::write(&manifest_path, manifest).map_err(err)?;

    let output = Command::new("pnputil.exe")
        .args(["/add-driver", inf_path, "/install"])
        .output()
        .map_err(err)?;
    show(&output);
    if !output.status.success() {
        restore(&recovery)?;
        return Err("Windows rejected package; ASUS driver restored.".into());
    }

    let after = match driver() {
        Ok(info) => info,
        Err(error) => {
            return match restore(&recovery) {
                Ok(()) => Err(format!(
                    "Could not verify the active driver ({error}); the ASUS package was restored."
                )),
                Err(rollback_error) => Err(format!(
                    "Could not verify the active driver ({error}); automatic ASUS restoration failed ({rollback_error}). Backup retained at {}.",
                    recovery.display()
                )),
            };
        }
    };
    if !after.1.to_ascii_lowercase().contains("code34")
        || !after.0.eq_ignore_ascii_case(&staged_inf)
    {
        return match restore(&recovery) {
            Ok(()) => Err(
                "The exact staged experimental INF was not verified; the ASUS package was restored."
                    .into(),
            ),
            Err(rollback_error) => Err(format!(
                "Experimental driver binding was not verified and automatic ASUS restoration failed ({rollback_error}). Backup retained at {}.",
                recovery.display()
            )),
        };
    }
    println!("Experimental package is bound. Keep the recovery backup.");
    Ok(())
}

fn backup() -> Result<PathBuf, String> {
    admin()?;
    let current = driver()?;
    if !current.1.to_ascii_lowercase().contains("asus") || current.2 != "True" {
        return Err("Refusing backup: active driver is not the signed ASUS package.".into());
    }

    let base = PathBuf::from(env::var("ProgramData").map_err(err)?).join(ROOT);
    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(err)?
        .as_secs();
    let directory = base.join(format!("backup-{timestamp}"));
    let export = directory.join("asus");
    fs::create_dir_all(&export).map_err(err)?;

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
    let body = fs::read_to_string(&inf).map_err(err)?;
    if !body.to_ascii_uppercase().contains(&ID.to_ascii_uppercase()) {
        return Err("Exported INF does not match DGX.".into());
    }

    fs::write(
        directory.join("manifest.txt"),
        format!("original_inf={}\nbackup_inf={}\n", current.0, inf.display()),
    )
    .map_err(err)?;
    fs::write(directory.join("restore-from-winre.cmd"), WINRE_SCRIPT).map_err(err)?;
    Ok(directory)
}

fn restore_latest() -> Result<(), String> {
    admin()?;
    let base = PathBuf::from(env::var("ProgramData").map_err(err)?).join(ROOT);
    let mut directories: Vec<PathBuf> = fs::read_dir(base)
        .map_err(err)?
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.join("manifest.txt").is_file())
        .collect();
    directories.sort();
    restore(&directories.pop().ok_or("No ASUS backup found")?)
}

fn restore(directory: &Path) -> Result<(), String> {
    let manifest = fs::read_to_string(directory.join("manifest.txt")).map_err(err)?;
    let value = |key: &str| {
        manifest
            .lines()
            .find_map(|line| line.strip_prefix(&format!("{key}=")).map(str::to_string))
    };
    let original_inf = value("original_inf").ok_or("Manifest missing original INF")?;
    let saved_inf = value("backup_inf").ok_or("Manifest missing backup INF")?;
    let staged_inf = value("experimental_inf");
    let current = driver()?;

    if current.0.eq_ignore_ascii_case(&original_inf)
        && current.1.to_ascii_lowercase().contains("asus")
    {
        if let Some(staged_inf) = &staged_inf {
            let _ = Command::new("pnputil.exe")
                .args(["/delete-driver", staged_inf])
                .output();
        }
        println!("ASUS driver already active.");
        return Ok(());
    }
    if !current.1.to_ascii_lowercase().contains("code34") {
        return Err("Active provider is not code34; refusing to remove any driver.".into());
    }
    let staged_inf = staged_inf.ok_or("Recovery manifest has no staged experimental INF.")?;
    if !current.0.eq_ignore_ascii_case(&staged_inf) {
        return Err(
            "Active code34 INF differs from the recorded package; refusing to remove it.".into(),
        );
    }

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
    if !remove.status.success() {
        return Err("Could not remove our package; ASUS package untouched.".into());
    }

    let add = Command::new("pnputil.exe")
        .args(["/add-driver", &saved_inf, "/install"])
        .output()
        .map_err(err)?;
    show(&add);
    if !add.status.success() {
        return Err(format!(
            "ASUS backup remains at {}. Windows did not restore it.",
            directory.display()
        ));
    }

    let _ = Command::new("pnputil.exe").args(["/scan-devices"]).output();
    let verify = driver()?;
    if !verify.1.to_ascii_lowercase().contains("asus")
        || !verify.0.eq_ignore_ascii_case(&original_inf)
    {
        return Err("The exact original ASUS package could not be verified; retain backup for offline recovery.".into());
    }
    println!("ASUS driver restored and verified: {}", verify.0);
    Ok(())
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
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-Command",
            command,
        ])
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
        .find(|token| {
            let lower = token.to_ascii_lowercase();
            lower.starts_with("oem")
                && lower.ends_with(".inf")
                && lower.len() > 7
                && lower[3..lower.len() - 4]
                    .chars()
                    .all(|character| character.is_ascii_digit())
        })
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
