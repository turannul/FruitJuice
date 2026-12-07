use std::io::{self, Write};

use crate::snapshot::DeviceSnapshot;

fn status_code(status: &str) -> i32 {
    match status {
        "Charging" => 1,
        "Discharging" => 2,
        "Not charging" => 3,
        "Full" => 4,
        _ => 0,
    }
}

pub fn apply(control: &mut impl Write, snapshot: &DeviceSnapshot) -> io::Result<()> {
    let name = &snapshot.sysfs_name;

    send(control, &format!("add {name}"))?;
    for field in update_line(snapshot).lines() {
        send(control, &format!("{name} {field}"))?;
    }
    send(control, &format!("commit {name}"))
}

fn send(control: &mut impl Write, command: &str) -> io::Result<()> {
    control.write_all(format!("{command}\n").as_bytes())
}

fn update_line(snapshot: &DeviceSnapshot) -> String {
    let stats = &snapshot.battery;
    let mut line = format!(
        "status={}\n\
         cap={}\n\
         present={}\n\
         level={}\n\
         health={}\n\
         voltage={}\n\
         cycles={}\n\
         full_design={}\n\
         full={}\n\
         now={}\n\
         current={}\n\
         power={}\n\
         time_empty={}\n\
         time_full={}\n\
         serial={}\n\
         model={}\n\
         manufacturer=Apple\n\
         technology=2\n\
         scope=2",
        status_code(&stats.status),
        stats.cap,
        if stats.present { 1 } else { 0 },
        stats.capacity_level,
        stats.health_mode,
        stats.voltage,
        stats.cycles,
        stats.charge_full_design,
        stats.charge_full,
        stats.charge_now,
        stats.current_now,
        stats.power_now,
        stats.time_to_empty,
        stats.time_to_full,
        stats.serial,
        snapshot.display_name,
    );

    if let Some(temperature) = stats.temperature_c {
        let deci = temperature.div_euclid(10);
        line.push_str(&format!("\ntemp={deci}"));
    }

    line
}

#[cfg(test)]
mod tests {
    use super::{apply, status_code, update_line};
    use crate::battery::BatteryStats;
    use crate::snapshot::{DeviceSnapshot, Transport};
    use std::io::{self, Write};

    struct WriteRecorder {
        chunks: Vec<String>,
    }

    impl Write for WriteRecorder {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            self.chunks.push(String::from_utf8_lossy(buf).into_owned());
            Ok(buf.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    impl WriteRecorder {
        fn new() -> Self {
            Self { chunks: Vec::new() }
        }
    }

    fn snapshot_with(stats: BatteryStats) -> DeviceSnapshot {
        let mut snapshot = DeviceSnapshot::unqueried("0000-0000", "fj_test", Transport::Detached);
        snapshot.display_name = "Test".to_owned();
        snapshot.model_readable = "iPhone".to_owned();
        snapshot.model_detail = "iPhone".to_owned();
        snapshot.hardware_model = "N71AP".to_owned();
        snapshot.os_version = "27.0".to_owned();
        snapshot.product_type = "iPhone".to_owned();
        snapshot.battery = stats;
        snapshot
    }

    #[test]
    fn update_line_only_carries_power_supply_properties() {
        let out = update_line(&snapshot_with(BatteryStats::unqueried_battery_stats()));
        let keys = [
            "status",
            "cap",
            "present",
            "level",
            "health",
            "voltage",
            "cycles",
            "full_design",
            "full",
            "now",
            "current",
            "power",
            "time_empty",
            "time_full",
            "serial",
            "model",
            "manufacturer",
            "technology",
            "scope",
        ];

        for key in keys {
            assert!(
                out.lines().any(|line| line.starts_with(&format!("{key}="))),
                "missing {key}: {out}"
            );
        }

        for extra in ["raw_cap", "health_pct", "adapter", "charger", "wireless"] {
            assert!(!out.contains(extra), "unexpected {extra}: {out}");
        }
    }

    #[test]
    fn update_payload_reports_device_presence_and_daemon_derived_levels() {
        let mut stats = BatteryStats::unqueried_battery_stats();
        stats.cap = 90;
        stats.status = "Charging".to_owned();
        stats.present = true;
        stats.capacity_level = 3;
        stats.health_mode = 0;

        let out = update_line(&snapshot_with(stats));
        assert!(
            out.contains("cap=90"),
            "capacity came from the payload: {out}"
        );
        assert!(
            out.contains("status=1"),
            "status came from the payload: {out}"
        );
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
    }

    #[test]
    fn temperature_is_sent_in_tenths_of_a_degree() {
        let mut stats = BatteryStats::unqueried_battery_stats();
        stats.temperature_c = Some(3159);
        assert!(update_line(&snapshot_with(stats)).contains("\ntemp=315"));

        let mut negative = BatteryStats::unqueried_battery_stats();
        negative.temperature_c = Some(-5);
        assert!(update_line(&snapshot_with(negative)).contains("\ntemp=-1"));

        let unknown = update_line(&snapshot_with(BatteryStats::unqueried_battery_stats()));
        assert!(!unknown.contains("temp="), "{unknown}");
    }

    #[test]
    fn apply_writes_one_command_per_write() {
        let mut stats = BatteryStats::unqueried_battery_stats();
        stats.status = "Discharging".to_owned();
        stats.serial = "F2LX 1234".to_owned();

        let mut out = WriteRecorder::new();
        apply(&mut out, &snapshot_with(stats)).unwrap();

        assert!(!out.chunks.is_empty(), "no commands were written");
        for chunk in &out.chunks {
            assert_eq!(chunk.lines().count(), 1, "one command per write: {chunk:?}");
            assert!(chunk.ends_with('\n'), "command is complete: {chunk:?}");
        }
        assert_eq!(
            out.chunks.first().map(String::as_str),
            Some("add fj_test\n")
        );
        assert_eq!(
            out.chunks.last().map(String::as_str),
            Some("commit fj_test\n")
        );
    }

    #[test]
    fn apply_writes_one_command_per_line() {
        let mut stats = BatteryStats::unqueried_battery_stats();
        stats.status = "Discharging".to_owned();
        stats.serial = "F2LX 1234".to_owned();

        let mut out = Vec::new();
        apply(&mut out, &snapshot_with(stats)).unwrap();
        let out = String::from_utf8(out).unwrap();

        assert!(out.starts_with("add fj_test\n"), "{out}");
        assert!(out.contains("\nfj_test status=2\n"), "{out}");
        assert!(out.contains("\nfj_test serial=F2LX 1234\n"), "{out}");
        assert!(out.ends_with("commit fj_test\n"), "{out}");
    }

    #[test]
    fn status_codes_match_the_kernel_enum() {
        assert_eq!(status_code("Charging"), 1);
        assert_eq!(status_code("Discharging"), 2);
        assert_eq!(status_code("Not charging"), 3);
        assert_eq!(status_code("Full"), 4);
        assert_eq!(status_code("Unknown"), 0);
    }
}
