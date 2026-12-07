use idevice::usbmuxd::{RawPacket, UsbmuxdAddr};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWriteExt};
use tokio::sync::mpsc;
use tokio::time::{Duration, sleep, timeout};

use crate::state::DaemonEvent;

const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(10);

const PACKET_BODY_TIMEOUT: Duration = Duration::from_secs(10);

const MAX_PACKET_SIZE: u32 = 1024 * 1024;

#[derive(Debug)]
enum ReadError {
    Io(std::io::Error),
    Timeout,
    InvalidSize(u32),
}

impl std::fmt::Display for ReadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ReadError::Io(e) => write!(f, "io error: {}", e),
            ReadError::Timeout => write!(f, "read timed out"),
            ReadError::InvalidSize(s) => write!(f, "invalid packet size {}", s),
        }
    }
}

async fn read_exact_with_timeout<R>(
    reader: &mut R,
    buf: &mut [u8],
    deadline: Duration,
) -> Result<(), ReadError>
where
    R: AsyncRead + Unpin,
{
    match timeout(deadline, reader.read_exact(buf)).await {
        Ok(Ok(_)) => Ok(()),
        Ok(Err(e)) => Err(ReadError::Io(e)),
        Err(_) => Err(ReadError::Timeout),
    }
}

async fn read_packet_with_body_timeout<R>(
    reader: &mut R,
    header_timeout: Option<Duration>,
    body_timeout: Duration,
) -> Result<Vec<u8>, ReadError>
where
    R: AsyncRead + Unpin,
{
    let mut header = [0u8; 16];
    match header_timeout {
        Some(deadline) => read_exact_with_timeout(reader, &mut header, deadline).await?,
        None => {
            reader
                .read_exact(&mut header)
                .await
                .map_err(ReadError::Io)?;
        }
    };
    let packet_size = u32::from_le_bytes([header[0], header[1], header[2], header[3]]);
    if !(16..=MAX_PACKET_SIZE).contains(&packet_size) {
        return Err(ReadError::InvalidSize(packet_size));
    }
    let mut body = vec![0u8; (packet_size - 16) as usize];
    read_exact_with_timeout(reader, &mut body, body_timeout).await?;
    Ok(body)
}

async fn read_packet<R>(
    reader: &mut R,
    header_timeout: Option<Duration>,
) -> Result<Vec<u8>, ReadError>
where
    R: AsyncRead + Unpin,
{
    read_packet_with_body_timeout(reader, header_timeout, PACKET_BODY_TIMEOUT).await
}

fn parse_network_address(addr: &[u8]) -> Option<std::net::IpAddr> {
    let family = match addr {
        [0x10 | 0x1c, f, ..] => *f,
        [f, ..] => *f,
        [] => return None,
    };

    match (family, addr) {
        (2, [_, _, _, _, b0, b1, b2, b3, ..]) => Some(std::net::IpAddr::V4(
            std::net::Ipv4Addr::new(*b0, *b1, *b2, *b3),
        )),
        _ => None,
    }
}

fn event_conn_string(props: &plist::Dictionary) -> Option<String> {
    let conn_type_raw = props
        .get("ConnectionType")
        .and_then(|v| v.as_string())
        .unwrap_or("Unknown");
    Some(match conn_type_raw {
        "Network" => props
            .get("NetworkAddress")
            .and_then(|v| v.as_data())
            .and_then(parse_network_address)
            .map_or_else(|| "Network".to_string(), |ip| format!("Network({})", ip)),
        other => other.to_string(),
    })
}

fn attached_event_from_message(msg: &plist::Dictionary) -> Option<DaemonEvent> {
    if msg.get("MessageType")?.as_string()? != "Attached" {
        return None;
    }
    let dev_id = msg
        .get("DeviceID")
        .and_then(|v| v.as_unsigned_integer())
        .map(|v| v as u32)?;
    let props = msg.get("Properties")?.as_dictionary()?;
    let udid = props
        .get("SerialNumber")
        .and_then(|v| v.as_string())
        .unwrap_or("")
        .to_string();
    if udid.is_empty() {
        return None;
    }
    let conn_type = event_conn_string(props).unwrap_or_else(|| "Unknown".to_string());
    Some(DaemonEvent::Attached {
        dev_id,
        udid,
        conn_type,
    })
}

pub async fn run_usbmuxd_listener(tx: mpsc::UnboundedSender<DaemonEvent>) {
    loop {
        let addr = match UsbmuxdAddr::from_env_var() {
            Ok(addr) => addr,
            Err(error) => {
                eprintln!("[WARN] Invalid netmuxd address; using default: {error}");
                UsbmuxdAddr::default()
            }
        };
        let mut socket = match addr.to_socket().await {
            Ok(s) => s,
            Err(e) => {
                eprintln!(
                    "[ERR] Failed to connect to netmuxd: {}. Retrying in 5s...",
                    e
                );
                sleep(Duration::from_secs(5)).await;
                continue;
            }
        };

        let mut req = plist::Dictionary::new();
        req.insert("MessageType".into(), "Listen".into());
        req.insert("ClientVersionString".into(), "fruitjuice".into());
        req.insert("kLibUSBMuxVersion".into(), 3.into());

        let raw: Vec<u8> = RawPacket::new(req, 1, 8, 1).into();
        if let Err(e) = socket.write_all(&raw).await {
            eprintln!(
                "[ERR] Failed to send Listen command to netmuxd: {}. Retrying in 5s...",
                e
            );
            sleep(Duration::from_secs(5)).await;
            continue;
        }

        let body = match read_packet(&mut socket, Some(HANDSHAKE_TIMEOUT)).await {
            Ok(b) => b,
            Err(e) => {
                eprintln!(
                    "[ERR] Failed to read Listen handshake: {}. Retrying in 5s...",
                    e
                );
                sleep(Duration::from_secs(5)).await;
                continue;
            }
        };

        let handshake: plist::Dictionary = match plist::from_bytes(&body) {
            Ok(d) => d,
            Err(e) => {
                eprintln!(
                    "[ERR] Failed to parse handshake plist: {}. Retrying in 5s...",
                    e
                );
                sleep(Duration::from_secs(5)).await;
                continue;
            }
        };

        match handshake
            .get("Number")
            .and_then(|x| x.as_unsigned_integer())
        {
            Some(0) => {}
            other => {
                eprintln!(
                    "[ERR] netmuxd rejected Listen request: {:?}. Retrying in 5s...",
                    other
                );
                sleep(Duration::from_secs(5)).await;
                continue;
            }
        }

        println!("[*] Connected to netmuxd event stream");
        let _ = tx.send(DaemonEvent::MuxConnected);

        loop {
            let body = match read_packet(&mut socket, None).await {
                Ok(b) => b,
                Err(e) => {
                    eprintln!("[WARN] netmuxd stream disconnected: {}", e);
                    break;
                }
            };

            let msg: plist::Dictionary = match plist::from_bytes(&body) {
                Ok(d) => d,
                Err(e) => {
                    eprintln!("[WARN] Failed parsing netmuxd plist: {}", e);
                    continue;
                }
            };

            if let Some(msg_type) = msg.get("MessageType").and_then(|v| v.as_string()) {
                match msg_type {
                    "Attached" => {
                        if let Some(ev) = attached_event_from_message(&msg) {
                            let _ = tx.send(ev);
                        }
                    }
                    "Detached" => {
                        if let Some(dev_id) = msg
                            .get("DeviceID")
                            .and_then(|v| v.as_unsigned_integer())
                            .map(|v| v as u32)
                        {
                            let _ = tx.send(DaemonEvent::Detached { dev_id });
                        }
                    }
                    _ => {}
                }
            }
        }

        let _ = tx.send(DaemonEvent::MuxDisconnected);
        eprintln!("[WARN] netmuxd stream ended. Reconnecting in 3s...");
        sleep(Duration::from_secs(3)).await;
    }
}
