use std::path::PathBuf;

pub const ENV_IPC_DIR: &str = "DISCLAUDE_DISCORD_IPC_DIR";
pub const ENV_PIPE_PREFIX: &str = "DISCLAUDE_DISCORD_PIPE_PREFIX";
const SOCKET_COUNT: u8 = 10;

const KNOWN_SUBDIRS: [&str; 10] = [
    "app/com.discordapp.Discord",
    "app/com.discordapp.DiscordCanary",
    "app/com.discordapp.DiscordPTB",
    "app/dev.vencord.Vesktop",
    "app/org.equicord.equibop",
    "app/io.github.equicord.equibop",
    "app/xyz.armcord.ArmCord",
    "snap.discord",
    "snap.discord-canary",
    "snap.legcord",
];

/// The folders shown to the user: the runtime dir (with its Flatpak and Snap app folders) and the temp dirs.
pub fn search_roots(env: impl Fn(&str) -> Option<String>) -> Vec<PathBuf> {
    if let Some(dir) = env(ENV_IPC_DIR) {
        return vec![PathBuf::from(dir)];
    }
    let mut roots: Vec<PathBuf> = env("XDG_RUNTIME_DIR").map(PathBuf::from).into_iter().collect();
    for var in ["TMPDIR", "TMP", "TEMP"] {
        if let Some(dir) = env(var) {
            roots.push(PathBuf::from(dir));
        }
    }
    roots.push(PathBuf::from("/tmp"));
    dedup(roots)
}

/// Native runtime dir first, then known Discord clients in Flatpak or Snap, then any other
/// Flatpak or Snap app folder, then the temp dirs. Known clients come before unknown apps so
/// that another sandboxed app cannot take the place of Discord.
pub fn search_dirs(env: impl Fn(&str) -> Option<String>) -> Vec<PathBuf> {
    if let Some(dir) = env(ENV_IPC_DIR) {
        return vec![PathBuf::from(dir)];
    }
    let mut dirs = Vec::new();
    if let Some(runtime) = env("XDG_RUNTIME_DIR") {
        let runtime = PathBuf::from(runtime);
        dirs.push(runtime.clone());
        let known: Vec<PathBuf> = KNOWN_SUBDIRS.iter().map(|sub| runtime.join(sub)).collect();
        let mut other: Vec<PathBuf> = subdirs(&runtime.join("app"), |_| true);
        other.extend(subdirs(&runtime, |name| name.starts_with("snap.")));
        other.retain(|dir| !known.contains(dir));
        dirs.extend(known);
        dirs.extend(other);
    }
    dirs.extend(
        search_roots(&env)
            .into_iter()
            .skip(usize::from(env("XDG_RUNTIME_DIR").is_some())),
    );
    dedup(dirs)
}

pub fn unix_socket_candidates(env: impl Fn(&str) -> Option<String>) -> Vec<PathBuf> {
    search_dirs(env)
        .iter()
        .flat_map(|dir| (0..SOCKET_COUNT).map(move |i| dir.join(format!("discord-ipc-{i}"))))
        .collect()
}

/// Candidates that are sockets owned by the current user, in search order.
#[cfg(unix)]
pub fn usable_unix_sockets(env: impl Fn(&str) -> Option<String>) -> Vec<PathBuf> {
    use std::os::unix::fs::{FileTypeExt, MetadataExt};
    let uid = unsafe { libc::getuid() };
    unix_socket_candidates(env)
        .into_iter()
        .filter(|path| std::fs::metadata(path).is_ok_and(|m| m.file_type().is_socket() && m.uid() == uid))
        .collect()
}

fn subdirs(dir: &std::path::Path, keep: impl Fn(&str) -> bool) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut found: Vec<PathBuf> = entries
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .filter(|e| e.file_name().to_str().is_some_and(&keep))
        .map(|e| e.path())
        .collect();
    found.sort();
    found
}

fn dedup(dirs: Vec<PathBuf>) -> Vec<PathBuf> {
    let mut seen = Vec::new();
    for dir in dirs {
        if !seen.contains(&dir) {
            seen.push(dir);
        }
    }
    seen
}

pub fn windows_pipe_candidates(env: impl Fn(&str) -> Option<String>) -> Vec<String> {
    let prefix = env(ENV_PIPE_PREFIX).unwrap_or_else(|| "discord-ipc-".to_string());
    (0..SOCKET_COUNT)
        .map(|i| format!(r"\\.\pipe\{prefix}{i}"))
        .collect()
}

pub fn process_env(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|v| !v.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env_of(pairs: &'static [(&'static str, &'static str)]) -> impl Fn(&str) -> Option<String> {
        move |name| pairs.iter().find(|(k, _)| *k == name).map(|(_, v)| v.to_string())
    }

    #[test]
    fn covers_native_flatpak_snap_and_tmp() {
        let candidates = unix_socket_candidates(env_of(&[("XDG_RUNTIME_DIR", "/run/user/1000")]));
        for expected in [
            "/run/user/1000/discord-ipc-0",
            "/run/user/1000/app/com.discordapp.Discord/discord-ipc-0",
            "/run/user/1000/snap.discord/discord-ipc-9",
            "/run/user/1000/app/dev.vencord.Vesktop/discord-ipc-0",
            "/tmp/discord-ipc-0",
        ] {
            assert!(candidates.contains(&PathBuf::from(expected)), "{expected}");
        }
        assert!(candidates.contains(&PathBuf::from(
            "/run/user/1000/app/org.equicord.equibop/discord-ipc-0"
        )));
        assert!(candidates.contains(&PathBuf::from("/run/user/1000/snap.legcord/discord-ipc-0")));
        let mac = unix_socket_candidates(env_of(&[("TMPDIR", "/var/folders/x/T/")]));
        assert_eq!(mac[0], PathBuf::from("/var/folders/x/T/discord-ipc-0"));
    }

    #[test]
    fn override_and_windows_pipes() {
        let only = unix_socket_candidates(env_of(&[(ENV_IPC_DIR, "/x"), ("XDG_RUNTIME_DIR", "/r")]));
        assert_eq!(only.len(), 10);
        assert!(only.iter().all(|p| p.starts_with("/x")));
        let pipes = windows_pipe_candidates(env_of(&[]));
        assert_eq!(pipes[0], r"\\.\pipe\discord-ipc-0");
        assert_eq!(pipes.len(), 10);
    }

    #[cfg(unix)]
    #[test]
    fn scans_sandbox_folders_after_known_clients_and_ignores_plain_files() {
        let runtime = tempfile::tempdir().unwrap();
        let root = runtime.path();
        for dir in [
            "app/aaa.Other",
            "app/com.discordapp.Discord",
            "snap.legcord",
            "snap.zzz",
            "app/plain",
        ] {
            std::fs::create_dir_all(root.join(dir)).unwrap();
        }
        let bind =
            |dir: &str| std::os::unix::net::UnixListener::bind(root.join(dir).join("discord-ipc-0")).unwrap();
        let _sockets = [
            bind("app/aaa.Other"),
            bind("app/com.discordapp.Discord"),
            bind("snap.legcord"),
            bind("snap.zzz"),
        ];
        std::fs::write(root.join("app/plain/discord-ipc-0"), "").unwrap();

        let runtime_dir = root.display().to_string();
        let env = move |name: &str| (name == "XDG_RUNTIME_DIR").then(|| runtime_dir.clone());
        let found: Vec<PathBuf> = usable_unix_sockets(&env)
            .into_iter()
            .filter_map(|p| Some(p.strip_prefix(root).ok()?.parent()?.to_path_buf()))
            .collect();
        assert_eq!(
            found,
            [
                "app/com.discordapp.Discord",
                "snap.legcord",
                "app/aaa.Other",
                "snap.zzz"
            ]
            .map(PathBuf::from)
        );
        assert_eq!(search_roots(&env)[0], root);
    }
}
