//! Persistent user settings and app-lock PIN hashing.

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use ring::rand::SecureRandom as _;
use sha2::{Digest, Sha256};

use crate::shared::i18n::Locale;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ThemeChoice {
    #[default]
    System,
    Light,
    Dark,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppSettings {
    pub theme: ThemeChoice,
    pub locale: Locale,
    /// Proxy URL such as `socks5://127.0.0.1:9050` or `http://host:port`.
    pub proxy: String,
    pub enter_sends: bool,
    /// Salted PBKDF2-HMAC-SHA256 hex hash (`iterations:salt:hash`), if app lock is on.
    pub lock_hash: Option<String>,
    pub notifications_enabled: bool,
    pub font_scale_percent: u32,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            theme: ThemeChoice::System,
            locale: detect_system_locale(),
            proxy: String::new(),
            enter_sends: true,
            lock_hash: None,
            notifications_enabled: true,
            font_scale_percent: 100,
        }
    }
}

pub fn detect_system_locale() -> Locale {
    #[cfg(target_os = "android")]
    {
        if let Some(tag) = android_system_property("persist.sys.locale") {
            if let Some(loc) = Locale::from_system(&tag) {
                return loc;
            }
        }
        if let Some(tag) = android_system_property("ro.product.locale") {
            if let Some(loc) = Locale::from_system(&tag) {
                return loc;
            }
        }
    }
    crate::shared::i18n::detect()
}

#[cfg(target_os = "android")]
fn android_system_property(name: &str) -> Option<String> {
    use std::ffi::CString;
    let c_name = CString::new(name).ok()?;
    let mut buf = [0u8; 92];
    let len = unsafe {
        libc::__system_property_get(c_name.as_ptr(), buf.as_mut_ptr() as *mut libc::c_char)
    };
    if len <= 0 {
        return None;
    }
    String::from_utf8(buf[..len as usize].to_vec()).ok()
}

impl AppSettings {
    pub fn load(path: &Path) -> Self {
        fs::read_to_string(path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        atomic_write_json(path, self)
    }

    pub fn set_pin(&mut self, pin: &str) -> Result<(), String> {
        if pin.len() < 4 || pin.len() > 16 || !pin.chars().all(|c| c.is_ascii_digit()) {
            return Err("PIN must be 4 to 16 digits".to_owned());
        }
        let mut salt = [0u8; 16];
        ring::rand::SystemRandom::new()
            .fill(&mut salt)
            .map_err(|_| "Could not read secure random bytes".to_owned())?;
        let mut out = [0u8; 32];
        const ITERS: u32 = 60_000;
        ring::pbkdf2::derive(
            ring::pbkdf2::PBKDF2_HMAC_SHA256,
            std::num::NonZeroU32::new(ITERS).unwrap(),
            &salt,
            pin.as_bytes(),
            &mut out,
        );
        self.lock_hash = Some(format!(
            "{ITERS}:{}:{}",
            hex_encode(&salt),
            hex_encode(&out)
        ));
        Ok(())
    }

    pub fn verify_pin(&self, pin: &str) -> bool {
        let Some(encoded) = self.lock_hash.as_deref() else {
            return true;
        };
        let parts: Vec<&str> = encoded.split(':').collect();
        if parts.len() != 3 {
            return false;
        }
        let Ok(iters) = parts[0].parse::<u32>() else {
            return false;
        };
        let Some(salt) = hex_decode(parts[1]) else {
            return false;
        };
        let Some(expected) = hex_decode(parts[2]) else {
            return false;
        };
        let mut out = vec![0u8; expected.len()];
        ring::pbkdf2::derive(
            ring::pbkdf2::PBKDF2_HMAC_SHA256,
            std::num::NonZeroU32::new(iters.max(1)).unwrap(),
            &salt,
            pin.as_bytes(),
            &mut out,
        );
        ring::constant_time::verify_slices_are_equal(&out, &expected).is_ok()
    }
}

pub fn atomic_write_json<T: Serialize>(path: &Path, value: &T) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let bytes = serde_json::to_vec(value)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
    let tmp = tmp_path(path);
    {
        let mut file = fs::File::create(&tmp)?;
        std::io::Write::write_all(&mut file, &bytes)?;
        let _ = file.sync_data();
    }
    fs::rename(&tmp, path).or_else(|first_err| {
        // Windows rename fails if destination exists on some filesystems: retry after remove.
        let _ = fs::remove_file(path);
        fs::rename(&tmp, path).map_err(|_| first_err)
    })
}

fn tmp_path(path: &Path) -> PathBuf {
    let mut p = path.as_os_str().to_os_string();
    p.push(".tmp");
    PathBuf::from(p)
}

fn hex_encode(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        s.push_str(&format!("{b:02x}"));
    }
    s
}

fn hex_decode(s: &str) -> Option<Vec<u8>> {
    let bytes = s.as_bytes();
    if !bytes.len().is_multiple_of(2) {
        return None;
    }
    bytes
        .chunks_exact(2)
        .map(|pair| {
            let hi = (pair[0] as char).to_digit(16)?;
            let lo = (pair[1] as char).to_digit(16)?;
            Some(((hi << 4) | lo) as u8)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pin_set_and_verify_works_with_salt() {
        let mut s = AppSettings::default();
        assert!(s.verify_pin("anything"));
        s.set_pin("482910").unwrap();
        assert!(s.verify_pin("482910"));
        assert!(!s.verify_pin("482911"));
        assert!(s.set_pin("12").is_err());
    }

    #[test]
    fn settings_roundtrip_persists_atomically() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("settings.json");
        let mut s = AppSettings::default();
        s.locale = Locale::Dutch;
        s.theme = ThemeChoice::Dark;
        s.save(&p).unwrap();
        let loaded = AppSettings::load(&p);
        assert_eq!(loaded.locale, Locale::Dutch);
        assert_eq!(loaded.theme, ThemeChoice::Dark);
        // Dutch translations from ZapFast's own compiled catalogs.
        assert_eq!(crate::shared::i18n::gettext(Locale::Dutch, "Settings"), "Instellingen");
    }
}

#[cfg(target_os = "android")]
pub fn android_tz() -> Option<String> {
    android_system_property("persist.sys.timezone")
}
