use crate::bus::{
    BusState, CompanionObject, DEVICE_INTERFACE_NAME, DaemonObject, DeviceObject, SERVICE_NAME,
};
use crate::object_path;
use crate::snapshot::DeviceSnapshot;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use zbus::ObjectPath;
use zbus::connection::Builder;
use zbus::fdo::Properties;
use zbus::names::InterfaceName;
use zbus::object_server::SignalEmitter;

fn changed_properties(previous: &DeviceSnapshot, current: &DeviceSnapshot) -> Vec<&'static str> {
    let mut changed = Vec::new();
    let p = &previous.battery;
    let c = &current.battery;

    if p.cap != c.cap {
        changed.push("Percentage");
    }
    if p.status != c.status {
        changed.push("Status");
    }
    if p.health_percent != c.health_percent {
        changed.push("HealthPercent");
    }
    if p.cycles != c.cycles {
        changed.push("CycleCount");
    }
    if p.voltage != c.voltage {
        changed.push("Voltage");
    }
    if p.adapter_watts != c.adapter_watts {
        changed.push("AdapterWatts");
    }
    if p.adapter_voltage != c.adapter_voltage {
        changed.push("AdapterVoltage");
    }
    if p.current_now != c.current_now {
        changed.push("CurrentNow");
    }
    if p.time_to_full != c.time_to_full {
        changed.push("TimeToFull");
    }
    if p.time_to_empty != c.time_to_empty {
        changed.push("TimeToEmpty");
    }
    if previous.trust != current.trust {
        changed.push("TrustState");
    }
    if previous.transport != current.transport {
        changed.push("Connection");
        changed.push("Wireless");
    }
    if previous.connections != current.connections {
        changed.push("Connections");
    }
    if previous.display_name != current.display_name {
        changed.push("Name");
    }
    if previous.model_readable != current.model_readable {
        changed.push("Model");
    }
    if previous.model_detail != current.model_detail {
        changed.push("ModelDetail");
    }
    if previous.os_version != current.os_version {
        changed.push("OsVersion");
    }
    if previous.hardware_model != current.hardware_model {
        changed.push("HardwareModel");
    }
    if previous.class != current.class {
        changed.push("Class");
    }
    if p.serial != c.serial {
        changed.push("SerialNumber");
    }
    if p.manufacturer_data != c.manufacturer_data {
        changed.push("ManufacturerData");
    }
    if p.temperature_c != c.temperature_c {
        changed.push("TemperatureC");
    }
    if p.operating_hours != c.operating_hours {
        changed.push("OperatingHours");
    }
    if p.charger_vbus_mv != c.charger_vbus_mv {
        changed.push("ChargerVbusMv");
    }
    if p.charger_ibus_ma != c.charger_ibus_ma {
        changed.push("ChargerIbusMa");
    }
    if p.charger_power_mw != c.charger_power_mw {
        changed.push("ChargerPowerMw");
    }
    if p.charging_voltage_mv != c.charging_voltage_mv {
        changed.push("ChargingVoltageMv");
    }
    if p.charging_current_ma != c.charging_current_ma {
        changed.push("ChargingCurrentMa");
    }
    if p.charger_efficiency_pct != c.charger_efficiency_pct {
        changed.push("ChargerEfficiencyPct");
    }

    changed
}

fn change_kinds(properties: &[&'static str]) -> Vec<&'static str> {
    let mut kinds: Vec<&'static str> = Vec::new();
    let mut push = |kind: &'static str| {
        if !kinds.contains(&kind) {
            kinds.push(kind);
        }
    };
    for prop in properties {
        match *prop {
            "Percentage"
            | "Status"
            | "HealthPercent"
            | "CycleCount"
            | "Voltage"
            | "AdapterWatts"
            | "AdapterVoltage"
            | "CurrentNow"
            | "TimeToFull"
            | "TimeToEmpty"
            | "SerialNumber"
            | "ManufacturerData"
            | "Wireless"
            | "TemperatureC"
            | "OperatingHours"
            | "ChargerVbusMv"
            | "ChargerIbusMa"
            | "ChargerPowerMw"
            | "ChargingVoltageMv"
            | "ChargingCurrentMa"
            | "ChargerEfficiencyPct" => push("Battery"),
            "Connection" | "Connections" => push("Connection"),
            "TrustState" => push("Trust"),
            "Name" | "Model" | "ModelDetail" | "OsVersion" | "HardwareModel" | "Class" => {
                push("Identity")
            }
            _ => {}
        }
    }
    kinds
}

const ROOT_PATH: &str = "/xyz/turannul/fruitjuice";

pub struct BusService {
    connection: zbus::connection::Connection,
    state: Arc<Mutex<BusState>>,
}

impl BusService {
    pub async fn start(state: Arc<Mutex<BusState>>) -> Option<Self> {
        let daemon = DaemonObject::new(state.clone());

        let connection = match Builder::session()
            .name(SERVICE_NAME)
            .serve_at(object_path::ROOT, daemon)
            .build()
            .await
        {
            Ok(connection) => connection,
            Err(e) => {
                eprintln!("[WARN] D-Bus unavailable ({e}); continuing without the bus");
                return None;
            }
        };

        if let Err(e) = connection
            .object_server()
            .at(object_path::ROOT, zbus::fdo::ObjectManager)
            .await
        {
            eprintln!("[WARN] ObjectManager registration failed: {e}");
        }

        Some(Self { connection, state })
    }

    pub async fn publish_devices(&self, devices: Vec<DeviceSnapshot>) -> zbus::Result<()> {
        let already_published = {
            let guard = self
                .state
                .lock()
                .map_err(|_| zbus::Error::Failure("bus state poisoned".to_owned()))?;
            guard.devices.clone()
        };

        for old in &already_published {
            if !devices.iter().any(|d| d.udid == old.udid)
                && let Some(path) = old.object_path()
            {
                if let Err(e) = self.remove_object(&path).await {
                    eprintln!("[ERR] stale object left at {path}: {e}");
                    continue;
                }
                self.signal_device_removed(&path).await;
            }
        }

        for device in &devices {
            if let Some(previous) = already_published.iter().find(|d| d.udid == device.udid) {
                let changed = changed_properties(previous, device);
                self.notify_property_changes(device, &changed).await;
                if !changed.is_empty() {
                    self.signal_state_changed(device, &change_kinds(&changed))
                        .await;
                }
                continue;
            }
            let Some(path) = device.object_path() else {
                eprintln!(
                    "[WARN] refusing to publish device with unusable UDID: {}",
                    device.udid
                );
                continue;
            };
            let object_path = ObjectPath::try_from(path.as_str())?;
            if device.is_companion {
                let object = CompanionObject::new(device.udid.clone(), self.state.clone());
                self.connection
                    .object_server()
                    .at(&object_path, object)
                    .await?;
            } else {
                let object = DeviceObject::new(device.udid.clone(), self.state.clone());
                self.connection
                    .object_server()
                    .at(&object_path, object)
                    .await?;
            }
            self.signal_device_added(&path).await;
        }

        if let Ok(mut guard) = self.state.lock() {
            guard.devices = devices;
        }
        Ok(())
    }

    async fn notify_property_changes(&self, device: &DeviceSnapshot, changed: &[&str]) {
        let Some(object_path) = device.object_path() else {
            return;
        };
        let Ok(path) = ObjectPath::try_from(object_path.as_str()) else {
            eprintln!(
                "[WARN] cannot announce change for {}: unusable object path",
                device.udid
            );
            return;
        };
        let interface_name = if device.is_companion {
            crate::bus::COMPANION_INTERFACE_NAME
        } else {
            DEVICE_INTERFACE_NAME
        };
        let Ok(interface) = InterfaceName::try_from(interface_name) else {
            return;
        };
        let emitter = match SignalEmitter::new(&self.connection, &path) {
            Ok(emitter) => emitter,
            Err(e) => {
                eprintln!("[WARN] cannot announce change for {path}: {e}");
                return;
            }
        };
        let values: HashMap<&str, zbus::Variant<'_>> = HashMap::new();
        let invalidated: Vec<&str> = changed.to_vec();
        if let Err(e) =
            Properties::properties_changed(&emitter, interface, values, invalidated.into()).await
        {
            eprintln!("[WARN] failed to emit PropertiesChanged for {path}: {e}");
        }
    }

    async fn signal_device_added(&self, path: &str) {
        let emitter = match self.emitter() {
            Some(e) => e,
            None => {
                eprintln!("[WARN] cannot emit DeviceAdded for {path}: no emitter");
                return;
            }
        };
        if let Err(e) = DaemonObject::device_added(emitter, path).await {
            eprintln!("[WARN] failed to emit DeviceAdded for {path}: {e}");
        }
    }

    async fn signal_state_changed(&self, device: &DeviceSnapshot, kinds: &[&'static str]) {
        if kinds.is_empty() {
            return;
        }
        let Some(path) = device.object_path() else {
            return;
        };
        let Some(emitter) = self.emitter() else {
            eprintln!("[WARN] cannot emit StateChanged for {path}: no emitter");
            return;
        };
        let kinds: Vec<String> = kinds.iter().map(|k| (*k).to_owned()).collect();
        if let Err(e) = DaemonObject::state_changed(emitter, &path, kinds).await {
            eprintln!("[WARN] failed to emit StateChanged for {path}: {e}");
        }
    }

    async fn signal_device_removed(&self, path: &str) {
        let emitter = match self.emitter() {
            Some(e) => e,
            None => {
                eprintln!("[WARN] cannot emit DeviceRemoved for {path}: no emitter");
                return;
            }
        };
        if let Err(e) = DaemonObject::device_removed(emitter, path).await {
            eprintln!("[WARN] failed to emit DeviceRemoved for {path}: {e}");
        }
    }

    fn emitter(&self) -> Option<SignalEmitter<'_>> {
        SignalEmitter::new(&self.connection, ROOT_PATH).ok()
    }

    async fn remove_object(&self, path: &str) -> Result<(), String> {
        let object_path =
            ObjectPath::try_from(path).map_err(|e| format!("bad object path {path}: {e}"))?;
        let server = self.connection.object_server();
        for result in [
            server.remove::<DeviceObject, _>(&object_path).await,
            server.remove::<CompanionObject, _>(&object_path).await,
        ] {
            match result {
                Err(zbus::Error::InterfaceNotFound) => {}
                Err(e) => return Err(format!("failed to remove {path}: {e}")),
                Ok(_) => {}
            }
        }
        Ok(())
    }

    pub async fn set_mux_connected(&self, connected: bool) -> zbus::Result<()> {
        if let Ok(mut guard) = self.state.lock() {
            guard.mux_connected = connected;
        }
        let emitter = match self.emitter() {
            Some(e) => e,
            None => {
                eprintln!("[WARN] cannot emit MuxConnectionChanged: no emitter");
                return Ok(());
            }
        };
        if let Err(e) = DaemonObject::mux_connection_changed(emitter, connected).await {
            eprintln!("[WARN] failed to emit MuxConnectionChanged: {e}");
        }
        Ok(())
    }

    pub fn name(&self) -> &str {
        SERVICE_NAME
    }
}

#[cfg(test)]
mod tests {
    use super::{change_kinds, changed_properties};
    use crate::battery::BatteryStats;
    use crate::snapshot::{DeviceSnapshot, Transport, TrustState};

    fn snapshot() -> DeviceSnapshot {
        DeviceSnapshot {
            udid: "test-device".to_string(),
            sysfs_name: "fj_test".to_string(),
            display_name: "Test".to_string(),
            model_readable: "Test".to_string(),
            model_detail: "Test".to_string(),
            hardware_model: "Test".to_string(),
            class: "iPhone".to_string(),
            os_version: "Test".to_string(),
            product_type: "Test".to_string(),
            parent_udid: None,
            is_companion: false,
            transport: Transport::Wired,
            connections: Vec::new(),
            trust: TrustState::Trusted,
            battery: BatteryStats::unqueried_battery_stats(),
        }
    }

    #[test]
    fn telemetry_changes_invalidate_matching_properties() {
        let previous = snapshot();
        let mut current = snapshot();
        current.battery.temperature_c = Some(3159);
        current.battery.operating_hours = Some(34816);
        current.battery.charger_vbus_mv = Some(8607);
        current.battery.charger_ibus_ma = Some(1110);
        current.battery.charger_power_mw = Some(9553);
        current.battery.charging_voltage_mv = Some(4234);
        current.battery.charging_current_ma = Some(2085);
        current.battery.charger_efficiency_pct = Some(90);

        assert_eq!(
            changed_properties(&previous, &current),
            [
                "TemperatureC",
                "OperatingHours",
                "ChargerVbusMv",
                "ChargerIbusMa",
                "ChargerPowerMw",
                "ChargingVoltageMv",
                "ChargingCurrentMa",
                "ChargerEfficiencyPct",
            ]
        );
    }

    #[test]
    fn telemetry_changes_emit_battery_state() {
        assert_eq!(change_kinds(&["OperatingHours"]), ["Battery"]);
    }
}
