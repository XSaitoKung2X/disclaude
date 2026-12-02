use std::path::{Path, PathBuf};

use anyhow::Result;

pub const SERVICE: &str = "disclaude.service";
pub const LAUNCH_AGENT_LABEL: &str = "io.github.xsaitokung2x.disclaude";
pub const RUN_VALUE: &str = "disclaude";
const DESCRIPTION: &str = "disclaude - Discord Rich Presence for Claude Code";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Kind {
    SystemdPackage,
    SystemdUser(PathBuf),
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
            Kind::SystemdPackage => format!("systemd user service ({SERVICE} from the package)"),
            Kind::SystemdUser(path) => format!("systemd user service ({})", path.display()),
            Kind::XdgAutostart(path) => format!("XDG autostart entry ({})", path.display()),
            Kind::LaunchAgent(path) => format!("LaunchAgent ({})", path.display()),
            Kind::WindowsRun => format!("Run entry HKCU\\{RUN_KEY}\\{RUN_VALUE}"),
        }
    }
}

pub const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";

pub fn systemd_escape(word: &str) -> String {
    let escaped = word
        .replace('\\', r"\\")
        .replace('"', "\\\"")
        .replace('%', "%%")
        .replace('$', "$$");
    format!("\"{escaped}\"")
}

pub fn systemd_unit(exe: &Path) -> String {
    format!(
        "[Unit]\nDescription={DESCRIPTION}\nDocumentation=https://github.com/XSaitoKung2X/disclaude\n\n\
         [Service]\nType=simple\nExecStart={} daemon\nRestart=on-failure\nRestartSec=5\n\
         SuccessExitStatus=3\nRestartPreventExitStatus=3\n\n[Install]\nWantedBy=default.target\n",
        systemd_escape(&exe.display().to_string())
    )
}

pub fn desktop_entry(exe: &Path) -> String {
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
    let exec = format!("\"{inner}\" daemon").replace('\\', r"\\");
    format!(
        "[Desktop Entry]\nType=Application\nName=disclaude\nComment={DESCRIPTION}\nExec={exec}\n\
         Terminal=false\nNoDisplay=true\nX-GNOME-Autostart-enabled=true\n"
    )
}

fn xml_escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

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
    <string>daemon</string>
  </array>
  <key>RunAtLoad</key>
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
    format!("\"{}\"", launcher.display())
}

pub fn windows_launcher(exe: &Path) -> PathBuf {
    let text = exe.display().to_string();
    match text.rfind(['\\', '/']) {
        Some(i) => PathBuf::from(format!("{}disclaudew.exe", &text[..=i])),
        None => PathBuf::from("disclaudew.exe"),
    }
}

#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub fn binary_from_unit(text: &str) -> Option<PathBuf> {
    let line = text.lines().find_map(|l| l.trim().strip_prefix("ExecStart="))?;
    let first = line.trim_start_matches(['-', '@', '+', '!', ':']);
    let words = super::statusline::split_command(first);
    words
        .into_iter()
        .next()
        .map(|w| PathBuf::from(w.replace("%%", "%").replace("$$", "$")))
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

    use anyhow::{Context, Result, bail};

    use super::*;
    use crate::core::fsutil;

    pub const PACKAGE_UNIT: &str = "/usr/lib/systemd/user/disclaude.service";

    fn package_unit() -> PathBuf {
        crate::core::paths::env_path("DISCLAUDE_PACKAGE_UNIT").unwrap_or_else(|| PACKAGE_UNIT.into())
    }

    fn config_home() -> Option<PathBuf> {
        directories::BaseDirs::new().map(|b| b.config_dir().to_path_buf())
    }

    fn user_unit() -> Option<PathBuf> {
        config_home().map(|c| c.join("systemd").join("user").join(SERVICE))
    }

    fn desktop_file() -> Option<PathBuf> {
        config_home().map(|c| c.join("autostart").join("disclaude.desktop"))
    }

    fn systemctl(args: &[&str]) -> Result<()> {
        let bin = crate::core::paths::env_path("DISCLAUDE_SYSTEMCTL").unwrap_or_else(|| "systemctl".into());
        let status = Command::new(&bin)
            .arg("--user")
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .context("cannot run systemctl")?;
        if !status.success() {
            bail!("`systemctl --user {}` failed", args.join(" "));
        }
        Ok(())
    }

    fn systemd_available() -> bool {
        systemctl(&["show-environment"]).is_ok()
    }

    pub fn manages_daemon() -> bool {
        systemd_available()
    }

    pub fn install(exe: &Path) -> Result<Vec<String>> {
        let mut done = Vec::new();
        if systemd_available() {
            let unit = user_unit().context("cannot determine ~/.config")?;
            if package_unit().exists() {
                if unit.exists() {
                    std::fs::remove_file(&unit)?;
                    done.push(format!(
                        "removed {} in favour of the packaged unit",
                        unit.display()
                    ));
                }
            } else {
                let text = systemd_unit(exe);
                if std::fs::read_to_string(&unit).ok().as_deref() != Some(text.as_str()) {
                    std::fs::create_dir_all(unit.parent().context("invalid unit path")?)?;
                    fsutil::write_atomic(&unit, text.as_bytes(), false)?;
                    done.push(format!("wrote {}", unit.display()));
                }
            }
            systemctl(&["daemon-reload"])?;
            systemctl(&["enable", SERVICE])?;
            systemctl(&["restart", SERVICE])?;
            done.push(format!("enabled and started the systemd user service {SERVICE}"));
            if let Some(desktop) = desktop_file().filter(|d| d.exists()) {
                std::fs::remove_file(&desktop)?;
            }
        } else {
            let desktop = desktop_file().context("cannot determine ~/.config")?;
            let text = desktop_entry(exe);
            if std::fs::read_to_string(&desktop).ok().as_deref() != Some(text.as_str()) {
                std::fs::create_dir_all(desktop.parent().context("invalid autostart path")?)?;
                fsutil::write_atomic(&desktop, text.as_bytes(), false)?;
                done.push(format!("wrote the autostart entry {}", desktop.display()));
            }
        }
        Ok(done)
    }

    pub fn uninstall() -> Result<Vec<String>> {
        let mut done = Vec::new();
        if systemd_available() {
            let unit = user_unit();
            let enabled = unit.as_ref().is_some_and(|u| u.exists()) || package_unit().exists();
            if enabled && systemctl(&["disable", "--now", SERVICE]).is_ok() {
                done.push(format!("stopped and disabled {SERVICE}"));
            }
            if let Some(unit) = unit.filter(|u| u.exists()) {
                std::fs::remove_file(&unit)?;
                let _ = systemctl(&["daemon-reload"]);
                done.push(format!("removed {}", unit.display()));
            }
        }
        if let Some(desktop) = desktop_file().filter(|d| d.exists()) {
            std::fs::remove_file(&desktop)?;
            done.push(format!("removed {}", desktop.display()));
        }
        Ok(done)
    }

    pub fn installed() -> Option<Installed> {
        if let Some(unit) = user_unit().filter(|u| u.exists()) {
            let text = std::fs::read_to_string(&unit).ok()?;
            return Some(Installed {
                binary: binary_from_unit(&text),
                kind: Kind::SystemdUser(unit),
            });
        }
        if package_unit().exists() {
            let enabled = config_home()
                .map(|c| c.join("systemd/user/default.target.wants").join(SERVICE))
                .is_some_and(|l| l.exists());
            return enabled.then(|| Installed {
                kind: Kind::SystemdPackage,
                binary: std::fs::read_to_string(package_unit())
                    .ok()
                    .and_then(|t| binary_from_unit(&t)),
            });
        }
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

    use anyhow::{Context, Result, bail};

    use super::*;
    use crate::core::fsutil;

    fn plist() -> Option<PathBuf> {
        crate::core::paths::home_dir().map(|h| {
            h.join("Library")
                .join("LaunchAgents")
                .join(format!("{LAUNCH_AGENT_LABEL}.plist"))
        })
    }

    fn domain() -> String {
        format!("gui/{}", unsafe { libc::getuid() })
    }

    fn launchctl(args: &[&str]) -> Result<()> {
        let status = Command::new("launchctl")
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .context("cannot run launchctl")?;
        if !status.success() {
            bail!("`launchctl {}` failed", args.join(" "));
        }
        Ok(())
    }

    pub fn manages_daemon() -> bool {
        true
    }

    pub fn install(exe: &Path) -> Result<Vec<String>> {
        let path = plist().context("cannot determine the home directory")?;
        let mut done = Vec::new();
        let text = launch_agent(exe);
        if std::fs::read_to_string(&path).ok().as_deref() != Some(text.as_str()) {
            std::fs::create_dir_all(path.parent().context("invalid plist path")?)?;
            fsutil::write_atomic(&path, text.as_bytes(), false)?;
            done.push(format!("wrote {}", path.display()));
        }
        let target = format!("{}/{LAUNCH_AGENT_LABEL}", domain());
        let _ = launchctl(&["bootout", &target]);
        launchctl(&["bootstrap", &domain(), &path.display().to_string()])?;
        done.push(format!("loaded the LaunchAgent {LAUNCH_AGENT_LABEL}"));
        Ok(done)
    }

    pub fn uninstall() -> Result<Vec<String>> {
        let mut done = Vec::new();
        let target = format!("{}/{LAUNCH_AGENT_LABEL}", domain());
        if launchctl(&["bootout", &target]).is_ok() {
            done.push(format!("unloaded the LaunchAgent {LAUNCH_AGENT_LABEL}"));
        }
        if let Some(path) = plist().filter(|p| p.exists()) {
            std::fs::remove_file(&path)?;
            done.push(format!("removed {}", path.display()));
        }
        Ok(done)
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

    pub fn manages_daemon() -> bool {
        false
    }

    fn key(write: bool) -> std::io::Result<RegKey> {
        let flags = if write { KEY_READ | KEY_SET_VALUE } else { KEY_READ };
        RegKey::predef(HKEY_CURRENT_USER).open_subkey_with_flags(RUN_KEY, flags)
    }

    pub fn install(exe: &Path) -> Result<Vec<String>> {
        let launcher = windows_launcher(exe);
        if !launcher.exists() {
            bail!(
                "{} is missing, it starts the daemon without a console window. Reinstall disclaude.",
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
            "added the autostart entry HKCU\\{RUN_KEY}\\{RUN_VALUE}"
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
            "removed the autostart entry HKCU\\{RUN_KEY}\\{RUN_VALUE}"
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

    pub fn manages_daemon() -> bool {
        false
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

pub fn manages_daemon() -> bool {
    platform::manages_daemon()
}

#[cfg(test)]
mod tests {
    use super::*;

    const ODD: &str = "/home/a b/it's \"$HOME\" 100%/disclaude";

    #[test]
    fn systemd_unit_quotes_and_round_trips_the_path() {
        let unit = systemd_unit(Path::new(ODD));
        assert!(unit.contains(r#"ExecStart="/home/a b/it's \"$$HOME\" 100%%/disclaude" daemon"#));
        assert!(unit.contains("RestartPreventExitStatus=3"));
        assert_eq!(binary_from_unit(&unit).unwrap(), PathBuf::from(ODD));
    }

    #[test]
    fn desktop_entry_quotes_and_round_trips_the_path() {
        let entry = desktop_entry(Path::new(ODD));
        assert!(entry.contains(r#"Exec="/home/a b/it's \\"\\$HOME\\" 100%%/disclaude" daemon"#));
        assert_eq!(binary_from_desktop(&entry).unwrap(), PathBuf::from(ODD));
    }

    #[test]
    fn launch_agent_escapes_xml() {
        let plist = launch_agent(Path::new("/Users/a&b/<x>/disclaude"));
        assert!(plist.contains("<string>/Users/a&amp;b/&lt;x&gt;/disclaude</string>"));
        assert!(plist.contains(LAUNCH_AGENT_LABEL));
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
            r#""C:\Users\Jo Doe\AppData\Local\disclaude\disclaudew.exe""#
        );
    }
}
