//! Settings kept in `~/.config/saladin/config.toml` (XDG). A field missing from
//! an older file takes its default.

use saladin_bridge::Settings;

#[cfg(not(target_arch = "wasm32"))]
pub fn config_path() -> std::path::PathBuf {
    let base = std::env::var_os("XDG_CONFIG_HOME").map(std::path::PathBuf::from).unwrap_or_else(
        || {
            let home = std::env::var_os("HOME").map(std::path::PathBuf::from).unwrap_or_default();
            home.join(".config")
        },
    );
    base.join("saladin/config.toml")
}

#[cfg(not(target_arch = "wasm32"))]
pub fn load() -> Settings {
    std::fs::read_to_string(config_path())
        .ok()
        .and_then(|s| toml::from_str(&s).ok())
        .unwrap_or_default()
}

#[cfg(not(target_arch = "wasm32"))]
pub fn save(cfg: &Settings) {
    let path = config_path();
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    match toml::to_string_pretty(cfg) {
        Ok(s) => {
            if let Err(e) = std::fs::write(&path, s) {
                eprintln!("config save failed: {e}");
            }
        }
        Err(e) => eprintln!("config serialize failed: {e}"),
    }
}

#[cfg(target_arch = "wasm32")]
pub fn load() -> Settings {
    Settings::default()
}

#[cfg(target_arch = "wasm32")]
pub fn save(_cfg: &Settings) {}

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
    }

    #[test]
    fn partial_files_fall_back_per_field() {
        let back: Settings = toml::from_str("player_name = \"Just A Name\"\n").unwrap();
        assert_eq!(back.player_name, "Just A Name");
        assert_eq!(back.relay_addr, Settings::default().relay_addr);
        assert!(back.edge_scroll);
        assert_eq!(back.graphics, None);
    }
}
