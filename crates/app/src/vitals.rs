//! How busy and warm the PC is, read on its own thread. Nothing here needs admin rights or a driver.

use crate::desktop;
use deskspace_core::Monitor;
use std::{
    collections::HashMap,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering::Relaxed},
    },
    thread::sleep,
    time::Duration,
};
use windows::{
    Wdk::Graphics::Direct3D::*,
    Win32::{
        Foundation::{FILETIME, LUID},
        System::{
            Performance::*,
            SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX},
            Threading::GetSystemTimes,
        },
    },
    core::{PCWSTR, w},
};

/// Loads in percent, temperatures in °C, memory in GB.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Vitals {
    pub cpu: u32,
    pub cpu_temp: Option<u32>,
    /// The busiest GPU's busiest part, as in Task Manager.
    pub gpu: u32,
    /// The warmest GPU that is doing something.
    pub gpu_temp: Option<u32>,
    pub used: f32,
    pub total: f32,
}

/// Runs until dropped.
pub struct Watcher(Arc<AtomicBool>);

impl Drop for Watcher {
    fn drop(&mut self) {
        self.0.store(true, Relaxed);
    }
}

impl Watcher {
    /// Looks `every` so often while the monitor can be seen. `changed` is called when there is something new.
    pub fn start(monitor: Monitor, every: Duration, changed: impl Fn(Vitals) + Send + 'static) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let s = stop.clone();
        let _ = std::thread::Builder::new().stack_size(256 * 1024).spawn(move || {
            let mut sampler = Sampler::new();
            let mut last = None;
            sleep(Duration::from_secs(1)); // loads are what happened between two looks
            while !s.load(Relaxed) {
                if !desktop::covered(std::slice::from_ref(&monitor))[0] {
                    let now = sampler.read();
                    if last.replace(now) != Some(now) {
                        changed(now);
                    }
                }
                sleep(every);
            }
        });
        Self(stop)
    }
}

struct Sampler {
    query: PDH_HQUERY,
    engines: PDH_HCOUNTER,
    zones: PDH_HCOUNTER,
    adapters: Vec<D3DKMT_ADAPTERINFO>,
    /// Idle and total processor time at the last look.
    times: (u64, u64),
}

impl Sampler {
    fn new() -> Self {
        let mut s = Self {
            query: Default::default(),
            engines: Default::default(),
            zones: Default::default(),
            adapters: vec![Default::default(); 16],
            times: times(),
        };
        unsafe {
            // Whatever fails here simply has no values later.
            PdhOpenQueryW(PCWSTR::null(), 0, &mut s.query);
            PdhAddEnglishCounterW(s.query, w!(r"\GPU Engine(*)\Utilization Percentage"), 0, &mut s.engines);
            PdhAddEnglishCounterW(s.query, w!(r"\Thermal Zone Information(*)\Temperature"), 0, &mut s.zones);
            PdhCollectQueryData(s.query);
            let mut all = D3DKMT_ENUMADAPTERS2 { NumAdapters: 16, pAdapters: s.adapters.as_mut_ptr() };
            let found = D3DKMTEnumAdapters2(&mut all).is_ok();
            s.adapters.truncate(if found { all.NumAdapters as usize } else { 0 });
        }
        s
    }

    fn read(&mut self) -> Vitals {
        unsafe { PdhCollectQueryData(self.query) };
        let before = std::mem::replace(&mut self.times, times());
        let (idle, all) = (self.times.0.saturating_sub(before.0), self.times.1.saturating_sub(before.1));
        let (gpu, busy) = busiest(&values(self.engines));
        let mut memory = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
        let _ = unsafe { GlobalMemoryStatusEx(&mut memory) };
        let gb = |bytes: u64| (bytes as f32 / (1u64 << 30) as f32 * 10.0).round() / 10.0;
        // Zones are in kelvin.
        let zones = values(self.zones).into_iter().filter_map(|(_, k)| plausible(k - 273.0));
        Vitals {
            cpu: if all == 0 { 0 } else { (100.0 * (1.0 - idle as f64 / all as f64)).round() as u32 },
            cpu_temp: zones.max(),
            gpu,
            // An idle GPU may be switched off to save power, and asking could wake it.
            gpu_temp: self.adapters.iter().filter(|a| busy.contains(&a.AdapterLuid)).filter_map(temperature).max(),
            used: gb(memory.ullTotalPhys - memory.ullAvailPhys),
            total: gb(memory.ullTotalPhys),
        }
    }
}

impl Drop for Sampler {
    fn drop(&mut self) {
        unsafe {
            PdhCloseQuery(self.query);
            for a in &self.adapters {
                let _ = D3DKMTCloseAdapter(&D3DKMT_CLOSEADAPTER { hAdapter: a.hAdapter });
            }
        }
    }
}

fn plausible(celsius: f64) -> Option<u32> {
    (1.0..=125.0).contains(&celsius).then(|| celsius.round() as u32)
}

/// Idle and total processor time since the start.
fn times() -> (u64, u64) {
    let (mut idle, mut kernel, mut user) = Default::default();
    let _ = unsafe { GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user)) };
    let t = |f: FILETIME| (f.dwHighDateTime as u64) << 32 | f.dwLowDateTime as u64;
    (t(idle), t(kernel) + t(user)) // kernel time includes idle time
}

/// The values above zero of every instance of a counter.
fn values(counter: PDH_HCOUNTER) -> Vec<(String, f64)> {
    let (mut bytes, mut count) = (0, 0);
    unsafe {
        PdhGetFormattedCounterArrayW(counter, PDH_FMT_DOUBLE, &mut bytes, &mut count, None);
        // The names are stored after the items, in the same buffer.
        let mut items =
            vec![PDH_FMT_COUNTERVALUE_ITEM_W::default(); bytes as usize / size_of::<PDH_FMT_COUNTERVALUE_ITEM_W>() + 1];
        if PdhGetFormattedCounterArrayW(counter, PDH_FMT_DOUBLE, &mut bytes, &mut count, Some(items.as_mut_ptr())) != 0 {
            return vec![];
        }
        items[..count as usize]
            .iter()
            .filter(|i| i.FmtValue.CStatus <= 1 && i.FmtValue.Anonymous.doubleValue > 0.0)
            .map(|i| (i.szName.to_string().unwrap_or_default(), i.FmtValue.Anonymous.doubleValue))
            .collect()
    }
}

/// How busy the busiest part of any GPU is, and which GPUs do anything. Each name is a process and a part it uses:
/// `pid_4_luid_0x00000000_0x00015829_phys_0_eng_0_engtype_3D`.
fn busiest(engines: &[(String, f64)]) -> (u32, Vec<LUID>) {
    let (mut parts, mut busy) = (HashMap::new(), vec![]);
    for (name, load) in engines {
        let Some((_, part)) = name.split_once("_luid_") else { continue };
        *parts.entry(part).or_insert(0.0) += load;
        let mut ids = part.split('_').map(|n| u32::from_str_radix(n.trim_start_matches("0x"), 16));
        if let (Some(Ok(high)), Some(Ok(low))) = (ids.next(), ids.next()) {
            busy.push(LUID { LowPart: low, HighPart: high as i32 });
        }
    }
    (parts.into_values().fold(0.0, f64::max).min(100.0).round() as u32, busy)
}

fn temperature(a: &D3DKMT_ADAPTERINFO) -> Option<u32> {
    let mut data = D3DKMT_ADAPTER_PERFDATA::default();
    let mut ask = D3DKMT_QUERYADAPTERINFO {
        hAdapter: a.hAdapter,
        Type: KMTQAITYPE_ADAPTERPERFDATA,
        pPrivateDriverData: (&raw mut data).cast(),
        PrivateDriverDataSize: size_of_val(&data) as u32,
    };
    // In tenths of a degree; 0 from a GPU that doesn't say.
    unsafe { D3DKMTQueryAdapterInfo(&mut ask) }.is_ok().then(|| plausible(data.Temperature as f64 / 10.0))?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_gpu_is_as_busy_as_its_busiest_part() {
        let one = |pid, low, engine, load| (format!("pid_{pid}_luid_0x00000000_0x0000{low}_phys_0_eng_{engine}"), load);
        let (load, busy) =
            busiest(&[one(1, "00AB", 0, 30.0), one(2, "00AB", 0, 25.4), one(1, "00AB", 1, 50.0), one(1, "00CD", 0, 9.0)]);
        assert_eq!(load, 55);
        assert_eq!(busy.last(), Some(&LUID { LowPart: 0xCD, HighPart: 0 }));
        assert_eq!(busiest(&[]), (0, vec![]));
    }

    /// `cargo test --release -p deskspace reads_this_pc -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn reads_this_pc() {
        let mut s = Sampler::new();
        for _ in 0..5 {
            sleep(Duration::from_secs(1));
            let started = std::time::Instant::now();
            let v = s.read();
            println!("{v:?} in {:?}", started.elapsed());
            for a in &s.adapters {
                println!("  adapter {:?}: {:?}", a.AdapterLuid, temperature(a));
            }
        }
    }
}
