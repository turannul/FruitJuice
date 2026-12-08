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

#[cfg(test)]
mod tests {
    use super::device;

    #[test]
    fn a_companion_is_nested_under_its_parent() {
        assert_eq!(
            device("watch-udid", Some("phone-udid")).as_deref(),
            Some("/xyz/turannul/fruitjuice/Devices/phone_udid/watch_udid")
        );
    }

    #[test]
    fn a_parentless_device_is_not_nested() {
        assert_eq!(
            device("phone-udid", None).as_deref(),
            Some("/xyz/turannul/fruitjuice/Devices/phone_udid")
        );
    }

    #[test]
    fn nesting_reuses_the_same_udid_stays_distinct_from_none() {
        assert_ne!(
            device("watch-udid", Some("watch-udid")),
            device("watch-udid", None)
        );
    }
}
