//! Host (server machine) metrics for the operations screen (Phase 9).
//!
//! Everything here is best-effort and must never fail the metrics request: a
//! missing `/proc` entry, an unavailable syscall or an unexpected output format
//! yields `null` for that field. The values are read from the operating system
//! without shelling out to a package-manager binary.

use serde::Serialize;
use ts_rs::TS;

/// One snapshot of the server machine (fields may be `None`); exported to
/// `packages/types/src/generated/` by ts-rs.
#[derive(Debug, Default, Serialize, TS)]
#[ts(export, export_to = "../../packages/types/src/generated/")]
pub struct HostSnapshot {
    #[ts(type = "number | null")]
    pub cpu_cores: Option<u64>,
    pub cpu_percent: Option<f64>,
    pub load_average: Option<HostLoadAverage>,
    #[ts(type = "number | null")]
    pub memory_total_bytes: Option<u64>,
    #[ts(type = "number | null")]
    pub memory_available_bytes: Option<u64>,
    pub memory_used_percent: Option<f64>,
    pub disk: Option<HostDisk>,
    pub platform: String,
}

/// One-minute / five-minute / fifteen-minute load.
#[derive(Debug, Serialize, TS)]
#[ts(export, export_to = "../../packages/types/src/generated/")]
pub struct HostLoadAverage {
    pub one: f64,
    pub five: f64,
    pub fifteen: f64,
}

/// The volume holding the data directory.
#[derive(Debug, Serialize, TS)]
#[ts(export, export_to = "../../packages/types/src/generated/")]
pub struct HostDisk {
    pub mount: String,
    #[ts(type = "number")]
    pub total_bytes: u64,
    #[ts(type = "number")]
    pub free_bytes: u64,
    pub used_percent: f64,
}

pub fn snapshot() -> HostSnapshot {
    let cores = std::thread::available_parallelism()
        .map(|n| n.get() as u64)
        .ok();
    let load = load_average();
    let cpu_percent = cpu_percent();
    let memory = memory();
    let disk = disk_usage("/");

    let (memory_total, memory_available) = match memory {
        Some((total, available)) => (Some(total), Some(available)),
        None => (None, None),
    };
    let memory_used_percent = match (memory_total, memory_available) {
        (Some(total), Some(available)) if total > 0 && available <= total => {
            Some(((total - available) as f64 / total as f64) * 100.0)
        }
        _ => None,
    };

    HostSnapshot {
        cpu_cores: cores,
        cpu_percent: cpu_percent.map(round1),
        load_average: load.map(|[one, five, fifteen]| HostLoadAverage {
            one: round2(one),
            five: round2(five),
            fifteen: round2(fifteen),
        }),
        memory_total_bytes: memory_total,
        memory_available_bytes: memory_available,
        memory_used_percent: memory_used_percent.map(round1),
        disk: disk.map(|(total, free)| HostDisk {
            mount: "/".into(),
            total_bytes: total,
            free_bytes: free,
            used_percent: if total > 0 {
                round1(((total - free) as f64 / total as f64) * 100.0)
            } else {
                0.0
            },
        }),
        platform: std::env::consts::OS.to_string(),
    }
}

fn round1(value: f64) -> f64 {
    (value * 10.0).round() / 10.0
}

fn round2(value: f64) -> f64 {
    (value * 100.0).round() / 100.0
}

/// Run a command and return its stdout (used only on platforms where the
/// values are not exposed through a virtual file).
#[cfg(target_os = "macos")]
fn output(command: &str, args: &[&str]) -> Option<String> {
    let out = std::process::Command::new(command)
        .args(args)
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    Some(String::from_utf8_lossy(&out.stdout).to_string())
}

/// Free/total bytes of the volume holding the data directory, via `df -k`
/// (POSIX; no libc dependency). Returns `None` when `df` is unavailable.
#[cfg(unix)]
fn disk_usage(mount: &str) -> Option<(u64, u64)> {
    let out = std::process::Command::new("df")
        .arg("-k")
        .arg(mount)
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let line = text.lines().nth(1)?;
    let fields: Vec<&str> = line.split_whitespace().collect();
    if fields.len() < 4 {
        return None;
    }
    let total_kb: u64 = fields[1].parse().ok()?;
    let free_kb: u64 = fields[3].parse().ok()?;
    Some((total_kb * 1024, free_kb * 1024))
}

#[cfg(not(unix))]
fn disk_usage(_mount: &str) -> Option<(u64, u64)> {
    None
}

// ---------------------------------------------------------------------------
// Linux: /proc is the cheapest and most accurate source
// ---------------------------------------------------------------------------

#[cfg(target_os = "linux")]
fn load_average() -> Option<[f64; 3]> {
    let text = std::fs::read_to_string("/proc/loadavg").ok()?;
    let mut parts = text.split_whitespace();
    let one = parts.next()?.parse().ok()?;
    let five = parts.next()?.parse().ok()?;
    let fifteen = parts.next()?.parse().ok()?;
    Some([one, five, fifteen])
}

#[cfg(target_os = "linux")]
fn memory() -> Option<(u64, u64)> {
    let text = std::fs::read_to_string("/proc/meminfo").ok()?;
    let mut total_kb = None;
    let mut available_kb = None;
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("MemTotal:") {
            total_kb = rest.split_whitespace().next()?.parse::<u64>().ok();
        } else if let Some(rest) = line.strip_prefix("MemAvailable:") {
            available_kb = rest.split_whitespace().next()?.parse::<u64>().ok();
        }
        if total_kb.is_some() && available_kb.is_some() {
            break;
        }
    }
    Some((total_kb? * 1024, available_kb? * 1024))
}

/// CPU busy percentage since the previous sample. The first call after a
/// restart has no baseline and reports `None`.
#[cfg(target_os = "linux")]
fn cpu_percent() -> Option<f64> {
    use std::sync::Mutex;
    static PREVIOUS: Mutex<Option<(u64, u64)>> = Mutex::new(None);

    let text = std::fs::read_to_string("/proc/stat").ok()?;
    let line = text.lines().next()?;
    let fields = line.strip_prefix("cpu")?;
    let values: Vec<u64> = fields
        .split_whitespace()
        .filter_map(|v| v.parse::<u64>().ok())
        .collect();
    // user nice system idle iowait irq softirq steal
    if values.len() < 5 {
        return None;
    }
    let idle = values[3] + values[4];
    let total: u64 = values.iter().sum();

    let mut previous = PREVIOUS.lock().ok()?;
    let result = match *previous {
        Some((prev_total, prev_idle)) if total > prev_total => {
            let total_delta = total - prev_total;
            let idle_delta = idle.saturating_sub(prev_idle);
            Some(((total_delta - idle_delta) as f64 / total_delta as f64) * 100.0)
        }
        _ => None,
    };
    *previous = Some((total, idle));
    Some(result?).filter(|p| p.is_finite())
}

// ---------------------------------------------------------------------------
// macOS: sysctl / vm_stat / ps (the development and Tauri host platform)
// ---------------------------------------------------------------------------

#[cfg(target_os = "macos")]
fn load_average() -> Option<[f64; 3]> {
    let text = output("sysctl", &["-n", "vm.loadavg"])?;
    // "{ 1.82 2.01 2.20 }"
    let numbers: Vec<f64> = text
        .trim_matches(|c: char| c == '{' || c == '}' || c.is_whitespace())
        .split_whitespace()
        .filter_map(|v| v.parse::<f64>().ok())
        .collect();
    if numbers.len() < 3 {
        return None;
    }
    Some([numbers[0], numbers[1], numbers[2]])
}

#[cfg(target_os = "macos")]
fn memory() -> Option<(u64, u64)> {
    let total = output("sysctl", &["-n", "hw.memsize"])?
        .trim()
        .parse::<u64>()
        .ok()?;
    let vm = output("vm_stat", &[])?;
    let page_size = vm
        .split("page size of ")
        .nth(1)?
        .split_whitespace()
        .next()?
        .parse::<u64>()
        .ok()?;

    let mut free_pages = 0u64;
    for line in vm.lines() {
        let Some((label, rest)) = line.split_once(':') else {
            continue;
        };
        let pages = rest
            .trim()
            .trim_end_matches('.')
            .parse::<u64>()
            .unwrap_or(0);
        if matches!(
            label.trim(),
            "Pages free" | "Pages inactive" | "Pages speculative"
        ) {
            free_pages += pages;
        }
    }
    Some((total, free_pages * page_size))
}

/// `ps` reports each process as a percentage of one core, so the sum divided
/// by the core count is the machine-wide utilisation.
#[cfg(target_os = "macos")]
fn cpu_percent() -> Option<f64> {
    let text = output("ps", &["-A", "-o", "%cpu="])?;
    let sum: f64 = text
        .lines()
        .filter_map(|v| v.trim().parse::<f64>().ok())
        .sum();
    let cores = std::thread::available_parallelism()
        .map(|n| n.get() as f64)
        .unwrap_or(1.0);
    let percent = (sum / cores).clamp(0.0, 100.0);
    if percent.is_finite() {
        Some(percent)
    } else {
        None
    }
}

// ---------------------------------------------------------------------------
// Any other platform: report only what std can tell us
// ---------------------------------------------------------------------------

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn load_average() -> Option<[f64; 3]> {
    None
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn memory() -> Option<(u64, u64)> {
    None
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn cpu_percent() -> Option<f64> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snapshot_is_complete_and_serializable() {
        let value = serde_json::to_value(snapshot()).expect("host snapshot serializes");
        assert!(value.get("cpu_cores").is_some());
        assert!(value.get("platform").is_some());
        assert!(value.to_string().len() > 2);
    }

    #[test]
    fn cpu_percent_stays_in_range_when_reported() {
        let _ = cpu_percent();
        if let Some(percent) = cpu_percent() {
            assert!((0.0..=100.0).contains(&percent), "{percent}");
        }
    }
}
