use std::collections::HashSet;
use std::fs;
use std::path::Path;

use super::{Alert, Checker, Severity, SysSnapshot};
use crate::config::UsbConfig;

pub struct Usb {
    cfg: UsbConfig,
    known: HashSet<String>,
}

impl Usb {
    pub fn new(cfg: UsbConfig) -> Self {
        // Devices already attached at startup are the baseline: only later arrivals alert.
        let known = Self::scan().into_iter().map(|(id, _)| id).collect();
        Self { cfg, known }
    }

    /// Attached USB devices as (stable sysfs id, display name).
    fn scan() -> Vec<(String, String)> {
        let Ok(entries) = fs::read_dir("/sys/bus/usb/devices") else {
            return Vec::new(); // no sysfs (non-Linux)
        };
        let mut devices: Vec<(String, String)> = entries
            .filter_map(|e| e.ok())
            .filter_map(|e| {
                let dir = e.path();
                // Interfaces ("1-1:1.0") have no idVendor; only devices count.
                if !dir.join("idVendor").is_file() {
                    return None;
                }
                Some((e.file_name().to_string_lossy().into_owned(), Self::label(&dir)))
            })
            .collect();
        devices.sort();
        devices
    }

    fn label(dir: &Path) -> String {
        let read = |file: &str| {
            fs::read_to_string(dir.join(file))
                .ok()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
        };
        read("product").unwrap_or_else(|| match (read("idVendor"), read("idProduct")) {
            (Some(vid), Some(pid)) => format!("{vid}:{pid}"),
            _ => dir.display().to_string(),
        })
    }

    /// Names of devices not seen before; the known set becomes `current`.
    ///
    /// shortcut: identity is the sysfs port id, so an unplug+re-attach inside one check
    /// interval goes unnoticed; add the `devnum` file to the id (or lower
    /// `check_interval_secs`) if that matters.
    fn detect(&mut self, current: Vec<(String, String)>) -> Vec<String> {
        let new = current
            .iter()
            .filter(|(id, _)| !self.known.contains(id))
            .map(|(_, name)| name.clone())
            .collect();
        self.known = current.into_iter().map(|(id, _)| id).collect();
        new
    }
}

impl Checker for Usb {
    fn key(&self) -> &'static str {
        "usb"
    }

    fn cooldown_secs(&self) -> u64 {
        self.cfg.cooldown_secs
    }

    fn check(&mut self, _sys: &SysSnapshot) -> Result<Option<Alert>, super::CheckerError> {
        let new = self.detect(Self::scan());
        if new.is_empty() {
            return Ok(None);
        }
        let summary = if new.len() == 1 {
            "🔌 USB device connected".to_string()
        } else {
            format!("🔌 {} USB devices connected", new.len())
        };
        Ok(Some(Alert {
            severity: Severity::Warning,
            summary,
            body: new.join("\n"),
        }))
    }

    fn report(&self, _sys: &SysSnapshot) -> String {
        format!("  USB     {} device(s) connected", self.known.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dev(id: &str, name: &str) -> (String, String) {
        (id.to_string(), name.to_string())
    }

    fn empty_usb() -> Usb {
        let mut u = Usb::new(UsbConfig::default());
        u.known.clear();
        u
    }

    #[test]
    fn key_returns_usb() {
        assert_eq!(empty_usb().key(), "usb");
    }

    #[test]
    fn detect_reports_new_devices_once() {
        let mut u = empty_usb();
        assert_eq!(u.detect(vec![dev("1-1", "Mouse")]), vec!["Mouse"]);
        assert!(u.detect(vec![dev("1-1", "Mouse")]).is_empty());
    }

    #[test]
    fn detect_reports_devices_added_later() {
        let mut u = empty_usb();
        u.detect(vec![dev("1-1", "Mouse")]);
        assert_eq!(u.detect(vec![dev("1-1", "Mouse"), dev("2-1", "Stick")]), vec!["Stick"]);
    }

    #[test]
    fn detect_reports_device_again_after_unplug() {
        let mut u = empty_usb();
        u.detect(vec![dev("1-1", "Stick")]);
        u.detect(vec![]);
        assert_eq!(u.detect(vec![dev("1-1", "Stick")]), vec!["Stick"]);
    }

    #[test]
    fn check_returns_none_when_nothing_new() {
        let mut u = Usb::new(UsbConfig::default());
        let snap = SysSnapshot {
            cpu_usage: 0.0,
            mem_used: 0,
            mem_total: 0,
            mem_available: 0,
            swap_used: 0,
            swap_total: 0,
            load_one: 0.0,
            load_five: 0.0,
            load_fifteen: 0.0,
        };
        assert!(u.check(&snap).unwrap().is_none());
    }

    #[test]
    fn recovery_notification_is_disabled() {
        assert!(!empty_usb().recovery_notification());
    }

    #[test]
    fn cooldown_returns_from_config() {
        let cfg = UsbConfig {
            cooldown_secs: 120,
            ..Default::default()
        };
        assert_eq!(Usb::new(cfg).cooldown_secs(), 120);
    }
}
