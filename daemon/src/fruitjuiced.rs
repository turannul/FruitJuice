use fruitjuice::bus::BusState;
use fruitjuice::bus::SERVICE_NAME;
use fruitjuice::bus_service::BusService;
use fruitjuice::netmux::run_usbmuxd_listener;
use fruitjuice::state::{DaemonEvent, DeviceManager, NOISY};
use fruitjuice::sysfs::SysfsNodes;
use std::env;
use std::fs::File;
use std::path::Path;
use std::process::exit;
use std::sync::{Arc, Mutex};

fn print_help() {
    println!("Usage: fruitjuiced [OPTIONS]");
    println!();
    println!("Options:");
    println!("  -h, --help    Print help information");
    println!("  -n, --noisy   Print device change events ([CHG])");
}

#[tokio::main(flavor = "current_thread")]
async fn main() {
    if env::args().any(|arg| arg == "-h" || arg == "--help") {
        print_help();
        exit(0);
    }

    if env::args().any(|arg| arg == "-n" || arg == "--noisy") {
        NOISY.store(true, std::sync::atomic::Ordering::Relaxed);
    }

    let a_node = "/sys/kernel/fruitjuice/add_device";
    let r_node = "/sys/kernel/fruitjuice/remove_device";
    let u_node = "/sys/kernel/fruitjuice/update_device";
    let sysfs_nodes = SysfsNodes {
        add: a_node,
        update: u_node,
    };

    if !Path::new(a_node).exists() {
        eprintln!("[ERR] module not found. Is fruitjuice module loaded?");
        exit(1);
    }

    let _session = match File::open("/dev/fruitjuice") {
        Ok(f) => f,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            eprintln!("[ERR] /dev/fruitjuice not found. Module not loaded, or older than 2.1.0.");
            exit(1);
        }
        Err(e) if e.raw_os_error() == Some(16) => {
            eprintln!("[ERR] another fruitjuiced already holds the session (/dev/fruitjuice busy)");
            exit(1);
        }
        Err(e) => {
            eprintln!("[ERR] cannot open /dev/fruitjuice session: {e}");
            exit(1);
        }
    };

    let mut manager = DeviceManager::new(sysfs_nodes, r_node, Vec::new());
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();

    let bus_state: Arc<Mutex<BusState>> = Arc::new(Mutex::new(BusState::default()));
    let bus = BusService::start(bus_state.clone()).await;
    if bus.is_some() {
        println!("[BUS] serving {SERVICE_NAME}");
    }

    let tx_netmux = tx.clone();
    tokio::spawn(async move {
        run_usbmuxd_listener(tx_netmux).await;
    });

    while let Some(ev) = rx.recv().await {
        match ev {
            DaemonEvent::Attached {
                dev_id,
                udid,
                conn_type,
            } => {
                manager.handle_attached(dev_id, udid, conn_type, &tx).await;
            }
            DaemonEvent::Detached { dev_id } => {
                manager.handle_detached(dev_id, &tx);
            }
            DaemonEvent::BatteryPush { udid } => {
                manager.handle_battery_push(&udid).await;
            }
            DaemonEvent::MuxConnected => {
                if let Some(bus) = bus.as_ref() {
                    let _ = bus.set_mux_connected(true).await;
                }
            }
            DaemonEvent::MuxDisconnected => {
                manager.handle_mux_disconnected();
                if let Some(bus) = bus.as_ref() {
                    let _ = bus.set_mux_connected(false).await;
                }
            }
        }

        if let Some(bus) = bus.as_ref()
            && let Err(e) = bus.publish_devices(manager.snapshots()).await
        {
            eprintln!("[WARN] failed to publish devices on the bus: {e}");
        }
    }
}
