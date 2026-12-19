//! How busy and warm the PC is, read on its own thread. Nothing here needs admin rights or a driver.

use crate::desktop;
use deskspace_core::{Monitor, config::Vital};
use std::{
    collections::{BTreeSet, HashMap},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering::Relaxed},
    },
    thread::sleep,
    time::{Duration, Instant},
};
use windows::{
    Wdk::Graphics::Direct3D::*,
    Win32::{
        Foundation::{FILETIME, LUID},
        NetworkManagement::IpHelper::{FreeMibTable, GetIfTable2},
        Storage::FileSystem::GetDiskFreeSpaceExW,
        System::{
            Performance::*,
            Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS},
            SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX},
            Threading::GetSystemTimes,
        },
    },
    core::{HSTRING, PCWSTR, w},
};

/// Loads in percent, temperatures in °C, memory in GB. Only the rows asked for are filled in.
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
    pub disk: Option<Disk>,
    pub network: Option<Network>,
    pub battery: Option<Battery>,
}

/// The drive Windows is on.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Disk {
    pub free_gb: u32,
    pub full: u32,
    /// None where Windows doesn't count it.
    pub busy: Option<u32>,
}

/// In KB a second, rounded so that small changes don't count as news.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Network {
    pub down: u32,
    pub up: u32,
    /// Both together, in percent of the most there was lately.
    pub busy: u32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Battery {
    pub level: u32,
    pub charging: bool,
    pub plugged: bool,
    /// Minutes, once Windows has a guess.
    pub left: Option<u32>,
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
    pub fn start(
        rows: BTreeSet<Vital>,
        monitor: Monitor,
        every: Duration,
        changed: impl Fn(Vitals) + Send + 'static,
    ) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let s = stop.clone();
        let _ = std::thread::Builder::new().stack_size(256 * 1024).spawn(move || {
            let mut sampler = Sampler::new(rows);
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
    rows: BTreeSet<Vital>,
    /// Open only if one of the rows needs counters.
    query: PDH_HQUERY,
    engines: PDH_HCOUNTER,
    zones: PDH_HCOUNTER,
    idle_disk: PDH_HCOUNTER,
    drive: HSTRING,
    adapters: Vec<D3DKMT_ADAPTERINFO>,
    /// Idle and total processor time at the last look.
    times: (u64, u64),
    /// Bytes received and sent so far, and when that was.
    traffic: ((u64, u64), Instant),
    /// The most bytes a second lately.
    peak: f64,
}

impl Sampler {
    fn new(rows: BTreeSet<Vital>) -> Self {
        let drive = std::env::var("SystemDrive").unwrap_or("C:".into());
        let mut s = Self {
            query: Default::default(),
            engines: Default::default(),
            zones: Default::default(),
            idle_disk: Default::default(),
            drive: format!("{drive}\\").into(),
            adapters: vec![],
            times: times(),
            traffic: (if rows.contains(&Vital::Network) { traffic() } else { (0, 0) }, Instant::now()),
            peak: 0.0,
            rows,
        };
        let shown = |row| s.rows.contains(&row);
        unsafe {
            // Whatever fails here simply has no values later.
            if shown(Vital::Processor) || shown(Vital::Graphics) || shown(Vital::Disk) {
                PdhOpenQueryW(PCWSTR::null(), 0, &mut s.query);
            }
            if shown(Vital::Processor) {
                PdhAddEnglishCounterW(s.query, w!(r"\Thermal Zone Information(*)\Temperature"), 0, &mut s.zones);
            }
            if shown(Vital::Disk) {
                let idle = HSTRING::from(format!(r"\LogicalDisk({drive})\% Idle Time"));
                PdhAddEnglishCounterW(s.query, &idle, 0, &mut s.idle_disk);
            }
            if shown(Vital::Graphics) {
                PdhAddEnglishCounterW(s.query, w!(r"\GPU Engine(*)\Utilization Percentage"), 0, &mut s.engines);
                s.adapters = vec![Default::default(); 16];
                let mut all = D3DKMT_ENUMADAPTERS2 { NumAdapters: 16, pAdapters: s.adapters.as_mut_ptr() };
                let found = D3DKMTEnumAdapters2(&mut all).is_ok();
                s.adapters.truncate(if found { all.NumAdapters as usize } else { 0 });
            }
            if !s.query.is_invalid() {
                PdhCollectQueryData(s.query);
            }
        }
        s
    }

    fn read(&mut self) -> Vitals {
        if !self.query.is_invalid() {
            unsafe { PdhCollectQueryData(self.query) };
        }
        let mut v = Vitals::default();
        for row in self.rows.clone() {
            match row {
                Vital::Processor => {
                    let before = std::mem::replace(&mut self.times, times());
                    let (idle, all) = (self.times.0.saturating_sub(before.0), self.times.1.saturating_sub(before.1));
                    v.cpu = if all == 0 { 0 } else { (100.0 * (1.0 - idle as f64 / all as f64)).round() as u32 };
                    // Zones are in kelvin.
                    v.cpu_temp = values(self.zones).into_iter().filter_map(|(_, k)| plausible(k - 273.0)).max();
                }
                Vital::Graphics => {
                    let (gpu, busy) = busiest(&values(self.engines));
                    v.gpu = gpu;
                    // An idle GPU may be switched off to save power, and asking could wake it.
                    let awake = self.adapters.iter().filter(|a| busy.contains(&a.AdapterLuid));
                    v.gpu_temp = awake.filter_map(temperature).max();
                }
                Vital::Memory => {
                    let mut memory =
                        MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
                    let _ = unsafe { GlobalMemoryStatusEx(&mut memory) };
                    let gb = |bytes: u64| (bytes as f32 / (1u64 << 30) as f32 * 10.0).round() / 10.0;
                    (v.used, v.total) = (gb(memory.ullTotalPhys - memory.ullAvailPhys), gb(memory.ullTotalPhys));
                }
                Vital::Disk => v.disk = self.disk(),
                Vital::Network => v.network = Some(self.network()),
                Vital::Battery => v.battery = battery(),
            }
        }
        v
    }

    fn disk(&self) -> Option<Disk> {
        let (mut free, mut total) = (0u64, 0u64);
        unsafe { GetDiskFreeSpaceExW(&self.drive, None, Some(&mut total), Some(&mut free)) }.ok()?;
        let mut idle = PDH_FMT_COUNTERVALUE::default();
        let counted = unsafe { PdhGetFormattedCounterValue(self.idle_disk, PDH_FMT_DOUBLE, None, &mut idle) } == 0;
        Some(Disk {
            free_gb: (free >> 30) as u32,
            full: (100.0 * (1.0 - free as f64 / total.max(1) as f64)).round() as u32,
            busy: counted.then(|| (100.0 - unsafe { idle.Anonymous.doubleValue }).clamp(0.0, 100.0).round() as u32),
        })
    }

    fn network(&mut self) -> Network {
        let (before, then) = std::mem::replace(&mut self.traffic, (traffic(), Instant::now()));
        let (now, at) = self.traffic;
        let seconds = (at - then).as_secs_f64().max(0.1);
        // The totals drop when an adapter goes away.
        let speed = |now: u64, before: u64| now.saturating_sub(before) as f64 / seconds;
        let (down, up) = (speed(now.0, before.0), speed(now.1, before.1));
        // Halves in about a minute. Below 1 MB a second the bar isn't full, however quiet it was before.
        self.peak = (self.peak * 0.5f64.powf(seconds / 60.0)).max(down + up).max(1_000_000.0);
        Network {
            down: calm(down / 1000.0),
            up: calm(up / 1000.0),
            busy: (100.0 * (down + up) / self.peak).round() as u32,
        }
    }
}

/// Two digits that count, the rest zeros.
fn calm(kb: f64) -> u32 {
    let step = 10f64.powf(kb.max(1.0).log10().floor() - 1.0).max(1.0);
    ((kb / step).round() * step) as u32
}

/// Bytes received and sent by every real network adapter, so a VPN's aren't counted twice.
fn traffic() -> (u64, u64) {
    let (mut table, mut sum) = (std::ptr::null_mut(), (0, 0));
    unsafe {
        if GetIfTable2(&mut table).is_ok() {
            let rows = std::slice::from_raw_parts((&raw const (*table).Table).cast(), (*table).NumEntries as usize);
            for r in rows {
                let r: &windows::Win32::NetworkManagement::IpHelper::MIB_IF_ROW2 = r;
                if r.InterfaceAndOperStatusFlags._bitfield & 1 != 0 {
                    sum = (sum.0 + r.InOctets, sum.1 + r.OutOctets);
                }
            }
            FreeMibTable(table.cast());
        }
    }
    sum
}

fn battery() -> Option<Battery> {
    let mut s = SYSTEM_POWER_STATUS::default();
    unsafe { GetSystemPowerStatus(&mut s) }.ok()?;
    // 255 is "unknown", and 128 in the flags "no battery".
    (s.BatteryLifePercent <= 100 && s.BatteryFlag & 128 == 0).then(|| Battery {
        level: s.BatteryLifePercent as u32,
        charging: s.BatteryFlag & 8 != 0,
        plugged: s.ACLineStatus == 1,
        // To five minutes: it is only a guess. All ones while there is none.
        left: (s.BatteryLifeTime != u32::MAX).then(|| (s.BatteryLifeTime + 150) / 300 * 5),
    })
}

impl Drop for Sampler {
    fn drop(&mut self) {
        unsafe {
            if !self.query.is_invalid() {
                PdhCloseQuery(self.query);
            }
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

    #[test]
    fn speeds_are_rounded_to_two_digits() {
        let calm = [0.0, 0.4, 3.6, 47.4, 123.0, 1260.0, 98_765.0].map(calm);
        assert_eq!(calm, [0, 0, 4, 47, 120, 1300, 99_000]);
    }

    #[test]
    fn only_shown_rows_are_read() {
        let mut s = Sampler::new([Vital::Memory, Vital::Network].into());
        assert!(s.query.is_invalid() && s.adapters.is_empty());
        let v = s.read();
        assert!(v.total > 0.0 && v.network.is_some());
        assert_eq!(Vitals { used: v.used, total: v.total, network: v.network, ..Default::default() }, v);
    }

    /// `cargo test --release -p deskspace reads_this_pc -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn reads_this_pc() {
        for row in Vital::ALL {
            let mut s = Sampler::new([row].into());
            sleep(Duration::from_secs(1));
            let started = Instant::now();
            s.read();
            println!("{row:?} alone takes {:?}", started.elapsed());
        }
        let mut s = Sampler::new(Vital::ALL.into());
        for _ in 0..5 {
            sleep(Duration::from_secs(1));
            let started = Instant::now();
            let v = s.read();
            println!("{v:?} in {:?}", started.elapsed());
            for a in &s.adapters {
                println!("  adapter {:?}: {:?}", a.AdapterLuid, temperature(a));
            }
        }
    }
}
