use crate::error::UpdateError;
use crate::pending::PendingUpdate;
use crate::verify::verify_artifact;
use std::path::Path;
#[cfg(any(target_os = "macos", target_os = "linux"))]
use std::path::PathBuf;

pub const UPDATED_ARG: &str = "--updated";

pub fn launch_and_quit(
    pending: &PendingUpdate,
    artifact: &Path,
    bytes: &[u8],
    public_key: &str,
) -> Result<(), UpdateError> {
    verify_artifact(bytes, &pending.signature, public_key, &pending.version)?;
    if !artifact.exists() {
        return Err(UpdateError::message("downloaded update is missing"));
    }
    start_installer(artifact)?;
    std::process::exit(0);
}

fn start_installer(artifact: &Path) -> Result<(), UpdateError> {
    #[cfg(target_os = "windows")]
    {
        windows_install(artifact)
    }
    #[cfg(target_os = "macos")]
    {
        macos_install(artifact)
    }
    #[cfg(target_os = "linux")]
    {
        linux_install(artifact)
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
    {
        let _ = artifact;
        Err(UpdateError::UnsupportedPlatform)
    }
}

#[cfg(target_os = "windows")]
fn windows_install(artifact: &Path) -> Result<(), UpdateError> {
    use std::os::windows::process::CommandExt;
    use std::path::PathBuf;

    // CREATE_NO_WINDOW hides the helper console. CREATE_BREAKAWAY_FROM_JOB keeps the
    // helper alive after Ace exits when it was launched inside a job object.
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    const CREATE_BREAKAWAY_FROM_JOB: u32 = 0x0100_0000;

    let exe = std::env::current_exe()?;
    let helper: PathBuf = artifact
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .join("install-and-relaunch.cmd");
    let pid = std::process::id();
    let script = format!(
        concat!(
            "@echo off\r\n",
            "setlocal\r\n",
            ":wait\r\n",
            "tasklist /FI \"PID eq {pid}\" | find \"{pid}\" >nul\r\n",
            "if not errorlevel 1 (\r\n",
            "  timeout /t 1 /nobreak >nul\r\n",
            "  goto wait\r\n",
            ")\r\n",
            "\"{installer}\" /S\r\n",
            "if errorlevel 1 exit /b 1\r\n",
            "start \"\" \"{app}\" {updated}\r\n",
        ),
        pid = pid,
        installer = artifact.display(),
        app = exe.display(),
        updated = UPDATED_ARG,
    );
    std::fs::write(&helper, script)
        .map_err(|err| UpdateError::message(format!("failed to write installer helper: {err}")))?;
    std::process::Command::new("cmd")
        .args(["/C", &helper.to_string_lossy()])
        .creation_flags(CREATE_NO_WINDOW | CREATE_BREAKAWAY_FROM_JOB)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map_err(|err| UpdateError::message(format!("failed to start installer: {err}")))?;
    Ok(())
}

#[cfg(target_os = "macos")]
fn macos_install(artifact: &Path) -> Result<(), UpdateError> {
    let app = current_app_bundle().ok_or_else(|| {
        UpdateError::message("Ace must be running from Ace.app to install an update")
    })?;
    let stage = artifact
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .join("ace-update-stage");
    let _ = std::fs::remove_dir_all(&stage);
    std::fs::create_dir_all(&stage)?;
    let status = std::process::Command::new("tar")
        .args(["-xzf"])
        .arg(artifact)
        .current_dir(&stage)
        .status()?;
    if !status.success() {
        return Err(UpdateError::message("failed to unpack the macOS update"));
    }
    let unpacked = find_app_bundle(&stage).ok_or_else(|| {
        UpdateError::message("the update archive did not contain Ace.app")
    })?;
    let pid = std::process::id();
    let script = format!(
        "#!/bin/bash\nset -e\nwhile kill -0 {pid} 2>/dev/null; do sleep 0.2; done\nrm -rf \"{dst}\"\n/usr/bin/ditto \"{src}\" \"{dst}\"\nopen \"{dst}\" --args {UPDATED_ARG}\n",
        dst = app.display(),
        src = unpacked.display(),
    );
    let helper = stage.join("install-and-relaunch.sh");
    std::fs::write(&helper, script)?;
    use std::os::unix::fs::PermissionsExt;
    let mut perms = std::fs::metadata(&helper)?.permissions();
    perms.set_mode(0o755);
    std::fs::set_permissions(&helper, perms)?;
    std::process::Command::new(&helper)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()?;
    Ok(())
}

#[cfg(target_os = "macos")]
fn current_app_bundle() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    for ancestor in exe.ancestors() {
        if ancestor.extension().is_some_and(|ext| ext == "app") {
            return Some(ancestor.to_path_buf());
        }
    }
    None
}

#[cfg(target_os = "macos")]
fn find_app_bundle(dir: &Path) -> Option<PathBuf> {
    for entry in std::fs::read_dir(dir).ok()?.flatten() {
        let path = entry.path();
        if path.extension().is_some_and(|ext| ext == "app") {
            return Some(path);
        }
        if path.is_dir() {
            if let Some(found) = find_app_bundle(&path) {
                return Some(found);
            }
        }
    }
    None
}

#[cfg(target_os = "linux")]
fn linux_install(artifact: &Path) -> Result<(), UpdateError> {
    use std::os::unix::fs::PermissionsExt;
    let target = std::env::var_os("APPIMAGE")
        .map(PathBuf::from)
        .or_else(|| std::env::current_exe().ok())
        .ok_or_else(|| UpdateError::message("cannot locate the running AppImage"))?;
    let mut perms = std::fs::metadata(artifact)?.permissions();
    perms.set_mode(0o755);
    std::fs::set_permissions(artifact, perms)?;
    let pid = std::process::id();
    let helper = artifact
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .join("install-and-relaunch.sh");
    let script = format!(
        "#!/bin/bash\nset -e\nwhile kill -0 {pid} 2>/dev/null; do sleep 0.2; done\nmv \"{src}\" \"{dst}\"\nchmod +x \"{dst}\"\n\"{dst}\" {UPDATED_ARG}\n",
        src = artifact.display(),
        dst = target.display(),
    );
    std::fs::write(&helper, script)?;
    let mut perms = std::fs::metadata(&helper)?.permissions();
    perms.set_mode(0o755);
    std::fs::set_permissions(&helper, perms)?;
    std::process::Command::new(&helper)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()?;
    Ok(())
}
