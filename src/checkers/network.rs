use std::time::{Duration, Instant};

use sysinfo::Networks;

use super::{Alert, Checker, SysSnapshot};
use crate::config::NetworkConfig;

struct NetState {
    prev_rx: u64,
    prev_tx: u64,
    prev_time: Option<Instant>,
}

pub struct Network {
    cfg: NetworkConfig,
    networks: Networks,
    state: NetState,
}

impl Network {
    pub fn new(cfg: NetworkConfig) -> Self {
        Self {
            cfg,
            networks: Networks::new_with_refreshed_list(),
            state: NetState {
                prev_rx: 0,
                prev_tx: 0,
                prev_time: None,
            },
        }
    }
}

impl Checker for Network {
    fn key(&self) -> &'static str {
        "network"
    }

    fn cooldown_secs(&self) -> u64 {
        self.cfg.cooldown_secs
    }

    fn recovery_notification(&self) -> bool {
        true
    }

    fn check(&mut self, _sys: &SysSnapshot) -> Result<Option<Alert>, super::CheckerError> {
        self.networks.refresh(false);
        let mut total_rx = 0u64;
        let mut total_tx = 0u64;
        for (_name, data) in self.networks.iter() {
            if self.cfg.exclude_loopback && _name == "lo" {
                continue;
            }
            if let Some(ref include) = self.cfg.include_interfaces {
                if !include.contains(_name) {
                    continue;
                }
            }
            total_rx = total_rx.saturating_add(data.total_received());
            total_tx = total_tx.saturating_add(data.total_transmitted());
        }

        let now = Instant::now();
        let prev_time = self.state.prev_time;
        let elapsed = match prev_time {
            Some(t) => now.checked_duration_since(t).unwrap_or(Duration::ZERO),
            None => {
                self.state.prev_rx = total_rx;
                self.state.prev_tx = total_tx;
                self.state.prev_time = Some(now);
                return Ok(None);
            }
        };

        let rx_delta = total_rx.saturating_sub(self.state.prev_rx);
        let tx_delta = total_tx.saturating_sub(self.state.prev_tx);
        self.state.prev_rx = total_rx;
        self.state.prev_tx = total_tx;
        self.state.prev_time = Some(now);

        let secs = elapsed.as_secs_f64().max(0.001);
        let rx_mbps = rx_delta as f64 / secs / (1024.0 * 1024.0);
        let tx_mbps = tx_delta as f64 / secs / (1024.0 * 1024.0);
        let total_mbps = rx_mbps + tx_mbps;

        if total_mbps <= self.cfg.threshold {
            return Ok(None);
        }
        let sev = self.cfg.severity(total_mbps);
        Ok(Some(Alert {
            severity: sev,
            summary: format!("{} Network traffic high", sev.emoji()),
            body: format!("↓ {rx_mbps:.1} ↑ {tx_mbps:.1} MB/s (threshold: {thr} MB/s)", thr = self.cfg.threshold),
        }))
    }

    fn report(&self, _sys: &SysSnapshot) -> String {
        if self.networks.iter().count() == 0 {
            return "  Network N/A".into();
        }
        let mut parts: Vec<String> = Vec::new();
        for (name, data) in self.networks.iter() {
            let rx = data.total_received();
            let tx = data.total_transmitted();
            parts.push(format!("{name} ↓{} ↑{}", fmt_bytes(rx as f64), fmt_bytes(tx as f64)));
        }
        format!("  Network {}", parts.join("  "))
    }
}

fn fmt_bytes(b: f64) -> String {
    if b > 1024.0 * 1024.0 * 1024.0 {
        format!("{:.1}GiB", b / (1024.0 * 1024.0 * 1024.0))
    } else if b > 1024.0 * 1024.0 {
        format!("{:.1}MiB", b / (1024.0 * 1024.0))
    } else if b > 1024.0 {
        format!("{:.1}KiB", b / 1024.0)
    } else {
        format!("{b}B")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fmt_bytes_zero() {
        assert_eq!(fmt_bytes(0.0), "0B");
    }

    #[test]
    fn fmt_bytes_bytes() {
        assert_eq!(fmt_bytes(500.0), "500B");
    }

    #[test]
    fn fmt_bytes_kibibytes() {
        assert_eq!(fmt_bytes(2048.0), "2.0KiB");
    }

    #[test]
    fn fmt_bytes_mebibytes() {
        assert_eq!(fmt_bytes(2.0 * 1024.0 * 1024.0), "2.0MiB");
    }

    #[test]
    fn fmt_bytes_gibibytes() {
        assert_eq!(fmt_bytes(3.0 * 1024.0 * 1024.0 * 1024.0), "3.0GiB");
    }
}
