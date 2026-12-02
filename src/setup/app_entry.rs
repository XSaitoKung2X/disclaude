//! The entry that starts disclaude like an app: a desktop entry on Linux, a small `.app` bundle on
//! macOS and a Start menu shortcut on Windows. Each one runs `disclaude app`.

use std::path::{Path, PathBuf};

use anyhow::Result;

#[allow(dead_code)]
const ICON_PNG: &[u8] = include_bytes!("../../assets/mascot/avatar/avatar-512.png");

pub fn app_desktop_entry(exe: &Path) -> String {
    format!(
        "[Desktop Entry]\nType=Application\nName=disclaude\nComment={}\nExec={}\nIcon=disclaude\n\
         Terminal=false\nCategories=Utility;\nStartupNotify=false\n",
        super::autostart::DESCRIPTION,
        super::autostart::desktop_exec(exe, "app")
    )
}

/// An `.icns` file with a single 512 px PNG (type `ic09`).
pub fn icns(png: &[u8]) -> Vec<u8> {
    let entry_len = (8 + png.len()) as u32;
    let mut out = Vec::with_capacity(16 + png.len());
    out.extend_from_slice(b"icns");
    out.extend_from_slice(&(8 + entry_len).to_be_bytes());
    out.extend_from_slice(b"ic09");
    out.extend_from_slice(&entry_len.to_be_bytes());
    out.extend_from_slice(png);
    out
}

pub fn shell_single_quote(text: &str) -> String {
    format!("'{}'", text.replace('\'', r"'\''"))
}

pub fn app_launcher_script(exe: &Path) -> String {
    format!(
        "#!/bin/sh\nexec {} app\n",
        shell_single_quote(&exe.display().to_string())
    )
}

pub fn app_info_plist() -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key>
  <string>disclaude</string>
  <key>CFBundleDisplayName</key>
  <string>disclaude</string>
  <key>CFBundleIdentifier</key>
  <string>io.github.xsaitokung2x.disclaude.app</string>
  <key>CFBundleExecutable</key>
  <string>disclaude</string>
  <key>CFBundleIconFile</key>
  <string>disclaude</string>
  <key>CFBundlePackageType</key>
  <string>APPL</string>
  <key>CFBundleShortVersionString</key>
  <string>{}</string>
  <key>LSUIElement</key>
  <true/>
</dict>
</plist>
"#,
        crate::VERSION
    )
}

#[cfg(target_os = "linux")]
mod platform {
    use anyhow::Context;

    use super::*;
    use crate::core::fsutil;

    pub const PACKAGE_DESKTOP: &str = "/usr/share/applications/disclaude.desktop";

    fn package_desktop() -> PathBuf {
        crate::core::paths::env_path("DISCLAUDE_PACKAGE_DESKTOP").unwrap_or_else(|| PACKAGE_DESKTOP.into())
    }

    fn data_home() -> Option<PathBuf> {
        directories::BaseDirs::new().map(|b| b.data_dir().to_path_buf())
    }

    fn desktop_file() -> Option<PathBuf> {
        data_home().map(|d| d.join("applications").join("disclaude.desktop"))
    }

    fn icon_file() -> Option<PathBuf> {
        data_home().map(|d| d.join("icons/hicolor/512x512/apps/disclaude.png"))
    }

    fn write_if_changed(path: &Path, bytes: &[u8]) -> Result<bool> {
        if std::fs::read(path).ok().as_deref() == Some(bytes) {
            return Ok(false);
        }
        std::fs::create_dir_all(path.parent().context("invalid path")?)?;
        fsutil::write_atomic(path, bytes, false)?;
        Ok(true)
    }

    pub fn install(exe: &Path) -> Result<Vec<String>> {
        if package_desktop().exists() {
            let mut done = uninstall()?;
            if !done.is_empty() {
                done.push("the package provides the app menu entry".to_string());
            }
            return Ok(done);
        }
        let desktop = desktop_file().context("cannot determine ~/.local/share")?;
        let icon = icon_file().context("cannot determine ~/.local/share")?;
        let icon_changed = write_if_changed(&icon, ICON_PNG)?;
        let entry_changed = write_if_changed(&desktop, app_desktop_entry(exe).as_bytes())?;
        Ok(if icon_changed || entry_changed {
            vec![format!("added disclaude to the app menu ({})", desktop.display())]
        } else {
            Vec::new()
        })
    }

    pub fn uninstall() -> Result<Vec<String>> {
        let mut done = Vec::new();
        for path in [desktop_file(), icon_file()].into_iter().flatten() {
            if path.exists() {
                std::fs::remove_file(&path)?;
                done.push(format!("removed {}", path.display()));
            }
        }
        Ok(done)
    }

    pub fn installed() -> Option<PathBuf> {
        desktop_file()
            .filter(|d| d.exists())
            .or_else(|| Some(package_desktop()).filter(|d| d.exists()))
    }
}

#[cfg(target_os = "macos")]
mod platform {
    use anyhow::Context;

    use super::*;
    use crate::core::fsutil;

    fn bundle() -> Option<PathBuf> {
        crate::core::paths::home_dir().map(|h| h.join("Applications").join("disclaude.app"))
    }

    pub fn install(exe: &Path) -> Result<Vec<String>> {
        use std::os::unix::fs::PermissionsExt;
        let app = bundle().context("cannot determine the home directory")?;
        let contents = app.join("Contents");
        let files: [(PathBuf, Vec<u8>); 3] = [
            (contents.join("Info.plist"), app_info_plist().into_bytes()),
            (
                contents.join("MacOS").join("disclaude"),
                app_launcher_script(exe).into_bytes(),
            ),
            (contents.join("Resources").join("disclaude.icns"), icns(ICON_PNG)),
        ];
        let mut changed = false;
        for (path, bytes) in &files {
            if std::fs::read(path).ok().as_deref() == Some(bytes.as_slice()) {
                continue;
            }
            std::fs::create_dir_all(path.parent().context("invalid path")?)?;
            fsutil::write_atomic(path, bytes, false)?;
            changed = true;
        }
        std::fs::set_permissions(&files[1].0, std::fs::Permissions::from_mode(0o755))?;
        Ok(if changed {
            vec![format!("added {}", app.display())]
        } else {
            Vec::new()
        })
    }

    pub fn uninstall() -> Result<Vec<String>> {
        match bundle().filter(|b| b.join("Contents/Info.plist").exists()) {
            Some(app) => {
                std::fs::remove_dir_all(&app)?;
                Ok(vec![format!("removed {}", app.display())])
            }
            None => Ok(Vec::new()),
        }
    }

    pub fn installed() -> Option<PathBuf> {
        bundle().filter(|b| b.join("Contents/Info.plist").exists())
    }
}

#[cfg(windows)]
mod platform {
    use anyhow::{Context, anyhow};

    use super::*;

    fn shortcut() -> Option<PathBuf> {
        directories::BaseDirs::new().map(|b| {
            b.config_dir()
                .join(r"Microsoft\Windows\Start Menu\Programs")
                .join("disclaude.lnk")
        })
    }

    pub fn install(exe: &Path) -> Result<Vec<String>> {
        let path = shortcut().context("cannot determine the Start menu folder")?;
        let launcher = super::super::autostart::windows_launcher(exe);
        let mut link = mslnk::ShellLink::new(&launcher).map_err(|e| anyhow!("{e:?}"))?;
        link.set_arguments(Some("app".to_string()));
        link.set_name(Some(super::super::autostart::DESCRIPTION.to_string()));
        link.set_icon_location(Some(exe.display().to_string()));
        let existed = path.exists();
        std::fs::create_dir_all(path.parent().context("invalid shortcut path")?)?;
        link.create_lnk(&path).map_err(|e| anyhow!("{e:?}"))?;
        Ok(if existed {
            Vec::new()
        } else {
            vec![format!("added disclaude to the Start menu ({})", path.display())]
        })
    }

    pub fn uninstall() -> Result<Vec<String>> {
        match shortcut().filter(|p| p.exists()) {
            Some(path) => {
                std::fs::remove_file(&path)?;
                Ok(vec![format!("removed {}", path.display())])
            }
            None => Ok(Vec::new()),
        }
    }

    pub fn installed() -> Option<PathBuf> {
        shortcut().filter(|p| p.exists())
    }
}

#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
mod platform {
    use super::*;

    pub fn install(_exe: &Path) -> Result<Vec<String>> {
        Ok(Vec::new())
    }

    pub fn uninstall() -> Result<Vec<String>> {
        Ok(Vec::new())
    }

    pub fn installed() -> Option<PathBuf> {
        None
    }
}

pub fn install(exe: &Path) -> Result<Vec<String>> {
    platform::install(exe)
}

pub fn uninstall() -> Result<Vec<String>> {
    platform::uninstall()
}

pub fn installed() -> Option<PathBuf> {
    platform::installed()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn desktop_entry_runs_the_app_command() {
        let entry = app_desktop_entry(Path::new("/opt/my apps/disclaude"));
        assert!(entry.contains(r#"Exec="/opt/my apps/disclaude" app"#), "{entry}");
        assert!(entry.contains("Icon=disclaude"));
        assert!(!entry.contains("NoDisplay"));
    }

    #[test]
    fn icns_wraps_the_png() {
        let png = b"\x89PNGdata";
        let file = icns(png);
        assert_eq!(&file[..4], b"icns");
        assert_eq!(
            u32::from_be_bytes(file[4..8].try_into().unwrap()) as usize,
            file.len()
        );
        assert_eq!(&file[8..12], b"ic09");
        assert_eq!(&file[16..], png);
    }

    #[test]
    fn launcher_script_quotes_the_path() {
        let script = app_launcher_script(Path::new("/Users/it's me/disclaude"));
        assert_eq!(script, "#!/bin/sh\nexec '/Users/it'\\''s me/disclaude' app\n");
        assert!(app_info_plist().contains("<string>disclaude</string>"));
    }
}
