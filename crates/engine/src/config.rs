//! User settings, saved as one readable JSON file.
use serde::{Deserialize, Serialize};
use std::{collections::HashMap, fs, io::Write, path::PathBuf};

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub enum Mode {
    /// Send each new connection to the link with the most room for it.
    #[default]
    Fastest,
    /// Take turns.
    Even,
    /// Always the link that answers quickest.
    LowLatency,
    /// Use the main link; switch only when it fails.
    Failover,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub enum DnsMode {
    /// The DNS servers each network handed out.
    #[default]
    Network,
    Cloudflare,
    /// Encrypted, and refuses known malware and phishing names.
    Quad9,
    /// Encrypted, and refuses known ad and tracker names.
    AdGuard,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub enum Role {
    #[default]
    Always,
    /// Only used when no "always" link works.
    Backup,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default, rename_all = "camelCase")]
pub struct LinkPrefs {
    pub enabled: bool,
    pub role: Role,
    /// Stop using this link in LaneFuse after this many bytes in a period. 0 means no limit.
    pub cap_bytes: u64,
    /// "day" or "month".
    pub cap_period: String,
}
impl Default for LinkPrefs {
    fn default() -> Self {
        Self { enabled: true, role: Role::Always, cap_bytes: 0, cap_period: "month".into() }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase", tag = "type", content = "link")]
pub enum Action {
    Block,
    /// Keep on this link (its id). Falls back to the others if it is down.
    Use(String),
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Target {
    App,
    Site,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Rule {
    pub target: Target,
    /// Program file name ("chrome.exe") or site ("example.com", which includes its subdomains).
    pub value: String,
    pub action: Action,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default, rename_all = "camelCase")]
pub struct AlertPrefs {
    pub new_app: bool,
    pub risky_app: bool,
    pub network: bool,
    pub upload: bool,
    /// Warn when one app uploads more than this in a day.
    pub upload_mb: u64,
}
impl Default for AlertPrefs {
    fn default() -> Self {
        Self { new_app: true, risky_app: true, network: true, upload: true, upload_mb: 1000 }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default, rename_all = "camelCase")]
pub struct Config {
    pub port: u16,
    pub mode: Mode,
    pub dns: DnsMode,
    /// Keep banks, payments and sign-in pages on one link so they see one address.
    pub steady_logins: bool,
    /// Point the system proxy at LaneFuse while it is on.
    pub system_proxy: bool,
    pub fuse_on_start: bool,
    pub links: HashMap<String, LinkPrefs>,
    pub rules: Vec<Rule>,
    pub alerts: AlertPrefs,
    pub theme: String,
    pub close_to_tray: bool,
    pub download_dir: String,
}
impl Default for Config {
    fn default() -> Self {
        Self {
            port: 7799,
            mode: Mode::Fastest,
            dns: DnsMode::Network,
            steady_logins: true,
            system_proxy: true,
            fuse_on_start: false,
            links: HashMap::new(),
            rules: vec![],
            alerts: AlertPrefs::default(),
            theme: "dark".into(),
            close_to_tray: true,
            download_dir: String::new(),
        }
    }
}

/// Where settings and history live. `LANEFUSE_HOME` overrides it (used by tests).
pub fn home() -> PathBuf {
    let p = match std::env::var_os("LANEFUSE_HOME") {
        Some(h) => PathBuf::from(h),
        None => dirs::config_dir().unwrap_or_else(|| PathBuf::from(".")).join("LaneFuse"),
    };
    let _ = fs::create_dir_all(&p);
    p
}

/// Write through a temporary file, so a crash never leaves half a file behind.
pub fn save_json<T: Serialize>(name: &str, value: &T) -> anyhow::Result<()> {
    let (path, tmp) = (home().join(name), home().join(format!("{name}.tmp")));
    let mut f = fs::File::create(&tmp)?;
    f.write_all(&serde_json::to_vec_pretty(value)?)?;
    f.sync_all()?; // or a power cut could leave an empty file
    drop(f);
    fs::rename(tmp, path)?;
    Ok(())
}

pub fn load_json<T: for<'a> Deserialize<'a>>(name: &str) -> Option<T> {
    serde_json::from_slice(&fs::read(home().join(name)).ok()?).ok()
}

impl Config {
    pub fn load() -> Self {
        load_json("settings.json").unwrap_or_default()
    }
    pub fn save(&self) -> anyhow::Result<()> {
        save_json("settings.json", self)
    }
    pub fn prefs(&self, id: &str) -> LinkPrefs {
        self.links.get(id).cloned().unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn old_settings_files_still_load() {
        let c: Config = serde_json::from_str(r#"{"port":9000,"links":{"a":{"enabled":false}}}"#).unwrap();
        assert_eq!(c.port, 9000);
        assert!(!c.prefs("a").enabled && c.prefs("b").enabled);
        assert_eq!(c.prefs("a").cap_period, "month");
    }
    #[test]
    fn rules_round_trip() {
        let r = Rule { target: Target::Site, value: "example.com".into(), action: Action::Use("wifi".into()) };
        let s = serde_json::to_string(&r).unwrap();
        assert_eq!(s, r#"{"target":"site","value":"example.com","action":{"type":"use","link":"wifi"}}"#);
        assert_eq!(serde_json::from_str::<Rule>(&s).unwrap().action, r.action);
        assert_eq!(serde_json::to_string(&Action::Block).unwrap(), r#"{"type":"block"}"#);
    }
}
