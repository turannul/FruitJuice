use crate::battery::{BatteryStats, signed_or_unknown, unsigned_or_unknown};
use crate::snapshot::DeviceSnapshot;
use std::fs;
use std::path::Path;

pub struct SysfsNodes<'a> {
    pub add: &'a str,
    pub update: &'a str,
}

pub fn update_from_snapshot(
    snapshot: &DeviceSnapshot,
    nodes: &SysfsNodes<'_>,
    registered: &mut Vec<String>,
) {
    update_sysfs_device(
        &SysfsDeviceUpdate {
            dev_name: &snapshot.sysfs_name,
            class: &snapshot.class,
            udid: &snapshot.udid,
            device_name: &snapshot.display_name,
            device_model: &snapshot.model_readable,
            model_detail: &snapshot.model_detail,
            hardware_model: &snapshot.hardware_model,
            os_version: &snapshot.os_version,
            product_type: &snapshot.product_type,
            stats: &snapshot.battery,
        },
        nodes,
        registered,
    );
}

pub struct SysfsDeviceUpdate<'a> {
    pub dev_name: &'a str,
    pub class: &'a str,
    pub udid: &'a str,
    pub device_name: &'a str,
    pub device_model: &'a str,
    pub model_detail: &'a str,
    pub hardware_model: &'a str,
    pub os_version: &'a str,
    pub product_type: &'a str,
    pub stats: &'a BatteryStats,
}

pub fn safe_write(path: &str, val: &str) {
    if let Err(e) = fs::write(path, val) {
        eprintln!("[ERR] Failed to write to {}: {}", path, e);
    }
}

fn battery_payload(stats: &BatteryStats) -> String {
    format!(
        "temp_centi_c={} operating_hours={} charger_vbus_mv={} charger_ibus_ma={} charger_power_mw={} charging_voltage_mv={} charging_current_ma={} charger_efficiency_pct={}",
        signed_or_unknown(stats.temperature_c),
        unsigned_or_unknown(stats.operating_hours),
        signed_or_unknown(stats.charger_vbus_mv),
        signed_or_unknown(stats.charger_ibus_ma),
        signed_or_unknown(stats.charger_power_mw),
        signed_or_unknown(stats.charging_voltage_mv),
        signed_or_unknown(stats.charging_current_ma),
        signed_or_unknown(stats.charger_efficiency_pct),
    )
}

fn build_update_line(device: &SysfsDeviceUpdate<'_>) -> String {
    format!(
        "name={} udid={} cap={} status=\"{}\" present={} level={} health={} voltage={} cycles={} full_design={} full={} now={} \
         current={} power={} time_empty={} time_full={} health_pct={} raw_cap={} watts={} \
         adapter_v={} wireless={} serial=\"{}\" manufacturer_data=\"{}\" model=\"{}\" device_model=\"{}\" model_detail=\"{}\" hw_model=\"{}\" os_ver=\"{}\" prod_type=\"{}\" {}\n",
        device.dev_name,
        device.udid,
        device.stats.cap,
        device.stats.status,
        if device.stats.present { 1 } else { 0 },
        device.stats.capacity_level,
        device.stats.health_mode,
        device.stats.voltage,
        device.stats.cycles,
        device.stats.charge_full_design,
        device.stats.charge_full,
        device.stats.charge_now,
        device.stats.current_now,
        device.stats.power_now,
        device.stats.time_to_empty,
        device.stats.time_to_full,
        device.stats.health_percent,
        device.stats.raw_capacity,
        device.stats.adapter_watts,
        device.stats.adapter_voltage,
        if device.stats.is_wireless { 1 } else { 0 },
        device.stats.serial,
        device.stats.manufacturer_data,
        device.device_name,
        device.device_model,
        device.model_detail,
        device.hardware_model,
        device.os_version,
        device.product_type,
        battery_payload(device.stats),
    )
}

pub fn update_sysfs_device(
    device: &SysfsDeviceUpdate<'_>,
    nodes: &SysfsNodes<'_>,
    registered: &mut Vec<String>,
) {
    let base_path = format!("/sys/class/power_supply/{}", device.dev_name);

    if !Path::new(&base_path).exists() {
        match fs::write(nodes.add, format!("{} {}", device.class, device.udid)) {
            Ok(()) => {}
            Err(e) if e.raw_os_error() == Some(17) => {
                eprintln!(
                    "[WARN] {} is already registered, updating it",
                    device.dev_name
                );
            }
            Err(e) => {
                eprintln!("[ERR] Failed to register {}: {}", device.dev_name, e);
                return;
            }
        }
        registered.push(device.dev_name.to_string());
    }

    let payload = build_update_line(device);

    safe_write(nodes.update, &payload);
}

pub fn remove_sysfs_device(dev_name: &str, r_node: &str, registered: &mut Vec<String>) {
    if let Some(pos) = registered.iter().position(|x| x == dev_name) {
        registered.remove(pos);
    }
    safe_write(r_node, dev_name);
}

#[cfg(test)]
mod tests {
    use super::{SysfsDeviceUpdate, battery_payload, build_update_line};
    use crate::battery::{BatteryStats, UNKNOWN_I64, UNKNOWN_U64};

    #[test]
    fn telemetry_payload_preserves_raw_values_and_unknowns() {
        let mut stats = BatteryStats::unqueried_battery_stats();
        stats.temperature_c = Some(3159);
        stats.operating_hours = Some(34816);
        stats.charger_vbus_mv = Some(8607);
        stats.charger_ibus_ma = Some(1110);
        stats.charger_power_mw = Some(9553);
        stats.charging_voltage_mv = Some(4234);
        stats.charging_current_ma = Some(2085);
        stats.charger_efficiency_pct = Some(90);

        assert_eq!(
            battery_payload(&stats),
            "temp_centi_c=3159 operating_hours=34816 charger_vbus_mv=8607 charger_ibus_ma=1110 charger_power_mw=9553 charging_voltage_mv=4234 charging_current_ma=2085 charger_efficiency_pct=90"
        );

        assert_eq!(
            battery_payload(&BatteryStats::unqueried_battery_stats()),
            format!(
                "temp_centi_c={UNKNOWN_I64} operating_hours={UNKNOWN_U64} charger_vbus_mv={UNKNOWN_I64} charger_ibus_ma={UNKNOWN_I64} charger_power_mw={UNKNOWN_I64} charging_voltage_mv={UNKNOWN_I64} charging_current_ma={UNKNOWN_I64} charger_efficiency_pct={UNKNOWN_I64}"
            )
        );
    }

    #[test]
    fn update_payload_reports_device_presence_and_daemon_derived_levels() {
        let mut stats = BatteryStats::unqueried_battery_stats();
        stats.cap = 90;
        stats.status = "Charging".to_owned();
        stats.present = true;
        stats.capacity_level = 3;
        stats.health_mode = 0;

        let device = SysfsDeviceUpdate {
            dev_name: "fj_test",
            class: "iPhone",
            udid: "0000-0000",
            device_name: "Test",
            device_model: "iPhone",
            model_detail: "iPhone",
            hardware_model: "N71AP",
            os_version: "27.0",
            product_type: "iPhone",
            stats: &stats,
        };

        let out = build_update_line(&device);
        assert!(
            out.contains("present=1"),
            "presence came from the payload: {out}"
        );
        assert!(
            out.contains("level=3"),
            "level came from the payload: {out}"
        );
        assert!(
            out.contains("health=0"),
            "health came from the payload: {out}"
        );
        assert!(
            !out.contains("present=1 voltage"),
            "keys must stay distinct: {out}"
        );
    }
}
