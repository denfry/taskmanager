//! Machine-wide device load from Windows' performance counters (PDH): the counters Windows' own Task Manager and
//! Resource Monitor show, readable without administrator rights. One query, collected once per collector pass.
//!
//! Rates and percentages need two samples, so the first pass after start has none: every value is `None` until it
//! can be computed, and the interface shows "—" rather than a made-up zero.

use std::collections::HashMap;

use windows::Win32::System::Performance::{
    PDH_FMT, PDH_FMT_COUNTERVALUE, PDH_FMT_COUNTERVALUE_ITEM_W, PDH_FMT_DOUBLE, PDH_HCOUNTER, PDH_HQUERY, PDH_MORE_DATA,
    PdhAddEnglishCounterW, PdhCloseQuery, PdhCollectQueryData, PdhGetFormattedCounterArrayW,
    PdhGetFormattedCounterValue, PdhOpenQueryW,
};
use windows::core::{HSTRING, PCWSTR};

/// Values above 100 are kept (a core boosting past its base speed reports more than 100 % performance).
const NOCAP100: u32 = 0x8000;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct DeviceLoad {
    /// All physical disks together, bytes read + written per second.
    pub disk_bps: Option<u64>,
    /// The share of time the disks were busy, 0..=100.
    pub disk_active: Option<f32>,
    /// All network adapters together, bytes per second.
    pub net_rx_bps: Option<u64>,
    pub net_tx_bps: Option<u64>,
    /// The busiest GPU engine, 0..=100, as Task Manager's GPU figure.
    pub gpu: Option<f32>,
    /// The processors' current speed, MHz: the base frequency times the performance share.
    pub cpu_mhz: Option<u32>,
    /// Each process's GPU figure, 0..=100, as Task Manager's GPU column: its busiest engine. Processes that use
    /// no engine are not listed.
    pub gpu_by_pid: HashMap<u32, f32>,
}

pub struct Counters {
    query: PDH_HQUERY,
    disk_bytes: Option<PDH_HCOUNTER>,
    disk_idle: Option<PDH_HCOUNTER>,
    net_rx: Option<PDH_HCOUNTER>,
    net_tx: Option<PDH_HCOUNTER>,
    gpu: Option<PDH_HCOUNTER>,
    cpu_freq: Option<PDH_HCOUNTER>,
    cpu_perf: Option<PDH_HCOUNTER>,
}

// The query is only ever used from the collector thread that made it.
unsafe impl Send for Counters {}

impl Counters {
    /// `None` when PDH can't be opened (its service broken or disabled): the devices then show "—".
    pub fn open() -> Option<Counters> {
        let mut query = PDH_HQUERY::default();
        if unsafe { PdhOpenQueryW(PCWSTR::null(), 0, &mut query) } != 0 {
            log::warn!("performance counters are unavailable");
            return None;
        }
        // A counter that does not exist on this machine (no GPU counters on some VMs) leaves only its own value empty.
        let add = |path: &str| {
            let mut c = PDH_HCOUNTER::default();
            let status = unsafe { PdhAddEnglishCounterW(query, &HSTRING::from(path), 0, &mut c) };
            if status == 0 {
                Some(c)
            } else {
                log::info!("counter {path} is unavailable (0x{status:08x})");
                None
            }
        };
        Some(Counters {
            disk_bytes: add(r"\PhysicalDisk(_Total)\Disk Bytes/sec"),
            disk_idle: add(r"\PhysicalDisk(_Total)\% Idle Time"),
            net_rx: add(r"\Network Interface(*)\Bytes Received/sec"),
            net_tx: add(r"\Network Interface(*)\Bytes Sent/sec"),
            gpu: add(r"\GPU Engine(*)\Utilization Percentage"),
            cpu_freq: add(r"\Processor Information(_Total)\Processor Frequency"),
            cpu_perf: add(r"\Processor Information(_Total)\% Processor Performance"),
            query,
        })
    }

    pub fn sample(&mut self) -> DeviceLoad {
        if unsafe { PdhCollectQueryData(self.query) } != 0 {
            return DeviceLoad::default();
        }
        let disk_idle = value(self.disk_idle, NOCAP100);
        let gpu = array(self.gpu);
        let freq = value(self.cpu_freq, 0);
        let perf = value(self.cpu_perf, NOCAP100);
        DeviceLoad {
            disk_bps: value(self.disk_bytes, 0).map(to_u64),
            disk_active: disk_idle.map(|idle| (100.0 - idle).clamp(0.0, 100.0) as f32),
            net_rx_bps: array(self.net_rx).map(|v| to_u64(v.iter().map(|(_, x)| x).sum())),
            net_tx_bps: array(self.net_tx).map(|v| to_u64(v.iter().map(|(_, x)| x).sum())),
            gpu: gpu.as_deref().map(busiest_engine),
            cpu_mhz: freq.zip(perf).map(|(f, p)| (f * p / 100.0).round().max(0.0) as u32),
            gpu_by_pid: gpu.as_deref().map(per_process).unwrap_or_default(),
        }
    }
}

impl Drop for Counters {
    fn drop(&mut self) {
        unsafe {
            PdhCloseQuery(self.query);
        }
    }
}

fn to_u64(v: f64) -> u64 {
    if v.is_finite() && v > 0.0 { v as u64 } else { 0 }
}

/// One counter's value; `None` while it has no valid sample (the first pass of a rate counter).
fn value(counter: Option<PDH_HCOUNTER>, extra: u32) -> Option<f64> {
    let mut v = PDH_FMT_COUNTERVALUE::default();
    let status =
        unsafe { PdhGetFormattedCounterValue(counter?, PDH_FMT(PDH_FMT_DOUBLE.0 | extra), None, &mut v) };
    (status == 0 && v.CStatus == 0).then_some(unsafe { v.Anonymous.doubleValue })
}

/// Every instance of a wildcard counter, by instance name. Instances come and go (a process starts using the GPU),
/// and PDH lists the current ones on each collection.
fn array(counter: Option<PDH_HCOUNTER>) -> Option<Vec<(String, f64)>> {
    let counter = counter?;
    let (mut size, mut count) = (0u32, 0u32);
    let status = unsafe { PdhGetFormattedCounterArrayW(counter, PDH_FMT_DOUBLE, &mut size, &mut count, None) };
    if status != PDH_MORE_DATA || size == 0 {
        return (status == 0).then(Vec::new);
    }
    // the names live in the same buffer, after the items
    let mut buf = vec![0u64; (size as usize).div_ceil(8)];
    let items = buf.as_mut_ptr().cast::<PDH_FMT_COUNTERVALUE_ITEM_W>();
    let status = unsafe { PdhGetFormattedCounterArrayW(counter, PDH_FMT_DOUBLE, &mut size, &mut count, Some(items)) };
    if status != 0 {
        return None;
    }
    let items = unsafe { std::slice::from_raw_parts(items, count as usize) };
    Some(
        items
            .iter()
            .filter(|i| i.FmtValue.CStatus == 0)
            .map(|i| {
                let name = unsafe { i.szName.to_string() }.unwrap_or_default();
                (name, unsafe { i.FmtValue.Anonymous.doubleValue })
            })
            .collect(),
    )
}

/// Task Manager's GPU figure: the per-process shares of each engine added up, and the busiest engine of any adapter.
/// An instance is named `pid_<n>_luid_<a>_<b>_phys_<p>_eng_<e>_engtype_<type>`; the engine is everything from `luid`.
fn busiest_engine(instances: &[(String, f64)]) -> f32 {
    let mut engines: HashMap<&str, f64> = HashMap::new();
    for (name, v) in instances {
        let engine = name.find("luid_").map_or(name.as_str(), |i| &name[i..]);
        *engines.entry(engine).or_default() += v;
    }
    engines.values().fold(0.0f64, |m, v| m.max(*v)).clamp(0.0, 100.0) as f32
}

/// The busiest engine of each process: `pid_<n>_` starts every engine instance's name.
fn per_process(instances: &[(String, f64)]) -> HashMap<u32, f32> {
    let mut out: HashMap<u32, f32> = HashMap::new();
    for (name, v) in instances {
        let Some(pid) = name.strip_prefix("pid_").and_then(|r| r.split('_').next()).and_then(|p| p.parse().ok()) else {
            continue;
        };
        if *v > 0.0 {
            let e = out.entry(pid).or_default();
            *e = e.max((*v as f32).clamp(0.0, 100.0));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_gpu_figure_is_the_busiest_engine_over_all_processes() {
        let i = |n: &str, v: f64| (n.to_string(), v);
        let v = [
            i("pid_10_luid_0x0_0x1_phys_0_eng_0_engtype_3D", 20.0),
            i("pid_11_luid_0x0_0x1_phys_0_eng_0_engtype_3D", 15.0),
            i("pid_10_luid_0x0_0x1_phys_0_eng_3_engtype_VideoDecode", 30.0),
        ];
        assert_eq!(busiest_engine(&v), 35.0);
        assert_eq!(busiest_engine(&[]), 0.0);
        assert_eq!(busiest_engine(&[i("pid_1_luid_x_eng_0", 250.0)]), 100.0);
    }

    #[test]
    fn each_process_gets_its_busiest_engine() {
        let i = |n: &str, v: f64| (n.to_string(), v);
        let m = per_process(&[
            i("pid_10_luid_0x0_0x1_phys_0_eng_0_engtype_3D", 20.0),
            i("pid_10_luid_0x0_0x1_phys_0_eng_3_engtype_VideoDecode", 30.0),
            i("pid_11_luid_0x0_0x1_phys_0_eng_0_engtype_3D", 0.0),
            i("garbage", 50.0),
        ]);
        assert_eq!(m.get(&10), Some(&30.0));
        assert_eq!(m.get(&11), None);
        assert_eq!(m.len(), 1);
    }

    #[test]
    fn a_second_sample_gives_values() {
        let mut c = Counters::open().expect("PDH");
        let first = c.sample();
        assert_eq!(first.disk_bps, None, "a rate needs two samples");
        std::thread::sleep(std::time::Duration::from_millis(1100));
        let s = c.sample();
        assert!(s.disk_bps.is_some() && s.disk_active.is_some());
        assert!(s.net_rx_bps.is_some());
        assert!(s.cpu_mhz.is_some_and(|m| m > 100), "{:?}", s.cpu_mhz);
    }
}
