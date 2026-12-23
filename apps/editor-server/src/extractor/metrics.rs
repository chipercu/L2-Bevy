use super::*;
#[derive(Default)]
pub struct Sample(Option<(std::time::Instant, f64)>);
impl Sample {
    pub fn read(&mut self) -> R<V> {
        let now = std::time::Instant::now();
        let (rss, total, free, cpu) = snapshot()?;
        let pct = self.0.replace((now, cpu)).map_or(0., |(time, last)| {
            100. * (cpu - last).max(0.) / now.duration_since(time).as_secs_f64().max(1e-6)
        });
        Ok(
            json!({"rss":rss,"totalRam":total,"freeRam":free,"cpuCorePercent":pct,"logical":std::thread::available_parallelism()?.get()}),
        )
    }
}
#[cfg(windows)]
fn snapshot() -> R<(u64, u64, u64, f64)> {
    use windows_sys::Win32::{
        Foundation::FILETIME,
        System::{
            ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS},
            SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX},
            Threading::{GetCurrentProcess, GetProcessTimes},
        },
    };
    let mut ram = MEMORYSTATUSEX {
        dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    let mut mem = PROCESS_MEMORY_COUNTERS {
        cb: std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32,
        ..Default::default()
    };
    let [mut start, mut end, mut kernel, mut user] = [FILETIME::default(); 4];
    // Pseudo-handle for this process only. All output buffers live through each call.
    unsafe {
        let current = GetCurrentProcess();
        if GlobalMemoryStatusEx(&mut ram) == 0
            || GetProcessMemoryInfo(current, &mut mem, mem.cb) == 0
            || GetProcessTimes(current, &mut start, &mut end, &mut kernel, &mut user) == 0
        {
            return Err(std::io::Error::last_os_error().into());
        }
    }
    let seconds = |t: FILETIME| {
        ((u64::from(t.dwHighDateTime) << 32) | u64::from(t.dwLowDateTime)) as f64 * 1e-7
    };
    Ok((
        mem.WorkingSetSize as u64,
        ram.ullTotalPhys,
        ram.ullAvailPhys,
        seconds(kernel) + seconds(user),
    ))
}
#[cfg(target_os = "linux")]
fn snapshot() -> R<(u64, u64, u64, f64)> {
    let value = |s: &str, key: &str| -> R<u64> {
        Ok(s.lines()
            .find_map(|l| l.strip_prefix(key))
            .and_then(|v| v.split_whitespace().next())
            .ok_or("memory metric unavailable")?
            .parse::<u64>()?
            * 1024)
    };
    let mem = fs::read_to_string("/proc/meminfo")?;
    let cpu = fs::read_to_string("/proc/self/schedstat")?;
    Ok((
        value(&fs::read_to_string("/proc/self/status")?, "VmRSS:")?,
        value(&mem, "MemTotal:")?,
        value(&mem, "MemAvailable:")?,
        cpu.split_whitespace()
            .next()
            .ok_or("cpu time")?
            .parse::<f64>()?
            * 1e-9,
    ))
}
#[cfg(not(any(windows, target_os = "linux")))]
fn snapshot() -> R<(u64, u64, u64, f64)> {
    Err("metrics unavailable".into())
}
