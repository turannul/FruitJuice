use crate::state::DaemonEvent;
use idevice::IdeviceService;
use idevice::provider::UsbmuxdProvider;
use idevice::services::diagnostics_relay::DiagnosticsRelayClient;
use idevice::services::notification_proxy::NotificationProxyClient;
use tokio::sync::mpsc;
use tokio::task::JoinHandle;

#[derive(Debug, Clone)]
pub struct BatteryStats {
    pub cap: u8,
    pub status: String,
    pub serial: String,
    pub manufacturer_data: String,
    pub voltage: i32,
    pub cycles: i32,
    pub charge_full_design: i32,
    pub charge_full: i32,
    pub charge_now: i32,
    pub current_now: i32,
    pub power_now: i32,
    pub time_to_empty: i32,
    pub time_to_full: i32,
    pub health_percent: i32,
    pub raw_capacity: i32,
    pub adapter_watts: i32,
    pub adapter_voltage: i32,
    pub is_wireless: bool,
    pub self_reported_model: Option<String>,
    pub temperature_c: Option<i64>,
    pub operating_hours: Option<u64>,
    pub charger_vbus_mv: Option<i64>,
    pub charger_ibus_ma: Option<i64>,
    pub charger_power_mw: Option<i64>,
    pub charging_voltage_mv: Option<i64>,
    pub charging_current_ma: Option<i64>,
    pub charger_efficiency_pct: Option<i64>,
    pub present: bool,
    pub capacity_level: i32,
    pub health_mode: i32,
}

pub const UNKNOWN_I64: i64 = i64::MIN;
pub const UNKNOWN_U64: u64 = u64::MAX;

#[expect(
    clippy::map_or_identity,
    reason = "project requires explicit Option handling"
)]
pub fn signed_or_unknown(value: Option<i64>) -> i64 {
    value.map_or(UNKNOWN_I64, |v| v)
}

#[expect(
    clippy::map_or_identity,
    reason = "project requires explicit Option handling"
)]
pub fn unsigned_or_unknown(value: Option<u64>) -> u64 {
    value.map_or(UNKNOWN_U64, |v| v)
}

#[derive(Debug, PartialEq, Eq)]
pub struct PackTelemetry {
    pub temperature_c: Option<i64>,
    pub operating_hours: Option<u64>,
}

fn pack_telemetry(pack: &plist::Dictionary) -> PackTelemetry {
    let battery = pack.get("BatteryData").and_then(|v| v.as_dictionary());
    let temperature = battery
        .and_then(|d| d.get("Temperature"))
        .and_then(|v| v.as_signed_integer());
    let virtual_temperature = battery
        .and_then(|d| d.get("VirtualTemperature"))
        .and_then(|v| v.as_signed_integer());
    let operating_hours = battery
        .and_then(|d| d.get("LifetimeData"))
        .and_then(|v| v.as_dictionary())
        .and_then(|d| d.get("TotalOperatingTime"))
        .and_then(|v| v.as_unsigned_integer());

    PackTelemetry {
        temperature_c: temperature.or(virtual_temperature),
        operating_hours,
    }
}

pub fn battery_installed(smart_battery: &plist::Dictionary) -> bool {
    smart_battery
        .get("BatteryInstalled")
        .and_then(|v| v.as_boolean())
        .is_some_and(|value| value)
}

pub fn power_now_microwatts(smart_battery: &plist::Dictionary) -> Option<i64> {
    let battery_power = smart_battery
        .get("BatteryData")
        .and_then(|v| v.as_dictionary())
        .and_then(|d| d.get("BatteryPower"))
        .and_then(|v| v.as_signed_integer());
    battery_power.map(|mw| mw * 1000)
}

pub fn derive_capacity_level(capacity: u8, status: &str) -> i32 {
    match () {
        _ if capacity <= 5 => 1,
        _ if capacity <= 20 => 2,
        _ if capacity >= 100 || status.starts_with('F') => 5,
        _ if capacity >= 95 => 4,
        _ => 3,
    }
}

pub fn derive_health_mode(stats: &BatteryStats) -> i32 {
    if stats.cap == 0 && status_is_discharging(&stats.status) {
        3
    } else {
        0
    }
}

fn status_is_discharging(status: &str) -> bool {
    status.starts_with('D')
}

fn charger_telemetry(charger: &plist::Dictionary) -> [Option<i64>; 6] {
    let data = charger
        .get("IORegistry")
        .and_then(|v| v.as_dictionary())
        .and_then(|d| d.get("ChargerData"))
        .and_then(|v| v.as_dictionary());
    let read = |key| {
        data.and_then(|d| d.get(key))
            .and_then(|v| v.as_signed_integer())
    };

    [
        read("ChargerVBUS"),
        read("ChargerIBUS"),
        read("ChargerPower"),
        read("ChargingVoltage"),
        read("ChargingCurrent"),
        read("ChargerEfficiency"),
    ]
}

impl BatteryStats {
    pub fn format_health(&self) -> String {
        if self.health_percent >= 0 {
            format!("{}%", self.health_percent)
        } else {
            "N/A".to_string()
        }
    }

    pub fn companion_synthetic(
        cap: u8,
        is_charging: bool,
        serial: String,
        model: Option<String>,
    ) -> Self {
        let status = match (is_charging, cap) {
            (true, _) => "Charging",
            (false, 100) => "Full",
            _ => "Discharging",
        }
        .to_string();
        Self {
            cap,
            status,
            manufacturer_data: String::new(),
            voltage: 4_000_000,
            cycles: 0,
            charge_full_design: 1_000_000,
            charge_full: 1_000_000,
            charge_now: (cap as i32) * 10_000,
            current_now: 0,
            power_now: 0,
            time_to_empty: 0,
            time_to_full: 0,
            health_percent: 100,
            raw_capacity: cap as i32,
            adapter_watts: 0,
            adapter_voltage: 0,
            is_wireless: false,
            serial,
            self_reported_model: model,
            present: true,
            capacity_level: 0,
            health_mode: 0,
            temperature_c: None,
            operating_hours: None,
            charger_vbus_mv: None,
            charger_ibus_ma: None,
            charger_power_mw: None,
            charging_voltage_mv: None,
            charging_current_ma: None,
            charger_efficiency_pct: None,
        }
    }

    pub fn unqueried_battery_stats() -> Self {
        Self {
            cap: 0,
            status: "Unknown".to_string(),
            serial: String::new(),
            manufacturer_data: String::new(),
            voltage: 0,
            cycles: 0,
            charge_full_design: 0,
            charge_full: 0,
            charge_now: 0,
            current_now: 0,
            power_now: 0,
            time_to_empty: 0,
            time_to_full: 0,
            health_percent: -1,
            raw_capacity: 0,
            adapter_watts: 0,
            adapter_voltage: 0,
            is_wireless: false,
            self_reported_model: None,
            present: false,
            capacity_level: 0,
            health_mode: 0,
            temperature_c: None,
            operating_hours: None,
            charger_vbus_mv: None,
            charger_ibus_ma: None,
            charger_power_mw: None,
            charging_voltage_mv: None,
            charging_current_ma: None,
            charger_efficiency_pct: None,
        }
    }
}

pub async fn query_battery(provider: &UsbmuxdProvider) -> Option<BatteryStats> {
    let mut diag = match DiagnosticsRelayClient::connect(provider).await {
        Ok(c) => c,
        Err(e) => match DiagnosticsRelayClient::connect(provider).await {
            Ok(c) => c,
            Err(_) => {
                eprintln!(
                    "[ERR] DiagnosticsRelayClient connect failed for [...{}]: {}",
                    crate::companion::mask_udid(&provider.udid),
                    e
                );
                return None;
            }
        },
    };

    let self_reported_model =
        if let Ok(Some(prod)) = diag.ioregistry(None, Some("product"), None).await {
            prod.get("product-name")
                .or_else(|| prod.get("product-description"))
                .and_then(|v| match v {
                    plist::Value::Data(d) => {
                        let s = String::from_utf8_lossy(d)
                            .trim_matches('\0')
                            .trim()
                            .to_string();
                        if s.is_empty() { None } else { Some(s) }
                    }
                    plist::Value::String(s) => {
                        let s = s.trim().to_string();
                        if s.is_empty() { None } else { Some(s) }
                    }
                    _ => None,
                })
        } else {
            None
        };

    let diag_dict = match diag.ioregistry(None, Some("AppleSmartBattery"), None).await {
        Ok(Some(d)) => d,
        Ok(None) => {
            eprintln!(
                "[ERR] AppleSmartBattery entry returned None for [...{}]",
                crate::companion::mask_udid(&provider.udid)
            );
            return None;
        }
        Err(e) => {
            eprintln!(
                "[ERR] Failed to query AppleSmartBattery for [...{}]: {}",
                crate::companion::mask_udid(&provider.udid),
                e
            );
            return None;
        }
    };

    let pack = match diag
        .ioregistry(None, Some("AppleSmartBatteryPack"), None)
        .await
    {
        Ok(Some(d)) => pack_telemetry(&d),
        Ok(None) => {
            eprintln!("[WARN] AppleSmartBatteryPack entry returned None; telemetry unknown");
            PackTelemetry {
                temperature_c: None,
                operating_hours: None,
            }
        }
        Err(e) => {
            eprintln!("[WARN] AppleSmartBatteryPack query failed; telemetry unknown: {e}");
            PackTelemetry {
                temperature_c: None,
                operating_hours: None,
            }
        }
    };

    let charger = match diag.ioregistry(None, Some("AppleChargerData"), None).await {
        Ok(Some(d)) => charger_telemetry(&d),
        Ok(None) => {
            eprintln!("[WARN] AppleChargerData entry returned None; charger telemetry unknown");
            [None; 6]
        }
        Err(e) => {
            eprintln!("[WARN] AppleChargerData query failed; charger telemetry unknown: {e}");
            [None; 6]
        }
    };
    let [
        charger_vbus_mv,
        charger_ibus_ma,
        charger_power_mw,
        charging_voltage_mv,
        charging_current_ma,
        charger_efficiency_pct,
    ] = charger;

    let cap = match diag_dict
        .get("CurrentCapacity")
        .and_then(|v| v.as_unsigned_integer())
    {
        Some(v) => v as u8,
        None => 0,
    };

    let serial = diag_dict
        .get("Serial")
        .and_then(|v| v.as_string())
        .map_or_else(String::new, String::from);

    let manufacturer_data = diag_dict
        .get("ManufacturerData")
        .and_then(|v| v.as_data())
        .map_or_else(String::new, |raw| {
            let visible: &[u8] = match raw.iter().position(|&b| b == 0) {
                Some(end) => &raw[..end],
                None => raw,
            };
            if visible.iter().all(|&b| (0x20..=0x7e).contains(&b)) {
                String::from_utf8_lossy(visible).into_owned()
            } else {
                String::new()
            }
        });

    let is_charging = diag_dict
        .get("IsCharging")
        .and_then(|v| v.as_boolean())
        .is_some_and(|value| value);

    let is_connected = diag_dict
        .get("ExternalConnected")
        .and_then(|v| v.as_boolean())
        .is_some_and(|value| value);

    let is_full = diag_dict
        .get("FullyCharged")
        .and_then(|v| v.as_boolean())
        .is_some_and(|value| value);

    let status = match () {
        _ if is_full || cap >= 100 => "Full",
        _ if is_charging => "Charging",
        _ if is_connected => "Not charging",
        _ => "Discharging",
    };

    let voltage = match diag_dict.get("Voltage").and_then(|v| v.as_signed_integer()) {
        Some(v) => v as i32 * 1000,
        None => 0,
    };

    let cycles = match diag_dict
        .get("CycleCount")
        .and_then(|v| v.as_signed_integer())
    {
        Some(v) => v as i32,
        None => 0,
    };

    let amperage = match diag_dict
        .get("Amperage")
        .or_else(|| diag_dict.get("InstantAmperage"))
        .and_then(|v| v.as_signed_integer())
    {
        Some(v) => v as i32,
        None => 0,
    };
    let current_now = amperage * 1000;

    let power_now = match power_now_microwatts(&diag_dict) {
        Some(v) => v as i32,
        None => 0,
    };

    let time_remaining = match diag_dict
        .get("TimeRemaining")
        .or_else(|| diag_dict.get("AvgTimeToEmpty"))
        .and_then(|v| v.as_signed_integer())
    {
        Some(v) => v as i32,
        None => 0,
    };

    let rem_secs = time_remaining * 60;
    let (time_to_empty, time_to_full) = match is_charging {
        true => (0, rem_secs),
        false => (rem_secs, 0),
    };

    let (charge_full_design, charge_full, charge_now, raw_capacity) = {
        let bdata = diag_dict.get("BatteryData").and_then(|v| v.as_dictionary());

        let cfd = match bdata
            .and_then(|d| d.get("DesignCapacity"))
            .or_else(|| diag_dict.get("DesignCapacity"))
            .and_then(|v| v.as_signed_integer())
        {
            Some(v) => v as i32 * 1000,
            None => 0,
        };
        let cf = match bdata
            .and_then(|d| d.get("NominalChargeCapacity"))
            .or_else(|| diag_dict.get("NominalChargeCapacity"))
            .and_then(|v| v.as_signed_integer())
        {
            Some(v) => v as i32 * 1000,
            None => 0,
        };
        let cn = match bdata
            .and_then(|d| d.get("RemainingCapacity"))
            .or_else(|| diag_dict.get("AppleRawCurrentCapacity"))
            .and_then(|v| v.as_signed_integer())
        {
            Some(v) => v as i32 * 1000,
            None => 0,
        };
        let rc = match bdata
            .and_then(|d| d.get("AbsoluteCapacity"))
            .and_then(|v| v.as_signed_integer())
        {
            Some(v) => v as i32,
            None => 0,
        };
        (cfd, cf, cn, rc)
    };

    let health_percent = match (charge_full_design, charge_full) {
        (d, f) if d > 0 && f > 0 => ((f as f64 / d as f64) * 100.0) as i32,
        _ => -1,
    };

    let adapter = diag_dict
        .get("AdapterDetails")
        .and_then(|v| v.as_dictionary());

    let adapter_watts = match adapter
        .and_then(|d| d.get("Watts"))
        .and_then(|v| v.as_signed_integer())
    {
        Some(v) => v as i32,
        None => 0,
    };

    let adapter_voltage = match adapter
        .and_then(|d| d.get("AdapterVoltage"))
        .and_then(|v| v.as_signed_integer())
    {
        Some(v) => v as i32,
        None => 0,
    };

    let is_wireless = adapter
        .and_then(|d| d.get("IsWireless"))
        .and_then(|v| v.as_boolean())
        .is_some_and(|value| value);

    Some(BatteryStats {
        cap,
        status: status.to_string(),
        serial,
        manufacturer_data,
        voltage,
        cycles,
        charge_full_design,
        charge_full,
        charge_now,
        current_now,
        power_now,
        time_to_empty,
        time_to_full,
        health_percent,
        raw_capacity,
        adapter_watts,
        adapter_voltage,
        is_wireless,
        self_reported_model,
        present: battery_installed(&diag_dict),
        capacity_level: derive_capacity_level(cap, status),
        health_mode: derive_health_mode(&BatteryStats {
            cap,
            status: status.to_string(),
            ..BatteryStats::unqueried_battery_stats()
        }),
        temperature_c: pack.temperature_c,
        operating_hours: pack.operating_hours,
        charger_vbus_mv,
        charger_ibus_ma,
        charger_power_mw,
        charging_voltage_mv,
        charging_current_ma,
        charger_efficiency_pct,
    })
}

pub fn spawn_battery_observer(
    provider: UsbmuxdProvider,
    tx: mpsc::UnboundedSender<DaemonEvent>,
) -> JoinHandle<()> {
    tokio::spawn(async move {
        let mut fails = 0;

        loop {
            let mut notif = match NotificationProxyClient::connect(&provider).await {
                Ok(c) => {
                    fails = 0;
                    c
                }
                Err(e) => {
                    fails += 1;
                    if fails > 3 {
                        eprintln!(
                            "[ERR] giving up observing [...{}] after {} attempts: {}",
                            crate::companion::mask_udid(&provider.udid),
                            fails,
                            e
                        );
                        return;
                    }
                    continue;
                }
            };

            if let Err(e) = notif
                .observe_notification("com.apple.system.powersources")
                .await
            {
                eprintln!(
                    "[WARN] Failed to observe powersources for [...{}]: {}",
                    crate::companion::mask_udid(&provider.udid),
                    e
                );
            }
            if let Err(e) = notif
                .observe_notification("com.apple.system.powersources.percent")
                .await
            {
                eprintln!(
                    "[WARN] Failed to observe percent for [...{}]: {}",
                    crate::companion::mask_udid(&provider.udid),
                    e
                );
            }

            loop {
                match notif.receive_notification().await {
                    Ok(name) => {
                        if name.starts_with("com.apple.system.powersources") {
                            let _ = tx.send(DaemonEvent::BatteryPush {
                                udid: provider.udid.clone(),
                            });
                        }
                    }
                    Err(e) => {
                        eprintln!(
                            "[WARN] NotificationProxy connection closed for [...{}]: {}. Reconnecting.",
                            crate::companion::mask_udid(&provider.udid),
                            e
                        );
                        break;
                    }
                }
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::{
        BatteryStats, PackTelemetry, battery_installed, charger_telemetry, derive_capacity_level,
        derive_health_mode, pack_telemetry, power_now_microwatts,
    };

    fn integer(value: i64) -> plist::Value {
        plist::Value::from(value)
    }

    fn pack() -> plist::Dictionary {
        let lifetime =
            plist::Dictionary::from_iter([("TotalOperatingTime".to_string(), integer(34816))]);
        let battery = plist::Dictionary::from_iter([
            ("Temperature".to_string(), integer(3159)),
            ("VirtualTemperature".to_string(), integer(2959)),
            (
                "LifetimeData".to_string(),
                plist::Value::Dictionary(lifetime),
            ),
        ]);
        plist::Dictionary::from_iter([(
            "BatteryData".to_string(),
            plist::Value::Dictionary(battery),
        )])
    }

    fn charger() -> plist::Dictionary {
        let data = plist::Dictionary::from_iter([
            ("ChargerVBUS".to_string(), integer(8607)),
            ("ChargerIBUS".to_string(), integer(1110)),
            ("ChargerPower".to_string(), integer(9553)),
            ("ChargingVoltage".to_string(), integer(4234)),
            ("ChargingCurrent".to_string(), integer(2085)),
            ("ChargerEfficiency".to_string(), integer(90)),
        ]);
        let registry = plist::Dictionary::from_iter([(
            "ChargerData".to_string(),
            plist::Value::Dictionary(data),
        )]);
        plist::Dictionary::from_iter([(
            "IORegistry".to_string(),
            plist::Value::Dictionary(registry),
        )])
    }

    #[test]
    fn pack_telemetry_reads_raw_nested_values() {
        assert_eq!(
            pack_telemetry(&pack()),
            PackTelemetry {
                temperature_c: Some(3159),
                operating_hours: Some(34816),
            }
        );
    }

    #[test]
    fn pack_telemetry_uses_virtual_temperature_when_actual_is_absent() {
        let mut pack = pack();
        let Some(plist::Value::Dictionary(battery)) = pack.get_mut("BatteryData") else {
            panic!("test fixture is missing BatteryData");
        };
        battery.remove("Temperature");
        assert_eq!(pack_telemetry(&pack).temperature_c, Some(2959));
    }

    #[test]
    fn pack_telemetry_preserves_missing_values() {
        assert_eq!(
            pack_telemetry(&plist::Dictionary::new()),
            PackTelemetry {
                temperature_c: None,
                operating_hours: None,
            }
        );
    }

    #[test]
    fn charger_telemetry_reads_measured_charger_values() {
        assert_eq!(
            charger_telemetry(&charger()),
            [
                Some(8607),
                Some(1110),
                Some(9553),
                Some(4234),
                Some(2085),
                Some(90),
            ]
        );
    }

    #[test]
    fn charger_telemetry_preserves_missing_values() {
        assert_eq!(
            charger_telemetry(&plist::Dictionary::new()),
            [None, None, None, None, None, None]
        );
    }

    fn stats() -> BatteryStats {
        BatteryStats::unqueried_battery_stats()
    }

    fn dict(entries: &[(&str, plist::Value)]) -> plist::Dictionary {
        plist::Dictionary::from_iter(entries.iter().map(|(k, v)| ((*k).to_owned(), v.clone())))
    }

    #[test]
    fn power_now_reads_nested_battery_power() {
        // The live value lives under BatteryData, not at the top level.
        let battery = dict(&[
            ("BatteryPower", plist::Value::from(-192)),
            ("Voltage", plist::Value::from(3703)),
            ("CurrentNow", plist::Value::from(52000)),
        ]);
        let smart = dict(&[("BatteryData", plist::Value::Dictionary(battery))]);

        assert_eq!(
            power_now_microwatts(&smart),
            Some(-192 * 1000),
            "nested BatteryPower must win over the V*I fallback"
        );
    }

    #[test]
    fn power_now_uses_signed_battery_power_while_charging() {
        let battery = dict(&[("BatteryPower", plist::Value::from(1302))]);
        let smart = dict(&[("BatteryData", plist::Value::Dictionary(battery))]);

        assert_eq!(power_now_microwatts(&smart), Some(1302 * 1000));
    }

    #[test]
    fn power_now_is_unknown_when_device_reports_no_power() {
        assert_eq!(
            power_now_microwatts(&plist::Dictionary::new()),
            None,
            "absent data must stay unknown, not become a magnitude"
        );
    }

    #[test]
    fn present_follows_device_battery_installed() {
        let installed = dict(&[("BatteryInstalled", plist::Value::Boolean(true))]);
        let removed = dict(&[("BatteryInstalled", plist::Value::Boolean(false))]);

        assert!(battery_installed(&installed));
        assert!(!battery_installed(&removed));
        assert!(
            !battery_installed(&plist::Dictionary::new()),
            "an unqueried battery must not claim to be present"
        );
    }

    #[test]
    fn a_reporting_companion_is_present() {
        let stats = BatteryStats::companion_synthetic(66, false, "G2GR63LR97".to_owned(), None);
        assert!(
            stats.present,
            "a companion reporting capacity is an installed battery"
        );
    }

    #[test]
    fn capacity_level_is_derived_by_the_daemon() {
        assert_eq!(derive_capacity_level(3, "Discharging"), 1, "critical");
        assert_eq!(derive_capacity_level(20, "Discharging"), 2, "low");
        assert_eq!(derive_capacity_level(50, "Discharging"), 3, "normal");
        assert_eq!(derive_capacity_level(100, "Full"), 5, "full");
    }

    #[test]
    fn health_is_unknown_unless_the_device_reports_dead() {
        let dead = stats();
        let mut dead = dead;
        dead.cap = 0;
        dead.status = "Discharging".to_owned();
        assert_eq!(derive_health_mode(&dead), 3, "POWER_SUPPLY_HEALTH_DEAD");

        let charged = stats();
        let mut charged = charged;
        charged.cap = 90;
        charged.status = "Charging".to_owned();
        assert_eq!(
            derive_health_mode(&charged),
            0,
            "POWER_SUPPLY_HEALTH_UNKNOWN"
        );
    }
}
