use crate::store::SshProfile;
use std::{
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
};

pub(super) fn override_path() -> Option<PathBuf> {
    std::env::var_os("GXBOARD_SSH_CONFIG").map(PathBuf::from)
}

pub fn local_profiles() -> Vec<SshProfile> {
    let home = std::env::home_dir();
    let user_ssh = home.as_ref().map(|home| home.join(".ssh"));
    let Some(config) = override_path().or_else(|| user_ssh.as_ref().map(|dir| dir.join("config")))
    else {
        return Vec::new();
    };
    let mut reader = ConfigHosts {
        home,
        user_ssh,
        ..Default::default()
    };
    reader.read(&config, 0);
    reader.profiles
}

pub(super) fn valid_alias(alias: &str) -> bool {
    alias.parse::<std::net::Ipv6Addr>().is_ok()
        || (!alias.is_empty()
            && !alias.starts_with('-')
            && alias
                .chars()
                .all(|ch| ch.is_alphanumeric() || "-._".contains(ch)))
}

#[derive(Default)]
struct ConfigHosts {
    home: Option<PathBuf>,
    user_ssh: Option<PathBuf>,
    files: HashSet<PathBuf>,
    aliases: HashSet<String>,
    profiles: Vec<SshProfile>,
}

impl ConfigHosts {
    fn read(&mut self, path: &Path, depth: usize) {
        if depth > 16 || !path.is_file() {
            return;
        }
        let Ok(path) = path.canonicalize() else {
            return;
        };
        if !self.files.insert(path.clone()) {
            return;
        }
        let Ok(bytes) = fs::read(path) else { return };
        for line in String::from_utf8_lossy(&bytes)
            .trim_start_matches('\u{feff}')
            .lines()
        {
            let line = line.trim_start();
            let end = line
                .find(|c: char| c.is_ascii_whitespace() || c == '=')
                .unwrap_or(line.len());
            let (keyword, rest) = line.split_at(end);
            let rest = rest.trim_start();
            let rest = rest.strip_prefix('=').unwrap_or(rest);
            if keyword.eq_ignore_ascii_case("Host") {
                for alias in arguments(rest)
                    .into_iter()
                    .filter(|alias| valid_alias(alias))
                {
                    let key = alias.to_ascii_lowercase();
                    if self.aliases.insert(key.clone()) {
                        self.profiles.push(SshProfile {
                            id: format!("local-ssh:{key}"),
                            name: alias.clone(),
                            host: alias,
                            kind: SshProfile::LOCAL_CONFIG.into(),
                            ..Default::default()
                        });
                    }
                }
            } else if keyword.eq_ignore_ascii_case("Include") {
                // Relative includes in a user configuration are anchored at ~/.ssh.
                for include in arguments(rest) {
                    if let Some(pattern) = self.include_pattern(&include)
                        && let Ok(paths) = glob::glob(&pattern)
                    {
                        for path in paths.flatten() {
                            self.read(&path, depth + 1);
                        }
                    }
                }
            }
        }
    }

    fn include_pattern(&self, include: &str) -> Option<String> {
        let (base, relative) = if let Some(relative) = include
            .strip_prefix("~/")
            .or_else(|| include.strip_prefix("~\\"))
        {
            (self.home.as_deref()?, relative)
        } else if Path::new(include).is_absolute() {
            return Some(include.into());
        } else {
            (self.user_ssh.as_deref()?, include)
        };
        let escaped = glob::Pattern::escape(&base.to_string_lossy());
        Some(
            Path::new(&escaped)
                .join(relative)
                .to_string_lossy()
                .into_owned(),
        )
    }
}

fn arguments(line: &str) -> Vec<String> {
    let mut values = Vec::new();
    let mut value = String::new();
    let mut quote = None;
    let mut chars = line.chars().peekable();
    while let Some(ch) = chars.next() {
        match (quote, ch) {
            (None, '#') => break,
            (None, '"' | '\'') => quote = Some(ch),
            (Some(open), close) if open == close => quote = None,
            (_, '\\') if chars.peek().is_some_and(|next| matches!(next, '"' | '\'')) => {
                value.extend(chars.next());
            }
            (None, ch) if ch.is_ascii_whitespace() => {
                if !value.is_empty() {
                    values.push(std::mem::take(&mut value));
                }
            }
            (_, ch) => value.push(ch),
        }
    }
    if quote.is_none() && !value.is_empty() {
        values.push(value);
    }
    values
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_named_hosts_from_includes_without_duplicates() {
        let home = tempfile::tempdir().unwrap();
        let user_ssh = home.path().join(".ssh");
        let snippets = user_ssh.join("conf snippets");
        fs::create_dir_all(&snippets).unwrap();
        let config = user_ssh.join("config");
        fs::write(
            &config,
            "\u{feff}Host * !blocked\n\
             Include \"conf snippets/*.conf\"\n\
             Host=PROD workstation *.example ?est\n\
             Match exec \"ignored\"\n  HostName example.test\n",
        )
        .unwrap();
        fs::write(
            snippets.join("10.conf"),
            "Include config\nHost prod # duplicate follows\n",
        )
        .unwrap();
        fs::write(snippets.join("20.conf"), "host \"jump-box\"\n").unwrap();

        let mut reader = ConfigHosts {
            home: Some(home.path().into()),
            user_ssh: Some(user_ssh),
            ..Default::default()
        };
        reader.read(&config, 0);
        let aliases = reader
            .profiles
            .iter()
            .map(|p| p.host.as_str())
            .collect::<Vec<_>>();
        assert_eq!(aliases, ["prod", "jump-box", "workstation"]);
        assert!(reader.profiles.iter().all(SshProfile::is_local_config));
    }
}
