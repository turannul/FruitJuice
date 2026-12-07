use crate::snapshot::{DeviceSnapshot, Transport, TrustState};
use std::sync::{Arc, Mutex};
use zbus::OwnedObjectPath;
use zbus::interface;
use zbus::object_server::SignalEmitter;

pub const INTERFACE_VERSION: &str = "2";
pub const SERVICE_NAME: &str = "xyz.turannul.fruitjuice";
pub const DEVICE_INTERFACE_NAME: &str = "xyz.turannul.fruitjuice.Device";
pub const COMPANION_INTERFACE_NAME: &str = "xyz.turannul.fruitjuice.Companion";
pub const CHANGE_BATTERY: &str = "Battery";
pub const CHANGE_CONNECTION: &str = "Connection";
pub const CHANGE_TRUST: &str = "Trust";
pub const CHANGE_IDENTITY: &str = "Identity";

#[derive(Default)]
pub struct BusState {
    pub devices: Vec<DeviceSnapshot>,
    pub mux_connected: bool,
}

type SharedState = Arc<Mutex<BusState>>;

pub struct DeviceObject {
    udid: String,
    state: SharedState,
}

impl DeviceObject {
    pub fn new(udid: impl Into<String>, state: SharedState) -> Self {
        Self {
            udid: udid.into(),
            state,
        }
    }

    fn read_field_or_else<T>(
        &self,
        fallback: impl FnOnce() -> T,
        read: impl FnOnce(&DeviceSnapshot) -> T,
    ) -> T {
        match self.state.lock() {
            Ok(guard) => guard
                .devices
                .iter()
                .find(|d| d.udid == self.udid)
                .map_or_else(fallback, read),
            Err(_) => fallback(),
        }
    }
}

#[interface(name = "xyz.turannul.fruitjuice.Device")]
impl DeviceObject {
    #[zbus(property)]
    async fn udid(&self) -> String {
        self.udid.clone()
    }

    #[zbus(property)]
    async fn name(&self) -> String {
        self.read_field_or_else(String::new, |d| d.display_name.clone())
    }

    #[zbus(property)]
    async fn model(&self) -> String {
        self.read_field_or_else(String::new, |d| d.model_readable.clone())
    }

    #[zbus(property)]
    async fn model_detail(&self) -> String {
        self.read_field_or_else(String::new, |d| d.model_detail.clone())
    }

    #[zbus(property)]
    async fn hardware_model(&self) -> String {
        self.read_field_or_else(String::new, |d| d.hardware_model.clone())
    }

    #[zbus(property)]
    async fn class(&self) -> String {
        self.read_field_or_else(String::new, |d| d.class.clone())
    }

    #[zbus(property)]
    async fn os_version(&self) -> String {
        self.read_field_or_else(String::new, |d| d.os_version.clone())
    }

    #[zbus(property)]
    async fn percentage(&self) -> u32 {
        self.read_field_or_else(|| 0, |d| u32::from(d.battery.cap))
    }

    #[zbus(property)]
    async fn status(&self) -> String {
        self.read_field_or_else(|| "Unknown".to_owned(), |d| d.battery.status.clone())
    }

    #[zbus(property)]
    async fn health_percent(&self) -> i32 {
        self.read_field_or_else(|| -1, |d| d.battery.health_percent)
    }

    #[zbus(property)]
    async fn cycle_count(&self) -> i32 {
        self.read_field_or_else(|| 0, |d| d.battery.cycles)
    }

    #[zbus(property)]
    async fn voltage(&self) -> i32 {
        self.read_field_or_else(|| 0, |d| d.battery.voltage)
    }

    #[zbus(property)]
    async fn adapter_watts(&self) -> i32 {
        self.read_field_or_else(|| 0, |d| d.battery.adapter_watts)
    }

    #[zbus(property)]
    async fn adapter_voltage(&self) -> i32 {
        self.read_field_or_else(|| 0, |d| d.battery.adapter_voltage)
    }

    #[zbus(property)]
    async fn current_now(&self) -> i32 {
        self.read_field_or_else(|| 0, |d| d.battery.current_now)
    }

    #[zbus(property)]
    async fn time_to_full(&self) -> i32 {
        self.read_field_or_else(|| 0, |d| d.battery.time_to_full)
    }

    #[zbus(property)]
    async fn time_to_empty(&self) -> i32 {
        self.read_field_or_else(|| 0, |d| d.battery.time_to_empty)
    }

    #[zbus(property)]
    async fn connection(&self) -> String {
        self.read_field_or_else(|| Transport::Detached.label(), |d| d.transport.label())
    }

    #[zbus(property)]
    async fn connections(&self) -> Vec<String> {
        self.read_field_or_else(Vec::new, |d| d.connections.clone())
    }

    #[zbus(property)]
    async fn wireless(&self) -> bool {
        self.read_field_or_else(|| false, |d| d.battery.is_wireless)
    }

    #[zbus(property)]
    async fn battery_serial(&self) -> String {
        self.read_field_or_else(String::new, |d| d.battery.serial.clone())
    }

    #[zbus(property)]
    async fn manufacturer_data(&self) -> String {
        self.read_field_or_else(String::new, |d| d.battery.manufacturer_data.clone())
    }

    #[zbus(property)]
    async fn trust_state(&self) -> String {
        self.read_field_or_else(
            || TrustState::Unknown.label().to_owned(),
            |d| d.trust.label().to_owned(),
        )
    }

    #[zbus(property)]
    async fn temperature_c(&self) -> i64 {
        self.read_field_or_else(
            || crate::battery::UNKNOWN_I64,
            |d| crate::battery::signed_or_unknown(d.battery.temperature_c),
        )
    }

    #[zbus(property)]
    async fn operating_hours(&self) -> u64 {
        self.read_field_or_else(
            || crate::battery::UNKNOWN_U64,
            |d| crate::battery::unsigned_or_unknown(d.battery.operating_hours),
        )
    }

    #[zbus(property)]
    async fn charger_vbus_mv(&self) -> i64 {
        self.read_field_or_else(
            || crate::battery::UNKNOWN_I64,
            |d| crate::battery::signed_or_unknown(d.battery.charger_vbus_mv),
        )
    }

    #[zbus(property)]
    async fn charger_ibus_ma(&self) -> i64 {
        self.read_field_or_else(
            || crate::battery::UNKNOWN_I64,
            |d| crate::battery::signed_or_unknown(d.battery.charger_ibus_ma),
        )
    }

    #[zbus(property)]
    async fn charger_power_mw(&self) -> i64 {
        self.read_field_or_else(
            || crate::battery::UNKNOWN_I64,
            |d| crate::battery::signed_or_unknown(d.battery.charger_power_mw),
        )
    }

    #[zbus(property)]
    async fn charging_voltage_mv(&self) -> i64 {
        self.read_field_or_else(
            || crate::battery::UNKNOWN_I64,
            |d| crate::battery::signed_or_unknown(d.battery.charging_voltage_mv),
        )
    }

    #[zbus(property)]
    async fn charging_current_ma(&self) -> i64 {
        self.read_field_or_else(
            || crate::battery::UNKNOWN_I64,
            |d| crate::battery::signed_or_unknown(d.battery.charging_current_ma),
        )
    }

    #[zbus(property)]
    async fn charger_efficiency_pct(&self) -> i64 {
        self.read_field_or_else(
            || crate::battery::UNKNOWN_I64,
            |d| crate::battery::signed_or_unknown(d.battery.charger_efficiency_pct),
        )
    }

    #[zbus(property)]
    async fn is_companion(&self) -> bool {
        self.read_field_or_else(|| false, |d| d.is_companion)
    }

    #[zbus(property)]
    async fn parent_udid(&self) -> String {
        self.read_field_or_else(String::new, |d| {
            d.parent_udid
                .as_ref()
                .map_or_else(String::new, String::clone)
        })
    }
}

pub struct DaemonObject {
    state: SharedState,
}

pub struct CompanionObject {
    inner: DeviceObject,
}

impl CompanionObject {
    pub fn new(udid: impl Into<String>, state: SharedState) -> Self {
        Self {
            inner: DeviceObject::new(udid, state),
        }
    }
}

#[interface(name = "xyz.turannul.fruitjuice.Companion")]
impl CompanionObject {
    #[zbus(property)]
    async fn udid(&self) -> String {
        self.inner.udid.clone()
    }

    #[zbus(property)]
    async fn name(&self) -> String {
        self.inner
            .read_field_or_else(String::new, |d| d.display_name.clone())
    }

    #[zbus(property)]
    async fn model(&self) -> String {
        self.inner
            .read_field_or_else(String::new, |d| d.model_readable.clone())
    }

    #[zbus(property)]
    async fn model_detail(&self) -> String {
        self.inner
            .read_field_or_else(String::new, |d| d.model_detail.clone())
    }

    #[zbus(property)]
    async fn hardware_model(&self) -> String {
        self.inner
            .read_field_or_else(String::new, |d| d.hardware_model.clone())
    }

    #[zbus(property)]
    async fn class(&self) -> String {
        self.inner
            .read_field_or_else(String::new, |d| d.class.clone())
    }

    #[zbus(property)]
    async fn os_version(&self) -> String {
        self.inner
            .read_field_or_else(String::new, |d| d.os_version.clone())
    }

    #[zbus(property)]
    async fn percentage(&self) -> u32 {
        self.inner
            .read_field_or_else(|| 0, |d| u32::from(d.battery.cap))
    }

    #[zbus(property)]
    async fn status(&self) -> String {
        self.inner
            .read_field_or_else(|| "Unknown".to_owned(), |d| d.battery.status.clone())
    }

    #[zbus(property)]
    async fn health_percent(&self) -> i32 {
        self.inner
            .read_field_or_else(|| -1, |d| d.battery.health_percent)
    }

    #[zbus(property)]
    async fn cycle_count(&self) -> i32 {
        self.inner.read_field_or_else(|| 0, |d| d.battery.cycles)
    }

    #[zbus(property)]
    async fn voltage(&self) -> i32 {
        self.inner.read_field_or_else(|| 0, |d| d.battery.voltage)
    }

    #[zbus(property)]
    async fn adapter_watts(&self) -> i32 {
        self.inner
            .read_field_or_else(|| 0, |d| d.battery.adapter_watts)
    }

    #[zbus(property)]
    async fn adapter_voltage(&self) -> i32 {
        self.inner
            .read_field_or_else(|| 0, |d| d.battery.adapter_voltage)
    }

    #[zbus(property)]
    async fn current_now(&self) -> i32 {
        self.inner
            .read_field_or_else(|| 0, |d| d.battery.current_now)
    }

    #[zbus(property)]
    async fn time_to_full(&self) -> i32 {
        self.inner
            .read_field_or_else(|| 0, |d| d.battery.time_to_full)
    }

    #[zbus(property)]
    async fn time_to_empty(&self) -> i32 {
        self.inner
            .read_field_or_else(|| 0, |d| d.battery.time_to_empty)
    }

    #[zbus(property)]
    async fn wireless(&self) -> bool {
        self.inner
            .read_field_or_else(|| false, |d| d.battery.is_wireless)
    }

    #[zbus(property)]
    async fn serial_number(&self) -> String {
        self.inner
            .read_field_or_else(String::new, |d| d.battery.serial.clone())
    }

    #[zbus(property)]
    async fn manufacturer_data(&self) -> String {
        self.inner
            .read_field_or_else(String::new, |d| d.battery.manufacturer_data.clone())
    }

    #[zbus(property)]
    async fn trust_state(&self) -> String {
        self.inner.read_field_or_else(
            || TrustState::Unknown.label().to_owned(),
            |d| d.trust.label().to_owned(),
        )
    }

    #[zbus(property)]
    async fn is_companion(&self) -> bool {
        true
    }

    #[zbus(property)]
    async fn parent_udid(&self) -> String {
        self.inner.read_field_or_else(String::new, |d| {
            d.parent_udid
                .as_ref()
                .map_or_else(String::new, String::clone)
        })
    }
}

impl DaemonObject {
    pub fn new(state: SharedState) -> Self {
        Self { state }
    }
}

#[interface(name = "xyz.turannul.fruitjuice.Daemon")]
impl DaemonObject {
    #[zbus(signal)]
    pub async fn device_added(emitter: SignalEmitter<'_>, path: &str) -> zbus::Result<()>;

    #[zbus(signal)]
    pub async fn device_removed(emitter: SignalEmitter<'_>, path: &str) -> zbus::Result<()>;

    #[zbus(signal)]
    pub async fn state_changed(
        emitter: SignalEmitter<'_>,
        path: &str,
        kinds: Vec<String>,
    ) -> zbus::Result<()>;

    #[zbus(signal)]
    pub async fn mux_connection_changed(
        emitter: SignalEmitter<'_>,
        connected: bool,
    ) -> zbus::Result<()>;

    #[zbus(property)]
    async fn devices(&self) -> Vec<OwnedObjectPath> {
        let Ok(guard) = self.state.lock() else {
            return Vec::new();
        };
        guard
            .devices
            .iter()
            .filter_map(|d| {
                d.object_path()
                    .and_then(|p| OwnedObjectPath::try_from(p.as_str()).ok())
            })
            .collect()
    }

    #[zbus(property)]
    async fn mux_connected(&self) -> bool {
        self.state.lock().map(|g| g.mux_connected).unwrap_or(false)
    }

    #[zbus(property)]
    async fn version(&self) -> String {
        INTERFACE_VERSION.to_owned()
    }
}
