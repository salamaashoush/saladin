//! Settings kept in `~/.config/saladin/config.toml` (XDG). A field missing from
//! an older file takes its default.

use bevy::prelude::*;
use saladin_bridge::Settings;
use saladin_interface::state::Preferences;

#[cfg(not(target_arch = "wasm32"))]
fn path(file: &str) -> std::path::PathBuf {
    let base = std::env::var_os("XDG_CONFIG_HOME").map(std::path::PathBuf::from).unwrap_or_else(|| {
        let home = std::env::var_os("HOME").map(std::path::PathBuf::from).unwrap_or_default();
        home.join(".config")
    });
    base.join("saladin").join(file)
}

#[cfg(not(target_arch = "wasm32"))]
fn read<T: serde::de::DeserializeOwned + Default>(file: &str) -> T {
    let Ok(text) = std::fs::read_to_string(path(file)) else { return T::default() };
    toml::from_str(&text).unwrap_or_else(|problem| {
        eprintln!("{file} is not understood and the usual settings are used: {problem}");
        T::default()
    })
}

#[cfg(not(target_arch = "wasm32"))]
fn write(file: &str, value: &impl serde::Serialize) {
    let path = path(file);
    let written = toml::to_string_pretty(value).map_err(std::io::Error::other).and_then(|text| {
        std::fs::create_dir_all(path.parent().expect("a file in a folder"))?;
        std::fs::write(&path, text)
    });
    if let Err(problem) = written {
        eprintln!("{} was not written: {problem}", path.display());
    }
}

#[cfg(target_arch = "wasm32")]
fn read<T: Default>(_file: &str) -> T {
    T::default()
}

#[cfg(target_arch = "wasm32")]
fn write<T>(_file: &str, _value: &T) {}

pub fn load() -> Settings {
    read("config.toml")
}

pub fn save(settings: &Settings) {
    write("config.toml", settings);
}

pub fn load_preferences() -> Preferences {
    read("interface.toml")
}

/// Writes the interface's own settings once they have stopped changing, for a
/// slider passes through many values.
pub fn keep_preferences(preferences: Res<Preferences>, time: Res<Time<Real>>, mut due: Local<Option<f32>>) {
    let now = time.elapsed_secs();
    if preferences.is_changed() && !preferences.is_added() {
        *due = Some(now + 0.6);
    }
    if due.is_some_and(|due| now >= due) {
        *due = None;
        write("interface.toml", &*preferences);
    }
}

/// Non-loopback IPv4 addresses of this machine, for the "read this to your
/// friend" line on the LAN host screen.
#[cfg(not(target_arch = "wasm32"))]
pub fn lan_ips() -> Vec<String> {
    match local_ip_address::list_afinet_netifas() {
        Ok(ifas) => {
            let mut ips: Vec<String> = ifas
                .into_iter()
                .filter(|(_, ip)| ip.is_ipv4() && !ip.is_loopback())
                .map(|(_, ip)| ip.to_string())
                .collect();
            // home-router ranges first; docker/VPN bridges (172.16-31.*) last
            ips.sort_by_key(|ip| {
                if ip.starts_with("192.168.") {
                    0
                } else if ip.starts_with("10.") {
                    1
                } else {
                    2
                }
            });
            ips.truncate(3);
            ips
        }
        Err(_) => Vec::new(),
    }
}

#[cfg(target_arch = "wasm32")]
pub fn lan_ips() -> Vec<String> {
    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::*;
    use saladin_bridge::GraphicsQuality;

    #[test]
    fn roundtrips_through_toml() {
        let cfg = Settings {
            player_name: "Salama".into(),
            relay_addr: "vps.example.com:5000".into(),
            edge_scroll: false,
            ui_scale: 1.25,
            master_volume: 0.4,
            temporal_antialiasing: false,
            graphics: Some(GraphicsQuality::Ultra),
            inspector: false,
        };
        let s = toml::to_string_pretty(&cfg).unwrap();
        let back: Settings = toml::from_str(&s).unwrap();
        assert_eq!(back.player_name, "Salama");
        assert_eq!(back.relay_addr, "vps.example.com:5000");
        assert!(!back.edge_scroll);
        assert_eq!(back.ui_scale, 1.25);
        assert_eq!(back.master_volume, 0.4);
        assert!(!back.temporal_antialiasing);
        assert_eq!(back.graphics, Some(GraphicsQuality::Ultra));
        assert!(!back.inspector);
    }

    #[test]
    fn moved_keys_and_volumes_come_back() {
        use saladin_interface::keys::Binding;
        let mut kept = Preferences { music: 0.25, learned: vec!["bread".into()], ..Default::default() };
        kept.keys.set(Binding::PanUp, KeyCode::KeyI);
        let back: Preferences = toml::from_str(&toml::to_string_pretty(&kept).unwrap()).unwrap();
        assert_eq!(back, kept);
        assert_eq!(back.keys.key(Binding::PanUp), KeyCode::KeyI);
    }

    #[test]
    fn partial_files_fall_back_per_field() {
        let back: Settings = toml::from_str("player_name = \"Just A Name\"\n").unwrap();
        assert_eq!(back.player_name, "Just A Name");
        assert_eq!(back.relay_addr, Settings::default().relay_addr);
        assert!(back.edge_scroll);
        assert_eq!(back.graphics, None);
        assert!(back.inspector);
    }
}
