use super::snapshot::Transport;
use std::collections::HashMap;

pub fn from_connections(connections: &HashMap<u32, String>) -> Transport {
    if connections.is_empty() {
        return Transport::Detached;
    }

    let mut wired = false;
    let mut addresses = Vec::new();

    for value in connections.values() {
        match connection_kind(value) {
            ConnectionKind::Usb => wired = true,
            ConnectionKind::Network(addr) => addresses.push(addr),
            ConnectionKind::Unknown => {}
        }
    }

    match (wired, addresses.is_empty()) {
        (true, _) => Transport::Wired,
        (false, false) => {
            addresses.sort();
            match addresses.into_iter().next() {
                Some(addr) => Transport::Network(addr),
                None => Transport::Wireless,
            }
        }
        (false, true) => Transport::Wireless,
    }
}

enum ConnectionKind {
    Usb,
    Network(String),
    Unknown,
}

fn connection_kind(value: &str) -> ConnectionKind {
    if value == "USB" {
        return ConnectionKind::Usb;
    }
    if let Some(addr) = value
        .strip_prefix("Network(")
        .and_then(|v| v.strip_suffix(')'))
    {
        return ConnectionKind::Network(addr.to_owned());
    }
    ConnectionKind::Unknown
}
