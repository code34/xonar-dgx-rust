use std::{env, fs, path::{Path, PathBuf}, process::Command, time::{SystemTime, UNIX_EPOCH}};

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
    if !cfg!(windows) { eprintln!("Windows x64 only"); std::process::exit(2); }
    let a: Vec<String> = env::args().skip(1).collect();
    let r = match a.first().map(String::as_str) {
        Some("status") => status(),
        Some("backup") => backup().map(|p| println!("Backup: {}", p.display())),
        Some("install") if a.len() == 2 => install(Path::new(&a[1])),
        Some("restore") => restore_latest(),
        _ => { println!("XonarDgxInstaller [status | backup | install <inf> | restore]"); Ok(()) }
    };
    if let Err(e) = r { eprintln!("ERROR: {e}"); std::process::exit(1); }
}

fn status() -> Result<(), String> {
    admin()?;
    println!("{}", ps(&format!("Get-CimInstance Win32_PnPSignedDriver | Where-Object {{$_.DeviceID -like '{}*'}} | Format-List DeviceName,DeviceID,InfName,DriverProviderName,DriverVersion,IsSigned | Out-String", ID))?);
    Ok(())
}

fn install(inf: &Path) -> Result<(), String> {
    admin()?;
    let current = driver()?;
    if !current.1.to_ascii_lowercase().contains("asus") || current.2 != "True" {
        return Err("A signed ASUS driver must be active before installation. No changes made.".into());
    }
    let inf = inf.canonicalize().map_err(err)?;
    let data = fs::read_to_string(&inf).map_err(err)?;
    if !data.to_ascii_uppercase().contains(&ID.to_ascii_uppercase()) {
        return Err("INF does not match the exact Xonar DGX hardware ID.".into());
    }
    let cat = data.lines().find_map(|l| {
        if l.trim().to_ascii_lowercase().starts_with("catalogfile=") {
            l.split_once('=').map(|(_, v)| v.trim().trim_matches('"').to_string())
        } else { None }
    }).ok_or("INF CatalogFile entry missing")?;
    let cat = inf.parent().ok_or("Invalid INF path")?.join(cat);
    if !cat.is_file() { return Err("Catalog file missing; package is not installable.".into()); }
    let sig = ps(&format!("(Get-AuthenticodeSignature -LiteralPath '{}').Status", cat.display().to_string().replace("'", "''")))?;
    if sig.trim() != "Valid" {
        return Err(format!("Catalog signature is {}. Installation refused. No test mode or Secure Boot changes.", sig.trim()));
    }

    let backup = backup()?;
    println!("Verified ASUS backup: {}", backup.display());
    let out = Command::new("pnputil.exe").args(["/add-driver", inf.to_str().ok_or("Bad INF path")?, "/install"]).output().map_err(err)?;
    show(&out);
    if !out.status.success() {
        restore(&backup)?;
        return Err("Windows rejected package; ASUS driver restored.".into());
    }
    let after = driver()?;
    if !after.1.to_ascii_lowercase().contains("code34") || after.0 == current.0 {
        restore(&backup)?;
        return Err("Experimental driver binding not verified; ASUS restoration attempted.".into());
    }
    let manifest_path = backup.join("manifest.txt");
    let mut manifest = fs::read_to_string(&manifest_path).map_err(err)?;
    manifest.push_str(&format!("experimental_inf={}\n", after.0));
    fs::write(&manifest_path, manifest).map_err(err)?;
    println!("Experimental package is bound. Keep the recovery backup.");
    Ok(())
}

fn backup() -> Result<PathBuf, String> {
    admin()?;
    let d = driver()?;
    if !d.1.to_ascii_lowercase().contains("asus") || d.2 != "True" {
        return Err("Refusing backup: active driver is not the signed ASUS package.".into());
    }
    let base = PathBuf::from(env::var("ProgramData").map_err(err)?).join(ROOT);
    let stamp = SystemTime::now().duration_since(UNIX_EPOCH).map_err(err)?.as_secs();
    let dir = base.join(format!("backup-{stamp}"));
    let export = dir.join("asus");
    fs::create_dir_all(&export).map_err(err)?;
    let out = Command::new("pnputil.exe").args(["/export-driver", &d.0, export.to_str().ok_or("Bad backup path")?]).output().map_err(err)?;
    show(&out);
    if !out.status.success() { return Err("pnputil could not export ASUS driver.".into()); }
    let inf = find_inf(&export).ok_or("Export contains no INF")?;
    let body = fs::read_to_string(&inf).map_err(err)?;
    if !body.to_ascii_uppercase().contains(&ID.to_ascii_uppercase()) { return Err("Exported INF does not match DGX.".into()); }
    fs::write(dir.join("manifest.txt"), format!("original_inf={}\nbackup_inf={}\n", d.0, inf.display())).map_err(err)?;
    fs::write(dir.join("restore-from-winre.cmd"), WINRE_SCRIPT).map_err(err)?;
    Ok(dir)
}

fn restore_latest() -> Result<(), String> {
    admin()?;
    let base = PathBuf::from(env::var("ProgramData").map_err(err)?).join(ROOT);
    let mut dirs: Vec<PathBuf> = fs::read_dir(base).map_err(err)?.filter_map(Result::ok).map(|e| e.path()).filter(|p| p.join("manifest.txt").is_file()).collect();
    dirs.sort();
    restore(&dirs.pop().ok_or("No ASUS backup found")?)
}

fn restore(dir: &Path) -> Result<(), String> {
    let m = fs::read_to_string(dir.join("manifest.txt")).map_err(err)?;
    let val = |k: &str| m.lines().find_map(|l| l.strip_prefix(&format!("{k}=")).map(str::to_string));
    let original = val("original_inf").ok_or("Manifest missing original INF")?;
    let saved = val("backup_inf").ok_or("Manifest missing backup INF")?;
    let now = driver()?;
    if now.0.eq_ignore_ascii_case(&original) && now.1.to_ascii_lowercase().contains("asus") {
        println!("ASUS driver already active."); return Ok(());
    }
    if !now.1.to_ascii_lowercase().contains("code34") {
        return Err("Active provider is not code34; refusing to remove any driver.".into());
    }
    let del = Command::new("pnputil.exe").args(["/delete-driver", &now.0, "/uninstall"]).output().map_err(err)?;
    show(&del);
    if !del.status.success() { return Err("Could not remove our package; ASUS package untouched.".into()); }
    let add = Command::new("pnputil.exe").args(["/add-driver", &saved, "/install"]).output().map_err(err)?;
    show(&add);
    if !add.status.success() { return Err(format!("ASUS backup remains at {}. Windows did not restore it.", dir.display())); }
    let _ = Command::new("pnputil.exe").args(["/scan-devices"]).output();
    let verify = driver()?;
    if !verify.1.to_ascii_lowercase().contains("asus") { return Err("Restore could not be verified; retain backup for offline recovery.".into()); }
    println!("ASUS driver restored and verified: {}", verify.0);
    Ok(())
}

fn driver() -> Result<(String,String,String),String> {
    let s = ps(&format!("$a=@(Get-CimInstance Win32_PnPSignedDriver | Where-Object {{$_.DeviceID -like '{}*'}}); if ($a.Count -ne 1) {{ exit 7 }}; $d=$a[0]; Write-Output ($d.InfName + '|' + $d.DriverProviderName + '|' + $d.IsSigned)", ID))?;
    let f: Vec<&str> = s.trim().split('|').collect();
    if f.len()!=3 { return Err(format!("Could not parse driver information: {s}")); }
    Ok((f[0].into(),f[1].into(),f[2].into()))
}
fn admin() -> Result<(),String> {
    if ps("[Security.Principal.WindowsPrincipal]::new([Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)")?.trim()=="True" { Ok(()) } else { Err("Run as Administrator.".into()) }
}
fn ps(s:&str)->Result<String,String> {
    let o=Command::new("powershell.exe").args(["-NoProfile","-NonInteractive","-ExecutionPolicy","Bypass","-Command",s]).output().map_err(err)?;
    if !o.status.success(){return Err(String::from_utf8_lossy(&o.stderr).into_owned());}
    Ok(String::from_utf8_lossy(&o.stdout).trim().into())
}
fn find_inf(p:&Path)->Option<PathBuf>{
    for e in fs::read_dir(p).ok()?.flatten(){let q=e.path();if q.is_dir(){if let Some(x)=find_inf(&q){return Some(x)}}else if q.extension().is_some_and(|x|x.eq_ignore_ascii_case("inf")){return Some(q)}}
    None
}
fn show(o:&std::process::Output){print!("{}",String::from_utf8_lossy(&o.stdout));eprint!("{}",String::from_utf8_lossy(&o.stderr));}
fn err(e:impl std::fmt::Display)->String{e.to_string()}
