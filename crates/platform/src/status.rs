//! Battery and network status for the idle panel.
//!
//! Both readings are cheap Win32 queries with no COM or WinRT setup, so the shell can poll
//! them from its timer without touching the compositor's apartment.

use windows::Win32::Networking::WinInet::InternetGetConnectedState;
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};

/// AC line is plugged in.
const AC_LINE_ONLINE: u8 = 1;
/// The battery is charging (`BATTERY_FLAG_CHARGING`).
const BATTERY_FLAG_CHARGING: u8 = 8;
/// The machine has no system battery (`BATTERY_FLAG_NO_BATTERY`).
const BATTERY_FLAG_NO_BATTERY: u8 = 128;
/// Battery percentage is unknown (`BATTERY_PERCENTAGE_UNKNOWN`).
const BATTERY_PERCENT_UNKNOWN: u8 = 255;

/// Battery charge and whether the machine is plugged in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Power {
    /// Charge in `0..=100`, or `None` when there is no battery to report.
    pub percent: Option<u8>,
    /// Whether a battery is present and charging.
    pub charging: bool,
}

/// Whether Windows reports an Internet connection.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Network {
    pub online: bool,
}

/// Reads the battery and network state. Never fails: unavailable hardware reads as no battery
/// and offline.
pub fn sample() -> (Power, Network) {
    (power(), network())
}

/// Reads the battery state with `GetSystemPowerStatus`.
pub fn power() -> Power {
    let mut raw = SYSTEM_POWER_STATUS::default();
    if unsafe { GetSystemPowerStatus(&mut raw) }.is_err() {
        return Power::default();
    }
    map_power(&raw)
}

/// Reads the network state with `InternetGetConnectedState`.
pub fn network() -> Network {
    let mut flags = Default::default();
    Network {
        online: unsafe { InternetGetConnectedState(&mut flags, None) }.is_ok(),
    }
}

fn map_power(status: &SYSTEM_POWER_STATUS) -> Power {
    let present = status.BatteryFlag & BATTERY_FLAG_NO_BATTERY == 0
        && status.BatteryLifePercent != BATTERY_PERCENT_UNKNOWN;
    if !present {
        return Power::default();
    }
    let percent = status.BatteryLifePercent.min(100);
    let charging = status.BatteryFlag & BATTERY_FLAG_CHARGING != 0
        || (status.ACLineStatus == AC_LINE_ONLINE && percent < 100);
    Power {
        percent: Some(percent),
        charging,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn raw(ac: u8, flag: u8, percent: u8) -> SYSTEM_POWER_STATUS {
        SYSTEM_POWER_STATUS {
            ACLineStatus: ac,
            BatteryFlag: flag,
            BatteryLifePercent: percent,
            SystemStatusFlag: 0,
            BatteryLifeTime: 0,
            BatteryFullLifeTime: 0,
        }
    }

    #[test]
    fn a_desktop_without_a_battery_reports_no_percentage() {
        assert_eq!(map_power(&raw(1, 128, 255)), Power::default());
        assert_eq!(map_power(&raw(0, 128, 100)), Power::default());
        assert_eq!(map_power(&raw(1, 0, 255)), Power::default());
    }

    #[test]
    fn charging_is_detected_from_the_flag_or_the_ac_line() {
        assert_eq!(
            map_power(&raw(0, 8, 42)),
            Power {
                percent: Some(42),
                charging: true
            }
        );
        assert_eq!(
            map_power(&raw(1, 0, 80)),
            Power {
                percent: Some(80),
                charging: true
            }
        );
        assert_eq!(
            map_power(&raw(0, 0, 62)),
            Power {
                percent: Some(62),
                charging: false
            }
        );
        assert_eq!(
            map_power(&raw(1, 8, 100)),
            Power {
                percent: Some(100),
                charging: true
            }
        );
    }

    #[test]
    fn percentages_are_clamped() {
        assert_eq!(map_power(&raw(0, 0, 200)).percent, Some(100));
    }
}
