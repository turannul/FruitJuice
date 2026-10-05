pub const ROOT: &str = "/xyz/turannul/fruitjuice";
pub const DEVICES: &str = "/xyz/turannul/fruitjuice/Devices";

pub fn device(udid: &str, parent: Option<&str>) -> Option<String> {
    let device_segment = segment(udid)?;
    match parent {
        Some(parent) => Some(format!("{DEVICES}/{}/{}", segment(parent)?, device_segment)),
        None => Some(format!("{DEVICES}/{device_segment}")),
    }
}

fn segment(udid: &str) -> Option<String> {
    let encoded = sanitize(udid);
    if is_safe_segment(&encoded) {
        Some(encoded)
    } else {
        None
    }
}

pub fn is_safe_segment(segment: &str) -> bool {
    !segment.is_empty()
        && segment
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_')
}

pub fn sanitize(udid: &str) -> String {
    udid.replace('_', "__").replace('-', "_")
}
