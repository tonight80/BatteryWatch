use super::*;
use std::io::{BufRead, BufReader, Seek, SeekFrom};
use windows_sys::Win32::System::Registry::*;

pub fn load_points() -> VecDeque<(u64, f64, bool)> {
    let mut result = VecDeque::new();
    if let Ok(mut f) = fs::File::open(dir().join("history.csv")) {
        let size = f.metadata().map(|m| m.len()).unwrap_or_default();
        let offset = size.saturating_sub(160_000);
        if f.seek(SeekFrom::Start(offset)).is_err() {
            return result;
        }
        for line in BufReader::new(f)
            .lines()
            .skip(if offset > 0 { 1 } else { 0 })
            .map_while(Result::ok)
        {
            let mut cols = line.split(',');
            if let (Some(t), Some(mode), Some(_), Some(w)) =
                (cols.next(), cols.next(), cols.next(), cols.next())
            {
                if let (Ok(t), Ok(v)) = (t.parse::<u64>(), w.parse::<f64>()) {
                    if t >= now().saturating_sub(86400)
                        && t <= now()
                        && v.is_finite()
                        && v >= 0.0
                        && matches!(mode, "charge" | "discharge")
                    {
                        result.push_back((t, v, mode == "charge"));
                    }
                }
            }
        }
    }
    result
}
pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}
pub fn capacities() -> (Option<i32>, Option<i32>) {
    let Ok(report) =
        windows::Devices::Power::Battery::AggregateBattery().and_then(|b| b.GetReport())
    else {
        return (None, None);
    };
    let val = |r: windows::core::Result<windows::Foundation::IReference<i32>>| {
        r.and_then(|v| v.Value()).ok().filter(|v| *v > 0)
    };
    (
        val(report.DesignCapacityInMilliwattHours()),
        val(report.FullChargeCapacityInMilliwattHours()),
    )
}
const KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
pub fn startup() -> Result<bool, u32> {
    unsafe {
        let mut size = 0;
        match RegGetValueW(
            HKEY_CURRENT_USER,
            wide(KEY).as_ptr(),
            wide("BatteryWatch").as_ptr(),
            RRF_RT_REG_SZ,
            null_mut(),
            null_mut(),
            &mut size,
        ) {
            0 => Ok(true),
            2 => Ok(false),
            e => Err(e),
        }
    }
}
pub fn toggle() -> Result<(), u32> {
    let enabled = startup()?;
    unsafe {
        let key = wide(KEY);
        let name = wide("BatteryWatch");
        let status = if enabled {
            RegDeleteKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr())
        } else {
            let exe = std::env::current_exe().map_err(|_| 2u32)?;
            let value = wide(&format!("\u{22}{}\u{22} --tray", exe.display()));
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                key.as_ptr(),
                name.as_ptr(),
                REG_SZ,
                value.as_ptr().cast(),
                (value.len() * 2) as u32,
            )
        };
        if status == 0 {
            Ok(())
        } else {
            Err(status)
        }
    }
}
