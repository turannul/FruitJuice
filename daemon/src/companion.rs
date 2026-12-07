use idevice::IdeviceService;
use idevice::provider::UsbmuxdProvider;
use idevice::services::companion_proxy::CompanionProxy;

pub fn mask_udid(udid: &str) -> &str {
    if udid.len() > 6 {
        &udid[udid.len() - 4..]
    } else {
        udid
    }
}

#[derive(Debug, Clone)]
pub struct CompanionDeviceData {
    pub udid: String,
    pub device_name: String,
    pub model_code: String,
    pub model_name: String,
    pub model_detail: String,
    pub hardware_model: String,
    pub product_version: String,
    pub serial: String,
    pub battery_cap: u8,
    pub is_charging: bool,
}

pub struct WatchModelInfo {
    pub model_name: &'static str,
    pub model_detail: &'static str,
}

const fn watch(model_name: &'static str, model_detail: &'static str) -> Option<WatchModelInfo> {
    Some(WatchModelInfo {
        model_name,
        model_detail,
    })
}

pub fn get_watch_info(code: &str) -> Option<WatchModelInfo> {
    match code.to_uppercase().as_str() {
        "WATCH1,1" => watch("Apple Watch (1st generation)", "38mm"),
        "WATCH1,2" => watch("Apple Watch (1st generation)", "42mm"),
        "WATCH2,3" => watch("Apple Watch Series 2", "38mm"),
        "WATCH2,4" => watch("Apple Watch Series 2", "42mm"),
        "WATCH2,6" => watch("Apple Watch Series 1", "38mm"),
        "WATCH2,7" => watch("Apple Watch Series 1", "42mm"),
        "WATCH3,1" => watch("Apple Watch Series 3 (Cellular)", "38mm"),
        "WATCH3,2" => watch("Apple Watch Series 3 (Cellular)", "42mm"),
        "WATCH3,3" => watch("Apple Watch Series 3 (GPS)", "38mm"),
        "WATCH3,4" => watch("Apple Watch Series 3 (GPS)", "42mm"),
        "WATCH4,1" => watch("Apple Watch Series 4 (GPS)", "40mm"),
        "WATCH4,2" => watch("Apple Watch Series 4 (GPS)", "44mm"),
        "WATCH4,3" => watch("Apple Watch Series 4 (Cellular)", "40mm"),
        "WATCH4,4" => watch("Apple Watch Series 4 (Cellular)", "44mm"),
        "WATCH5,1" => watch("Apple Watch Series 5 (GPS)", "40mm"),
        "WATCH5,2" => watch("Apple Watch Series 5 (GPS)", "44mm"),
        "WATCH5,3" => watch("Apple Watch Series 5 (Cellular)", "40mm"),
        "WATCH5,4" => watch("Apple Watch Series 5 (Cellular)", "44mm"),
        "WATCH5,9" => watch("Apple Watch SE (GPS)", "40mm"),
        "WATCH5,10" => watch("Apple Watch SE (GPS)", "44mm"),
        "WATCH5,11" => watch("Apple Watch SE (Cellular)", "40mm"),
        "WATCH5,12" => watch("Apple Watch SE (Cellular)", "44mm"),
        "WATCH6,1" => watch("Apple Watch Series 6 (GPS)", "40mm"),
        "WATCH6,2" => watch("Apple Watch Series 6 (GPS)", "44mm"),
        "WATCH6,3" => watch("Apple Watch Series 6 (Cellular)", "40mm"),
        "WATCH6,4" => watch("Apple Watch Series 6 (Cellular)", "44mm"),
        "WATCH6,6" => watch("Apple Watch Series 7 (GPS)", "41mm"),
        "WATCH6,7" => watch("Apple Watch Series 7 (GPS)", "45mm"),
        "WATCH6,8" => watch("Apple Watch Series 7 (Cellular)", "41mm"),
        "WATCH6,9" => watch("Apple Watch Series 7 (Cellular)", "45mm"),
        "WATCH6,10" => watch("Apple Watch SE (2nd generation) (GPS)", "40mm"),
        "WATCH6,11" => watch("Apple Watch SE (2nd generation) (GPS)", "44mm"),
        "WATCH6,12" => watch("Apple Watch SE (2nd generation) (Cellular)", "40mm"),
        "WATCH6,13" => watch("Apple Watch SE (2nd generation) (Cellular)", "44mm"),
        "WATCH6,14" => watch("Apple Watch Series 8 (GPS)", "41mm"),
        "WATCH6,15" => watch("Apple Watch Series 8 (GPS)", "45mm"),
        "WATCH6,16" => watch("Apple Watch Series 8 (Cellular)", "41mm"),
        "WATCH6,17" => watch("Apple Watch Series 8 (Cellular)", "45mm"),
        "WATCH6,18" => watch("Apple Watch Ultra", "49mm"),
        "WATCH7,1" => watch("Apple Watch Series 9 (GPS)", "41mm"),
        "WATCH7,2" => watch("Apple Watch Series 9 (GPS)", "45mm"),
        "WATCH7,3" => watch("Apple Watch Series 9 (Cellular)", "41mm"),
        "WATCH7,4" => watch("Apple Watch Series 9 (Cellular)", "45mm"),
        "WATCH7,5" => watch("Apple Watch Ultra 2", "49mm"),
        "WATCH7,8" => watch("Apple Watch Series 10 (GPS)", "42mm"),
        "WATCH7,9" => watch("Apple Watch Series 10 (GPS)", "46mm"),
        "WATCH7,10" => watch("Apple Watch Series 10 (Cellular)", "42mm"),
        "WATCH7,11" => watch("Apple Watch Series 10 (Cellular)", "46mm"),
        "WATCH7,12" => watch("Apple Watch Ultra 3", "49mm"),
        "WATCH7,13" => watch("Apple Watch SE (3rd generation) (GPS)", "40mm"),
        "WATCH7,14" => watch("Apple Watch SE (3rd generation) (GPS)", "44mm"),
        "WATCH7,15" => watch("Apple Watch SE (3rd generation) (Cellular)", "40mm"),
        "WATCH7,16" => watch("Apple Watch SE (3rd generation) (Cellular)", "44mm"),
        "WATCH7,17" => watch("Apple Watch Series 11 (GPS)", "42mm"),
        "WATCH7,18" => watch("Apple Watch Series 11 (GPS)", "46mm"),
        "WATCH7,19" => watch("Apple Watch Series 11 (Cellular)", "42mm"),
        "WATCH7,20" => watch("Apple Watch Series 11 (Cellular)", "46mm"),
        "WATCH8,1" => watch("Apple Watch Ultra 4", "49mm"),
        "WATCH8,2" => watch("Apple Watch Series 12 (GPS)", "42mm"),
        "WATCH8,3" => watch("Apple Watch Series 12 (GPS)", "46mm"),
        "WATCH8,4" => watch("Apple Watch Series 12 (Cellular)", "42mm"),
        "WATCH8,5" => watch("Apple Watch Series 12 (Cellular)", "46mm"),
        _ => None,
    }
}

pub fn format_watch_model(code: &str, hw_model: &str) -> String {
    let clean_code = code.trim();
    if !clean_code.is_empty() {
        if let Some(info) = get_watch_info(clean_code) {
            return info.model_name.to_string();
        }
        return clean_code.to_string();
    }
    let clean_hw = hw_model.trim();
    if !clean_hw.is_empty() {
        return clean_hw.to_string();
    }
    "Apple Watch".to_string()
}

pub fn format_watch_detail(code: &str) -> String {
    match get_watch_info(code) {
        Some(info) => info.model_detail.to_string(),
        None => "N/A".to_string(),
    }
}

pub async fn query_companion_battery(
    provider: &UsbmuxdProvider,
    watch_udid: &str,
) -> Option<(u8, bool)> {
    let fetch = |key: &'static str| {
        let prov = provider.clone();
        let w_udid = watch_udid.to_string();
        async move {
            match CompanionProxy::connect(&prov).await {
                Ok(mut c) => c.get_value(&w_udid, key).await.ok(),
                Err(e) => match CompanionProxy::connect(&prov).await {
                    Ok(mut c) => c.get_value(&w_udid, key).await.ok(),
                    Err(_) => {
                        eprintln!(
                            "[ERR] CompanionProxy connect failed for [...{}]: {}",
                            mask_udid(&prov.udid),
                            e
                        );
                        None
                    }
                },
            }
        }
    };

    let (cap_raw, chg_raw) =
        tokio::join!(fetch("BatteryCurrentCapacity"), fetch("BatteryIsCharging"));

    let cap = match cap_raw.and_then(|v| v.as_unsigned_integer()) {
        Some(v) => v as u8,
        None => 0,
    };
    let is_charging = chg_raw
        .and_then(|v| v.as_boolean())
        .is_some_and(|value| value);

    Some((cap, is_charging))
}

pub async fn query_all_companions(provider: &UsbmuxdProvider) -> Vec<CompanionDeviceData> {
    let mut result = Vec::new();

    let mut comp = match CompanionProxy::connect(provider).await {
        Ok(c) => c,
        Err(e) => match CompanionProxy::connect(provider).await {
            Ok(c) => c,
            Err(_) => {
                eprintln!(
                    "[ERR] Failed to connect CompanionProxy for [...{}]: {}",
                    mask_udid(&provider.udid),
                    e
                );
                return result;
            }
        },
    };

    let registry = match comp.get_device_registry().await {
        Ok(r) => r,
        Err(e) => {
            eprintln!(
                "[ERR] Failed to get companion device registry for [...{}]: {}",
                mask_udid(&provider.udid),
                e
            );
            return result;
        }
    };

    for watch_udid in registry {
        let fetch_val = |key: &'static str| {
            let prov = provider.clone();
            let w_udid = watch_udid.clone();
            async move {
                match CompanionProxy::connect(&prov).await {
                    Ok(mut c) => c.get_value(&w_udid, key).await.ok(),
                    Err(e) => {
                        eprintln!(
                            "[ERR] CompanionProxy connect failed for [...{}]: {}",
                            mask_udid(&prov.udid),
                            e
                        );
                        None
                    }
                }
            }
        };

        let (name_raw, model_raw, hw_model_raw, ver_raw, serial_raw, cap_raw, chg_raw) = tokio::join!(
            fetch_val("DeviceName"),
            fetch_val("ProductType"),
            fetch_val("HardwareModel"),
            fetch_val("ProductVersion"),
            fetch_val("SerialNumber"),
            fetch_val("BatteryCurrentCapacity"),
            fetch_val("BatteryIsCharging"),
        );

        let name = match name_raw.and_then(|v| v.as_string().map(|s| s.to_string())) {
            Some(s) => s,
            None => "Apple Watch".to_string(),
        };

        let model = model_raw.map_or_else(String::new, |v| match v.as_string() {
            Some(value) => value.to_string(),
            None => String::new(),
        });

        let hw_model = hw_model_raw.map_or_else(String::new, |v| match v.as_string() {
            Some(value) => value.to_string(),
            None => String::new(),
        });

        let version = ver_raw.map_or_else(String::new, |v| match v.as_string() {
            Some(value) => value.to_string(),
            None => String::new(),
        });

        let serial = serial_raw.map_or_else(String::new, |v| match v.as_string() {
            Some(value) => value.to_string(),
            None => String::new(),
        });

        let cap = match cap_raw.and_then(|v| v.as_unsigned_integer()) {
            Some(v) => v as u8,
            None => 0,
        };
        let charging = chg_raw
            .and_then(|v| v.as_boolean())
            .is_some_and(|value| value);

        let model_name = format_watch_model(&model, &hw_model);
        let model_detail = format_watch_detail(&model);

        result.push(CompanionDeviceData {
            udid: watch_udid,
            device_name: name,
            model_code: model,
            model_name,
            model_detail,
            hardware_model: hw_model,
            product_version: version,
            serial,
            battery_cap: cap,
            is_charging: charging,
        });
    }

    result
}

#[cfg(test)]
mod tests {
    use super::CompanionDeviceData;

    fn companion() -> CompanionDeviceData {
        CompanionDeviceData {
            udid: "watch-udid".to_owned(),
            device_name: "Watch".to_owned(),
            model_code: "Watch6,1".to_owned(),
            model_name: "Apple Watch Series 7".to_owned(),
            model_detail: "N/A".to_owned(),
            hardware_model: "N/A".to_owned(),
            product_version: "10.0".to_owned(),
            serial: "G2GR63LR97".to_owned(),
            battery_cap: 66,
            is_charging: false,
        }
    }

    #[test]
    fn companion_udids_survive_path_building_as_distinct_segments() {
        let c = companion();
        // A companion is published nested under its phone: the path is built
        // from the parent's UDID then the companion's own. Passing the
        // companion's UDID as its own parent used to collapse both onto one
        // path, so the two must stay distinct.
        let nested = crate::object_path::device(&c.udid, Some("parent-udid"));
        assert_eq!(
            nested.as_deref(),
            Some("/xyz/turannul/fruitjuice/Devices/parent_udid/watch_udid")
        );
        assert_ne!(
            nested.as_deref(),
            crate::object_path::device(&c.udid, Some(&c.udid)).as_deref()
        );
    }
}
