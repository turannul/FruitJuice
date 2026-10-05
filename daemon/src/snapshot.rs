use crate::battery::BatteryStats;
use crate::state::DeviceState;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Transport {
    Wired,
    Wireless,
    Network(String),
    Detached,
}

impl Transport {
    pub fn label(&self) -> String {
        match self {
            Self::Wired => "Wired".to_owned(),
            Self::Wireless => "Wireless".to_owned(),
            Self::Network(addr) => format!("Network({addr})"),
            Self::Detached => "Detached".to_owned(),
        }
    }

    pub fn is_connected(&self) -> bool {
        !matches!(self, Self::Detached)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrustState {
    Trusted,
    Untrusted,
    Unknown,
}

impl TrustState {
    pub fn label(self) -> &'static str {
        match self {
            Self::Trusted => "Trusted",
            Self::Untrusted => "Untrusted",
            Self::Unknown => "Unknown",
        }
    }
}

pub fn trust_from_queried(queried: bool) -> TrustState {
    if queried {
        TrustState::Trusted
    } else {
        TrustState::Untrusted
    }
}

#[derive(Debug, Clone)]
pub struct DeviceSnapshot {
    pub udid: String,
    pub sysfs_name: String,
    pub display_name: String,
    pub model_readable: String,
    pub model_detail: String,
    pub hardware_model: String,
    pub class: String,
    pub os_version: String,
    pub product_type: String,

    pub parent_udid: Option<String>,
    pub is_companion: bool,

    pub transport: Transport,
    pub connections: Vec<String>,
    pub trust: TrustState,

    pub battery: BatteryStats,
}

impl DeviceSnapshot {
    pub fn new(state: &DeviceState, udid: &str, stats: &BatteryStats) -> Self {
        Self {
            udid: udid.to_owned(),
            sysfs_name: state.dev_name.clone(),
            display_name: state.display_name.clone(),
            model_readable: state.model_readable.clone(),
            model_detail: state.model_detail.clone(),
            hardware_model: state.hardware_model.clone(),
            class: state.class.clone(),
            os_version: state.os_version.clone(),
            product_type: state.product_type.clone(),
            parent_udid: None,
            is_companion: false,
            transport: crate::transport::from_connections(&state.connections),
            connections: {
                let mut labels: Vec<String> = state.connections.values().cloned().collect();
                labels.sort();
                labels
            },
            trust: trust_from_queried(state.queried),
            battery: stats.clone(),
        }
    }

    pub fn companion(state: &DeviceState, parent_udid: &str, stats: &BatteryStats) -> Self {
        let mut snapshot = Self::new(state, parent_udid, stats);
        snapshot.parent_udid = Some(parent_udid.to_owned());
        snapshot.is_companion = true;
        snapshot.transport = Transport::Detached;
        snapshot.connections = Vec::new();
        snapshot
    }

    pub fn unqueried(udid: &str, sysfs_name: &str, transport: Transport) -> Self {
        Self {
            udid: udid.to_owned(),
            sysfs_name: sysfs_name.to_owned(),
            display_name: String::new(),
            model_readable: String::new(),
            model_detail: String::new(),
            hardware_model: String::new(),
            class: String::new(),
            os_version: String::new(),
            product_type: String::new(),
            parent_udid: None,
            is_companion: false,
            transport,
            connections: Vec::new(),
            trust: TrustState::Untrusted,
            battery: crate::battery::BatteryStats::unqueried_battery_stats(),
        }
    }

    pub fn object_path(&self) -> Option<String> {
        crate::object_path::device(&self.udid, self.parent_udid.as_deref())
    }

    pub fn summary(&self) -> String {
        format!(
            "{} ({} {}) {}% [{}] via {}",
            if self.display_name.is_empty() {
                &self.udid
            } else {
                &self.display_name
            },
            self.model_readable,
            self.os_version,
            self.battery.cap,
            self.battery.status,
            self.transport.label(),
        )
    }
}
