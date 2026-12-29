fn main() {
    println!("cargo:rerun-if-changed=assets/sona.ico");
    println!("cargo:rerun-if-changed=assets/sona.rc");

    #[cfg(target_os = "windows")]
    embed_windows_icon();
}

#[cfg(target_os = "windows")]
fn embed_windows_icon() {
    use std::path::{Path, PathBuf};
    use std::process::Command;

    let out_dir = match std::env::var_os("OUT_DIR") {
        Some(dir) => PathBuf::from(dir),
        None => return,
    };
    let res_path = out_dir.join("sona.res");
    let rc_path = Path::new("assets").join("sona.rc");
    if !rc_path.exists() {
        return;
    }

    // Prefer Microsoft Windows SDK rc.exe for MSVC targets.
    if let Some(rc_exe) = find_windows_sdk_rc() {
        let status = Command::new(rc_exe)
            .arg("/nologo")
            .arg("/fo")
            .arg(&res_path)
            .arg(&rc_path)
            .status();
        if matches!(status, Ok(s) if s.success()) && res_path.exists() {
            println!("cargo:rustc-link-arg-bin=sona={}", res_path.display());
            println!("cargo:rustc-link-arg-bin=sona-setup={}", res_path.display());
            return;
        }
    }

    // Fallback to windres if available on PATH.
    let status = Command::new("windres")
        .arg(&rc_path)
        .arg("-O")
        .arg("coff")
        .arg("-o")
        .arg(&res_path)
        .status();
    if matches!(status, Ok(s) if s.success()) && res_path.exists() {
        println!("cargo:rustc-link-arg-bin=sona={}", res_path.display());
        println!("cargo:rustc-link-arg-bin=sona-setup={}", res_path.display());
    }
}

#[cfg(target_os = "windows")]
fn find_windows_sdk_rc() -> Option<std::path::PathBuf> {
    use std::path::PathBuf;

    if let Ok(output) = std::process::Command::new("where").arg("rc.exe").output()
        && output.status.success()
    {
        let first = String::from_utf8_lossy(&output.stdout)
            .lines()
            .next()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(PathBuf::from);
        if let Some(p) = first
            && p.exists()
        {
            return Some(p);
        }
    }

    let kits_bin = PathBuf::from(r"C:\Program Files (x86)\Windows Kits\10\bin");
    let entries = std::fs::read_dir(kits_bin).ok()?;
    let mut versions: Vec<PathBuf> = entries
        .filter_map(|e| e.ok().map(|de| de.path()))
        .filter(|p| p.is_dir())
        .collect();
    versions.sort();
    for ver in versions.into_iter().rev() {
        let candidate = ver.join("x64").join("rc.exe");
        if candidate.exists() {
            return Some(candidate);
        }
    }
    None
}
