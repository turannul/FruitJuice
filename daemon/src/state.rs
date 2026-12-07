use crate::battery::{BatteryStats, query_battery, spawn_battery_observer};
use crate::companion::{
    CompanionDeviceData, mask_udid, query_all_companions, query_companion_battery,
};
use crate::power_supply::apply;
use crate::snapshot::DeviceSnapshot;
use idevice::IdeviceService;
use idevice::provider::UsbmuxdProvider;
use idevice::services::lockdown::LockdownClient;
use idevice::usbmuxd::UsbmuxdAddr;
use std::collections::HashMap;
use std::fs::File;
use std::io::Write;
use std::sync::atomic::{AtomicBool, Ordering};
use tokio::sync::mpsc;
use tokio::task::JoinHandle;

pub static NOISY: AtomicBool = AtomicBool::new(false);

fn chg(args: std::fmt::Arguments) {
    if NOISY.load(Ordering::Relaxed) {
        println!("[CHG] {args}");
    }
}

fn conn_mode(connections: &HashMap<u32, String>) -> &'static str {
    match connections.values().any(|c| c == "USB") {
        true => "Wired",
        false => "Wireless",
    }
}

pub struct DeviceInfo {
    pub display_name: String,
    pub model_name: String,
    pub model_detail: String,
    pub hardware_model: String,
    pub class: String,
    pub os_version: String,
    pub product_type: String,
}

/*
 * The sysfs name is the UDID with the project prefix: it identifies the device
 * in UPower and stays stable across restarts. The module sets no_thermal, so
 * the name is not length capped by thermal-zone registration.
 */
pub fn sysfs_name_for(class: &str, udid: &str) -> String {
    format!("fj_{class}_{udid}")
}

#[cfg(test)]
mod tests {
    use super::sysfs_name_for;

    #[test]
    fn sysfs_names_carry_the_full_udid() {
        for udid in [
            "00008120-001A35C13A0BC01E",
            "a-very-long-udid-that-goes-on-and-on-and-on-and-on-forever",
            "short",
        ] {
            assert_eq!(sysfs_name_for("iPhone", udid), format!("fj_iPhone_{udid}"));
        }
    }

    #[test]
    fn sysfs_names_are_stable_and_distinct() {
        assert_eq!(
            sysfs_name_for("iPhone", "00008120-001A35C13A0BC01E"),
            sysfs_name_for("iPhone", "00008120-001A35C13A0BC01E")
        );
        assert_ne!(
            sysfs_name_for("iPhone", "00008120-001A35C13A0BC01E"),
            sysfs_name_for("Watch", "00008301-188A08323A47402E")
        );
    }

    #[test]
    fn sysfs_names_keep_the_udid_tail() {
        assert_eq!(
            sysfs_name_for("iPhone", "00008120-001A35C13A0BC01E"),
            "fj_iPhone_00008120-001A35C13A0BC01E"
        );
        assert_eq!(
            sysfs_name_for("Watch", "00008301-188A08323A47402E"),
            "fj_Watch_00008301-188A08323A47402E"
        );
        assert_eq!(sysfs_name_for("iPad", "short"), "fj_iPad_short");
    }
}

pub async fn query_device_info(
    provider: &UsbmuxdProvider,
    self_reported_model: Option<&str>,
) -> DeviceInfo {
    let mut dev_name = None;
    let mut product_type = None;
    let mut hardware_model = None;
    let mut os_version = None;
    let mut dev_class = None;

    match LockdownClient::connect(provider).await {
        Ok(mut lockdown) => {
            if let Some(dict) = lockdown
                .get_value(None, None)
                .await
                .ok()
                .and_then(|v| v.into_dictionary())
            {
                let extract = |k: &str| dict.get(k).and_then(|v| v.as_string()).map(String::from);
                dev_name = extract("DeviceName");
                product_type = extract("ProductType");
                hardware_model = extract("HardwareModel");
                os_version = extract("ProductVersion");
                dev_class = extract("DeviceClass");
            } else {
                for (key, target) in [
                    ("DeviceName", &mut dev_name),
                    ("ProductType", &mut product_type),
                    ("HardwareModel", &mut hardware_model),
                    ("ProductVersion", &mut os_version),
                    ("DeviceClass", &mut dev_class),
                ] {
                    *target = lockdown
                        .get_value(Some(key), None)
                        .await
                        .ok()
                        .and_then(|v| v.as_string().map(String::from));
                }
            }
        }
        Err(e) => {
            eprintln!(
                "[ERR] Failed to connect LockdownClient for [...{}]: {}",
                mask_udid(&provider.udid),
                e
            );
        }
    }

    let dev_name = match dev_name {
        Some(s) => s,
        None => "iPhone".to_string(),
    };
    let product_type = product_type.map_or_else(String::new, String::from);
    let hardware_model = hardware_model.map_or_else(String::new, String::from);
    let os_version = os_version.map_or_else(String::new, String::from);
    let dev_class = match dev_class {
        Some(s) => s,
        None => "iPhone".to_string(),
    };

    let model_name = match self_reported_model
        .map(String::from)
        .filter(|s| !s.is_empty())
    {
        Some(s) => s,
        None => {
            if !product_type.is_empty() {
                product_type.clone()
            } else {
                dev_class.clone()
            }
        }
    };

    let class = match () {
        _ if model_name.contains("iPad") || dev_class == "iPad" => "iPad",
        _ if model_name.contains("Watch") || dev_class == "Watch" => "Watch",
        _ => "iPhone",
    }
    .to_string();

    let display_name = match dev_name.as_str() {
        "iPhone" | "iPad" | "Apple Watch" => model_name.clone(),
        _ => dev_name,
    };

    DeviceInfo {
        display_name,
        model_name,
        model_detail: "N/A".to_string(),
        hardware_model,
        class,
        os_version,
        product_type,
    }
}

#[derive(Debug)]
pub enum DaemonEvent {
    Attached {
        dev_id: u32,
        udid: String,
        conn_type: String,
    },
    Detached {
        dev_id: u32,
    },
    BatteryPush {
        udid: String,
    },
    MuxConnected,
    MuxDisconnected,
}

pub struct DeviceState {
    pub dev_name: String,
    pub display_name: String,
    pub model_readable: String,
    pub model_detail: String,
    pub hardware_model: String,
    pub class: String,
    pub os_version: String,
    pub product_type: String,
    pub provider: UsbmuxdProvider,
    pub connections: HashMap<u32, String>,
    pub last_cap: u8,
    pub last_status: String,
    pub last_stats: BatteryStats,
    pub queried: bool,
    pub observer: Option<JoinHandle<()>>,
    pub companions: Vec<String>,
}

impl DeviceState {
    pub fn log_battery_changes(&mut self, stats: &BatteryStats) {
        let mut changes = Vec::new();
        if stats.cap != self.last_cap {
            changes.push(format!("{}% >> {}%", self.last_cap, stats.cap));
        }
        if stats.status != self.last_status {
            changes.push(format!("{} >> {}", self.last_status, stats.status));
        }
        if !changes.is_empty() {
            chg(format_args!("{} {}", self.display_name, changes.join(" ")));
            self.last_cap = stats.cap;
            self.last_status = stats.status.clone();
        }
        self.last_stats = stats.clone();
    }
}

pub struct DeviceManager {
    devices: HashMap<String, DeviceState>,
    dev_to_udid: HashMap<u32, String>,
    control: File,
}

impl DeviceManager {
    pub fn new(control: File) -> Self {
        Self {
            devices: HashMap::new(),
            dev_to_udid: HashMap::new(),
            control,
        }
    }

    fn register_or_update_companion(
        &mut self,
        comp_data: &CompanionDeviceData,
        parent_provider: &UsbmuxdProvider,
    ) {
        let watch_udid = comp_data.udid.clone();
        let model_name = comp_data.model_name.clone();
        let model_detail = comp_data.model_detail.clone();
        let hw_model = comp_data.hardware_model.clone();
        let class = "Watch".to_string();
        let dev_name = sysfs_name_for(&class, &watch_udid);

        let cap = match comp_data.battery_cap {
            0 => match self.devices.get(&watch_udid) {
                Some(d) => d.last_cap,
                None => 0,
            },
            c => c,
        };

        let stats = BatteryStats::companion_synthetic(
            cap,
            comp_data.is_charging,
            comp_data.serial.clone(),
            Some(model_name.clone()),
        );

        if let Some(state) = self.devices.get_mut(&watch_udid) {
            let snapshot = DeviceSnapshot::companion(state, &watch_udid, &stats);
            if let Err(e) = apply(&mut self.control, &snapshot) {
                eprintln!("[ERR] failed to update {}: {e}", snapshot.sysfs_name);
            }
            state.log_battery_changes(&stats);
            return;
        }

        println!(
            "[NEW] {} ({}) {}% [{}]",
            comp_data.device_name, model_name, cap, stats.status
        );
        let new_state = DeviceState {
            dev_name,
            display_name: comp_data.device_name.clone(),
            model_readable: model_name,
            model_detail,
            hardware_model: hw_model,
            class,
            os_version: comp_data.product_version.clone(),
            product_type: comp_data.model_code.clone(),
            provider: parent_provider.clone(),
            connections: HashMap::new(),
            last_cap: cap,
            last_status: stats.status.clone(),
            last_stats: stats.clone(),
            queried: true,
            observer: None,
            companions: Vec::new(),
        };
        let snapshot = DeviceSnapshot::companion(&new_state, &watch_udid, &stats);
        if let Err(e) = apply(&mut self.control, &snapshot) {
            eprintln!("[ERR] failed to update {}: {e}", snapshot.sysfs_name);
        }
        self.devices.insert(watch_udid, new_state);
    }

    pub fn snapshots(&self) -> Vec<DeviceSnapshot> {
        self.devices
            .iter()
            .map(|(udid, state)| {
                let mut snapshot = DeviceSnapshot::new(state, udid, &state.last_stats);
                if let Some(parent) = self
                    .devices
                    .iter()
                    .find(|(_, s)| s.companions.iter().any(|c| c == udid))
                    .map(|(parent_udid, _)| parent_udid.clone())
                {
                    snapshot.parent_udid = Some(parent);
                    snapshot.is_companion = true;
                }
                snapshot
            })
            .collect()
    }

    pub async fn handle_attached(
        &mut self,
        dev_id: u32,
        udid: String,
        conn_type: String,
        tx: &mpsc::UnboundedSender<DaemonEvent>,
    ) {
        self.dev_to_udid.insert(dev_id, udid.clone());

        let provider = UsbmuxdProvider {
            addr: UsbmuxdAddr::default(),
            tag: 0,
            udid: udid.clone(),
            device_id: dev_id,
            label: "fruitjuiced".to_string(),
        };

        if let Some(state) = self.devices.get_mut(&udid) {
            let prev_conn = conn_mode(&state.connections);
            state.connections.insert(dev_id, conn_type);
            state.provider = provider.clone();
            let new_conn = conn_mode(&state.connections);

            if prev_conn != new_conn {
                chg(format_args!(
                    "{} Connection: {} >> {}",
                    state.display_name, prev_conn, new_conn
                ));
                if let Some(h) = state.observer.take() {
                    h.abort();
                }
                state.observer = Some(spawn_battery_observer(provider.clone(), tx.clone()));

                if new_conn == "Wired"
                    && let Some(stats) = query_battery(&provider).await
                {
                    let snapshot = DeviceSnapshot::new(state, &udid, &stats);
                    if let Err(e) = apply(&mut self.control, &snapshot) {
                        eprintln!("[ERR] failed to update {}: {e}", snapshot.sysfs_name);
                    }
                    state.log_battery_changes(&stats);
                }
            }
            return;
        }

        let battery_stats = query_battery(&provider).await;
        let self_model = battery_stats
            .as_ref()
            .and_then(|s| s.self_reported_model.as_deref());

        let model_info = query_device_info(&provider, self_model).await;
        let dev_name = sysfs_name_for(&model_info.class, &udid);

        let Some(stats) = battery_stats else {
            let state = self
                .devices
                .entry(udid.clone())
                .or_insert_with(|| DeviceState {
                    dev_name: sysfs_name_for(&model_info.class, &udid),
                    display_name: String::new(),
                    model_readable: String::new(),
                    model_detail: String::new(),
                    hardware_model: model_info.hardware_model.clone(),
                    class: model_info.class.clone(),
                    os_version: String::new(),
                    product_type: String::new(),
                    provider: provider.clone(),
                    connections: HashMap::new(),
                    last_cap: 0,
                    last_status: String::new(),
                    last_stats: BatteryStats::unqueried_battery_stats(),
                    queried: false,
                    observer: None,
                    companions: Vec::new(),
                });
            state.connections.insert(dev_id, conn_type);
            eprintln!(
                "[UNTRUSTED] [...{}] connected but not readable; pair and trust the device for battery details",
                mask_udid(&udid)
            );
            return;
        };

        println!(
            "[NEW] {} ({}) {}% [{}]",
            model_info.display_name, model_info.model_name, stats.cap, stats.status
        );

        let observer = Some(spawn_battery_observer(provider.clone(), tx.clone()));
        let mut connections = HashMap::new();
        connections.insert(dev_id, conn_type);

        let companions = query_all_companions(&provider).await;
        let companion_udids: Vec<String> = companions.iter().map(|c| c.udid.clone()).collect();

        let new_state = DeviceState {
            dev_name,
            display_name: model_info.display_name,
            model_readable: model_info.model_name,
            model_detail: model_info.model_detail,
            hardware_model: model_info.hardware_model,
            class: model_info.class,
            os_version: model_info.os_version,
            product_type: model_info.product_type,
            provider: provider.clone(),
            connections,
            last_cap: stats.cap,
            last_status: stats.status.clone(),
            last_stats: stats.clone(),
            queried: true,
            observer,
            companions: companion_udids,
        };
        let snapshot = DeviceSnapshot::new(&new_state, &udid, &stats);
        if let Err(e) = apply(&mut self.control, &snapshot) {
            eprintln!("[ERR] failed to update {}: {e}", snapshot.sysfs_name);
        }
        self.devices.insert(udid.clone(), new_state);

        for comp in companions {
            self.register_or_update_companion(&comp, &provider);
        }
    }

    pub fn handle_detached(&mut self, dev_id: u32, tx: &mpsc::UnboundedSender<DaemonEvent>) {
        let Some(udid) = self.dev_to_udid.remove(&dev_id) else {
            return;
        };
        let Some(state) = self.devices.get_mut(&udid) else {
            return;
        };

        let prev_conn = conn_mode(&state.connections);
        state.connections.remove(&dev_id);

        if state.connections.is_empty() {
            println!("[DEL] {} ({})", state.display_name, state.model_readable);
            if let Some(h) = state.observer.take() {
                h.abort();
            }
            let cmd = format!("remove {}\n", state.dev_name);
            if let Err(e) = self.control.write_all(cmd.as_bytes()) {
                eprintln!("[ERR] failed to remove {}: {e}", state.dev_name);
            }
            let comp_list = state.companions.clone();
            self.devices.remove(&udid);
            for c_udid in comp_list {
                if let Some(comp_state) = self.devices.remove(&c_udid) {
                    println!(
                        "[DEL] {} ({})",
                        comp_state.display_name, comp_state.model_readable
                    );
                    let cmd = format!("remove {}\n", comp_state.dev_name);
                    if let Err(e) = self.control.write_all(cmd.as_bytes()) {
                        eprintln!("[ERR] failed to remove {}: {e}", comp_state.dev_name);
                    }
                }
            }
            return;
        }

        if let Some(&remaining_dev_id) = state.connections.keys().next() {
            state.provider.device_id = remaining_dev_id;
        }
        let new_conn = conn_mode(&state.connections);
        if prev_conn != new_conn {
            chg(format_args!(
                "{} {} >> {}",
                state.display_name, prev_conn, new_conn
            ));
            if let Some(h) = state.observer.take() {
                h.abort();
            }
            state.observer = Some(spawn_battery_observer(state.provider.clone(), tx.clone()));
        }
    }

    async fn refresh_device_battery(
        &mut self,
        udid: &str,
    ) -> Option<(UsbmuxdProvider, Vec<String>)> {
        let state = self.devices.get_mut(udid)?;
        let provider = state.provider.clone();
        if let Some(stats) = query_battery(&provider).await {
            let snapshot = DeviceSnapshot::new(state, udid, &stats);
            if let Err(e) = apply(&mut self.control, &snapshot) {
                eprintln!("[ERR] failed to update {}: {e}", snapshot.sysfs_name);
            }
            state.log_battery_changes(&stats);
        }
        Some((provider, state.companions.clone()))
    }

    async fn refresh_companion_battery(&mut self, provider: &UsbmuxdProvider, c_udid: &str) {
        let Some((mut cap, is_charging)) = query_companion_battery(provider, c_udid).await else {
            return;
        };

        if cap == 0 {
            cap = match self.devices.get(c_udid) {
                Some(d) => d.last_cap,
                None => 0,
            };
        }

        let stats = BatteryStats::companion_synthetic(cap, is_charging, String::new(), None);
        let Some(comp_state) = self.devices.get_mut(c_udid) else {
            return;
        };

        let snapshot = DeviceSnapshot::companion(comp_state, c_udid, &stats);
        if let Err(e) = apply(&mut self.control, &snapshot) {
            eprintln!("[ERR] failed to update {}: {e}", snapshot.sysfs_name);
        }
        comp_state.log_battery_changes(&stats);
    }

    pub async fn handle_battery_push(&mut self, udid: &str) {
        let Some((provider, companions)) = self.refresh_device_battery(udid).await else {
            return;
        };

        for c_udid in companions {
            self.refresh_companion_battery(&provider, &c_udid).await;
        }
    }

    pub fn handle_mux_disconnected(&mut self) {
        for (_, mut state) in self.devices.drain() {
            if let Some(h) = state.observer.take() {
                h.abort();
            }
            let cmd = format!("remove {}\n", state.dev_name);
            if let Err(e) = self.control.write_all(cmd.as_bytes()) {
                eprintln!("[ERR] failed to remove {}: {e}", state.dev_name);
            }
        }
        self.dev_to_udid.clear();
    }
}
