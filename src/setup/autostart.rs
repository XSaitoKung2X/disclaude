use std::path::{Path, PathBuf};

use anyhow::Result;

pub const SERVICE: &str = "disclaude.service";
pub const LAUNCH_AGENT_LABEL: &str = "io.github.xsaitokung2x.disclaude";
pub const RUN_VALUE: &str = "disclaude";
pub const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
pub const DESCRIPTION: &str = "Discord Rich Presence for Claude Code";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Kind {
    XdgAutostart(PathBuf),
    LaunchAgent(PathBuf),
    WindowsRun,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Installed {
    pub kind: Kind,
    pub binary: Option<PathBuf>,
}

impl Installed {
    pub fn describe(&self) -> String {
        match &self.kind {
            Kind::XdgAutostart(path) => format!("starts at login ({})", path.display()),
            Kind::LaunchAgent(path) => format!("starts at login ({})", path.display()),
            Kind::WindowsRun => format!("starts at login (HKCU\\{RUN_KEY}\\{RUN_VALUE})"),
        }
    }
}

/// Quotes a path for the Exec key of a desktop entry.
pub fn desktop_exec(exe: &Path, arg: &str) -> String {
    let inner: String = exe
        .display()
        .to_string()
        .chars()
        .flat_map(|c| match c {
            '"' | '`' | '$' | '\\' => vec!['\\', c],
            '%' => vec!['%', '%'],
            c => vec![c],
        })
        .collect();
    format!("\"{inner}\" {arg}").replace('\\', r"\\")
}

pub fn desktop_entry(exe: &Path) -> String {
    format!(
        "[Desktop Entry]\nType=Application\nName=disclaude\nComment={DESCRIPTION}\nExec={}\n\
         Icon=disclaude\nTerminal=false\nNoDisplay=true\nX-GNOME-Autostart-enabled=true\n",
        desktop_exec(exe, "start")
    )
}

fn xml_escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

/// Runs `disclaude start` once at login. No KeepAlive: this is a login item, not a service.
pub fn launch_agent(exe: &Path) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key>
  <string>{LAUNCH_AGENT_LABEL}</string>
  <key>ProgramArguments</key>
  <array>
    <string>{}</string>
    <string>start</string>
  </array>
  <key>RunAtLoad</key>
  <true/>
  <key>AbandonProcessGroup</key>
  <true/>
  <key>ProcessType</key>
  <string>Interactive</string>
  <key>StandardOutPath</key>
  <string>/dev/null</string>
  <key>StandardErrorPath</key>
  <string>/dev/null</string>
</dict>
</plist>
"#,
        xml_escape(&exe.display().to_string())
    )
}

pub fn run_value(launcher: &Path) -> String {
    format!("\"{}\" start", launcher.display())
}

pub fn windows_launcher(exe: &Path) -> PathBuf {
    let text = exe.display().to_string();
    match text.rfind(['\\', '/']) {
        Some(i) => PathBuf::from(format!("{}disclaudew.exe", &text[..=i])),
        None => PathBuf::from("disclaudew.exe"),
    }
}

#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub fn binary_from_desktop(text: &str) -> Option<PathBuf> {
    let exec = text.lines().find_map(|l| l.strip_prefix("Exec="))?;
    let unescaped = exec.replace(r"\\", "\\");
    super::statusline::split_command(&unescaped)
        .into_iter()
        .next()
        .map(|w| PathBuf::from(w.replace("%%", "%")))
}

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn binary_from_plist(text: &str) -> Option<PathBuf> {
    let array = text.split("<key>ProgramArguments</key>").nth(1)?;
    let first = array.split("<string>").nth(1)?.split("</string>").next()?;
    Some(PathBuf::from(
        first
            .replace("&lt;", "<")
            .replace("&gt;", ">")
            .replace("&quot;", "\"")
            .replace("&apos;", "'")
            .replace("&amp;", "&"),
    ))
}

#[cfg(target_os = "linux")]
mod platform {
    use std::process::{Command, Stdio};

    use anyhow::{Context, Result};

    use super::*;
    use crate::core::fsutil;

    pub const PACKAGE_UNIT: &str = "/usr/lib/systemd/user/disclaude.service";

    fn package_unit() -> PathBuf {
        crate::core::paths::env_path("DISCLAUDE_PACKAGE_UNIT").unwrap_or_else(|| PACKAGE_UNIT.into())
    }

    fn config_home() -> Option<PathBuf> {
        directories::BaseDirs::new().map(|b| b.config_dir().to_path_buf())
    }

    fn desktop_file() -> Option<PathBuf> {
        config_home().map(|c| c.join("autostart").join("disclaude.desktop"))
    }

    fn systemctl(args: &[&str]) -> bool {
        let bin = crate::core::paths::env_path("DISCLAUDE_SYSTEMCTL").unwrap_or_else(|| "systemctl".into());
        Command::new(&bin)
            .arg("--user")
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|s| s.success())
    }

    fn legacy_files() -> Vec<PathBuf> {
        let Some(config) = config_home() else {
            return Vec::new();
        };
        let user = config.join("systemd").join("user");
        [
            user.join(SERVICE),
            user.join("default.target.wants").join(SERVICE),
        ]
        .into_iter()
        .filter(|p| p.symlink_metadata().is_ok())
        .collect()
    }

    pub fn legacy_present() -> bool {
        !legacy_files().is_empty() || package_unit().exists()
    }

    /// Removes the systemd user service of disclaude 0.1, also when a package update already
    /// deleted the unit and only a dangling symlink is left. The caller stops the daemon first.
    pub fn migrate_legacy() -> Result<Vec<String>> {
        let files = legacy_files();
        if files.is_empty() && !package_unit().exists() {
            return Ok(Vec::new());
        }
        let mut done = Vec::new();
        if systemctl(&["disable", "--now", SERVICE]) {
            done.push(format!("disabled the old systemd user service {SERVICE}"));
        }
        for file in legacy_files() {
            std::fs::remove_file(&file).with_context(|| format!("cannot remove {}", file.display()))?;
            done.push(format!("removed {}", file.display()));
        }
        if !files.is_empty() {
            systemctl(&["daemon-reload"]);
        }
        Ok(done)
    }

    pub fn install(exe: &Path) -> Result<Vec<String>> {
        let desktop = desktop_file().context("cannot determine ~/.config")?;
        let text = desktop_entry(exe);
        if std::fs::read_to_string(&desktop).ok().as_deref() == Some(text.as_str()) {
            return Ok(Vec::new());
        }
        std::fs::create_dir_all(desktop.parent().context("invalid autostart path")?)?;
        fsutil::write_atomic(&desktop, text.as_bytes(), false)?;
        Ok(vec![format!("disclaude starts at login ({})", desktop.display())])
    }

    pub fn uninstall() -> Result<Vec<String>> {
        match desktop_file().filter(|d| d.exists()) {
            Some(desktop) => {
                std::fs::remove_file(&desktop)?;
                Ok(vec![format!(
                    "disclaude no longer starts at login (removed {})",
                    desktop.display()
                )])
            }
            None => Ok(Vec::new()),
        }
    }

    pub fn installed() -> Option<Installed> {
        let desktop = desktop_file().filter(|d| d.exists())?;
        let text = std::fs::read_to_string(&desktop).ok()?;
        Some(Installed {
            binary: binary_from_desktop(&text),
            kind: Kind::XdgAutostart(desktop),
        })
    }
}

#[cfg(target_os = "macos")]
mod platform {
    use std::process::{Command, Stdio};

    use anyhow::{Context, Result};

    use super::*;
    use crate::core::fsutil;

    fn plist() -> Option<PathBuf> {
        crate::core::paths::home_dir().map(|h| {
            h.join("Library")
                .join("LaunchAgents")
                .join(format!("{LAUNCH_AGENT_LABEL}.plist"))
        })
    }

    fn bootout() -> bool {
        let target = format!("gui/{}/{LAUNCH_AGENT_LABEL}", unsafe { libc::getuid() });
        Command::new("launchctl")
            .args(["bootout", &target])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|s| s.success())
    }

    pub fn legacy_present() -> bool {
        plist()
            .and_then(|p| std::fs::read_to_string(p).ok())
            .is_some_and(|t| t.contains("<string>daemon</string>"))
    }

    /// disclaude 0.1 loaded a LaunchAgent that ran the daemon itself. The new agent only runs
    /// `disclaude start` at login, so the old one is unloaded and rewritten by `install`.
    pub fn migrate_legacy() -> Result<Vec<String>> {
        if !legacy_present() {
            return Ok(Vec::new());
        }
        bootout();
        let path = plist().context("cannot determine the home directory")?;
        std::fs::remove_file(&path)?;
        Ok(vec![format!("removed the old LaunchAgent {}", path.display())])
    }

    pub fn install(exe: &Path) -> Result<Vec<String>> {
        let path = plist().context("cannot determine the home directory")?;
        let text = launch_agent(exe);
        if std::fs::read_to_string(&path).ok().as_deref() == Some(text.as_str()) {
            return Ok(Vec::new());
        }
        std::fs::create_dir_all(path.parent().context("invalid plist path")?)?;
        fsutil::write_atomic(&path, text.as_bytes(), false)?;
        Ok(vec![format!("disclaude starts at login ({})", path.display())])
    }

    pub fn uninstall() -> Result<Vec<String>> {
        let Some(path) = plist().filter(|p| p.exists()) else {
            return Ok(Vec::new());
        };
        bootout();
        std::fs::remove_file(&path)?;
        Ok(vec![format!(
            "disclaude no longer starts at login (removed {})",
            path.display()
        )])
    }

    pub fn installed() -> Option<Installed> {
        let path = plist().filter(|p| p.exists())?;
        let text = std::fs::read_to_string(&path).ok()?;
        Some(Installed {
            binary: binary_from_plist(&text),
            kind: Kind::LaunchAgent(path),
        })
    }
}

#[cfg(windows)]
mod platform {
    use anyhow::{Context, Result, bail};
    use winreg::RegKey;
    use winreg::enums::{HKEY_CURRENT_USER, KEY_READ, KEY_SET_VALUE};

    use super::*;

    fn key(write: bool) -> std::io::Result<RegKey> {
        let flags = if write { KEY_READ | KEY_SET_VALUE } else { KEY_READ };
        RegKey::predef(HKEY_CURRENT_USER).open_subkey_with_flags(RUN_KEY, flags)
    }

    pub fn legacy_present() -> bool {
        false
    }

    pub fn migrate_legacy() -> Result<Vec<String>> {
        Ok(Vec::new())
    }

    pub fn install(exe: &Path) -> Result<Vec<String>> {
        let launcher = windows_launcher(exe);
        if !launcher.exists() {
            bail!(
                "{} is missing, it starts disclaude without a console window. Reinstall disclaude.",
                launcher.display()
            );
        }
        let value = run_value(&launcher);
        let run = match key(true) {
            Ok(key) => key,
            Err(_) => {
                RegKey::predef(HKEY_CURRENT_USER)
                    .create_subkey(RUN_KEY)
                    .context("cannot open the Run key")?
                    .0
            }
        };
        let current: Option<String> = run.get_value(RUN_VALUE).ok();
        if current.as_deref() == Some(value.as_str()) {
            return Ok(Vec::new());
        }
        run.set_value(RUN_VALUE, &value)
            .context("cannot write the Run entry")?;
        Ok(vec![format!(
            "disclaude starts at login (HKCU\\{RUN_KEY}\\{RUN_VALUE})"
        )])
    }

    pub fn uninstall() -> Result<Vec<String>> {
        let Ok(run) = key(true) else { return Ok(Vec::new()) };
        if run.get_value::<String, _>(RUN_VALUE).is_err() {
            return Ok(Vec::new());
        }
        run.delete_value(RUN_VALUE)
            .context("cannot remove the Run entry")?;
        Ok(vec![format!(
            "disclaude no longer starts at login (removed HKCU\\{RUN_KEY}\\{RUN_VALUE})"
        )])
    }

    pub fn installed() -> Option<Installed> {
        let value: String = key(false).ok()?.get_value(RUN_VALUE).ok()?;
        Some(Installed {
            kind: Kind::WindowsRun,
            binary: super::super::statusline::split_command(&value)
                .into_iter()
                .next()
                .map(PathBuf::from),
        })
    }
}

#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
mod platform {
    use super::*;

    pub fn legacy_present() -> bool {
        false
    }

    pub fn migrate_legacy() -> Result<Vec<String>> {
        Ok(Vec::new())
    }

    pub fn install(_exe: &Path) -> Result<Vec<String>> {
        anyhow::bail!("autostart is not supported on this platform")
    }

    pub fn uninstall() -> Result<Vec<String>> {
        Ok(Vec::new())
    }

    pub fn installed() -> Option<Installed> {
        None
    }
}

pub fn install(exe: &Path) -> Result<Vec<String>> {
    platform::install(exe)
}

pub fn uninstall() -> Result<Vec<String>> {
    platform::uninstall()
}

pub fn installed() -> Option<Installed> {
    platform::installed()
}

/// True when a service-style autostart of disclaude 0.1 is still set up.
pub fn legacy_present() -> bool {
    platform::legacy_present()
}

pub fn migrate_legacy() -> Result<Vec<String>> {
    platform::migrate_legacy()
}

#[cfg(test)]
mod tests {
    use super::*;

    const ODD: &str = "/home/a b/it's \"$HOME\" 100%/disclaude";

    #[test]
    fn desktop_entry_quotes_and_round_trips_the_path() {
        let entry = desktop_entry(Path::new(ODD));
        assert!(entry.contains(r#"Exec="/home/a b/it's \\"\\$HOME\\" 100%%/disclaude" start"#));
        assert_eq!(binary_from_desktop(&entry).unwrap(), PathBuf::from(ODD));
    }

    #[test]
    fn launch_agent_escapes_xml_and_is_no_service() {
        let plist = launch_agent(Path::new("/Users/a&b/<x>/disclaude"));
        assert!(plist.contains("<string>/Users/a&amp;b/&lt;x&gt;/disclaude</string>"));
        assert!(plist.contains("<string>start</string>"));
        assert!(!plist.contains("KeepAlive"));
        assert_eq!(
            binary_from_plist(&plist).unwrap(),
            PathBuf::from("/Users/a&b/<x>/disclaude")
        );
    }

    #[test]
    fn run_value_is_quoted_for_paths_with_spaces() {
        let exe = Path::new(r"C:\Users\Jo Doe\AppData\Local\disclaude\disclaude.exe");
        let value = run_value(&windows_launcher(exe));
        assert_eq!(
            value,
            r#""C:\Users\Jo Doe\AppData\Local\disclaude\disclaudew.exe" start"#
        );
    }
}
