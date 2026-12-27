//! Encrypted, PIN-authenticated LAN P2P file drop protocol (`Ferry` parity).
//!
//! Protocol v2 frame format:
//! - Magic: `b"FLDP"` (4 bytes)
//! - Version: `2u8` (1 byte)
//! - Nonce: 16 random bytes (used with the pairing PIN to derive a BLAKE3 session key)
//! - PIN length + UTF-8 bytes (u8 + bytes) — checked in constant time
//! - Filename length + UTF-8 bytes (u16 LE + bytes)
//! - Payload size (u64 LE)
//! - Encrypted payload bytes (XOR with BLAKE3-XOF keyed stream)
//! - Keyed BLAKE3 MAC over plaintext payload (32 bytes, verified in constant time)
//!
//! Also includes UDP LAN peer discovery (`LAN_DISCOVERY_PORT = 45872`).

use std::fs::{self, File};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream, UdpSocket};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const MAGIC: &[u8; 4] = b"FLDP";
const PROTOCOL_VERSION: u8 = 2;
pub const LAN_DISCOVERY_PORT: u16 = 45872;
const DISCOVERY_PREFIX: &str = "FLDP_PEER|";
const MAX_FILENAME_BYTES: usize = 512;
const MAX_FILE_BYTES: u64 = 4 * 1024 * 1024 * 1024; // 4 GiB
const IO_CHUNK: usize = 64 * 1024;

/// Discovered LAN peer advertising a `LanDropReceiver`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LanPeerAnnouncement {
    pub host: String,
    pub port: u16,
    pub device_name: String,
}

impl LanPeerAnnouncement {
    pub fn encode(&self) -> Vec<u8> {
        format!("{DISCOVERY_PREFIX}{}|{}", self.port, self.device_name).into_bytes()
    }

    pub fn decode(host: String, data: &[u8]) -> Option<Self> {
        let text = std::str::from_utf8(data).ok()?.trim();
        let rest = text.strip_prefix(DISCOVERY_PREFIX)?;
        let (port_s, name) = rest.split_once('|')?;
        let port = port_s.parse::<u16>().ok()?;
        Some(Self {
            host,
            port,
            device_name: name.to_string(),
        })
    }
}

/// Broadcast a single UDP beacon announcing a listening `LanDropReceiver`.
pub fn broadcast_peer_announcement(port: u16, device_name: &str) -> Result<(), String> {
    let sock = UdpSocket::bind("0.0.0.0:0").map_err(|e| format!("UDP bind failed: {e}"))?;
    sock.set_broadcast(true)
        .map_err(|e| format!("UDP broadcast enable failed: {e}"))?;
    let payload = LanPeerAnnouncement {
        host: String::new(),
        port,
        device_name: device_name.to_string(),
    }
    .encode();
    sock.send_to(&payload, ("255.255.255.255", LAN_DISCOVERY_PORT))
        .map_err(|e| format!("UDP send failed: {e}"))?;
    Ok(())
}

/// Listen briefly for LAN peer announcements on `LAN_DISCOVERY_PORT`.
pub fn discover_lan_peers(timeout: Duration) -> Vec<LanPeerAnnouncement> {
    let Ok(sock) = UdpSocket::bind(("0.0.0.0", LAN_DISCOVERY_PORT)) else {
        return Vec::new();
    };
    let _ = sock.set_read_timeout(Some(timeout.min(Duration::from_secs(3))));
    let mut buf = [0u8; 512];
    let mut peers = Vec::new();
    let deadline = std::time::Instant::now() + timeout;
    while std::time::Instant::now() < deadline {
        match sock.recv_from(&mut buf) {
            Ok((n, addr)) => {
                if let Some(p) =
                    LanPeerAnnouncement::decode(addr.ip().to_string(), &buf[..n])
                    && !peers.contains(&p)
                {
                    peers.push(p);
                }
            }
            Err(_) => break,
        }
    }
    peers
}

fn derive_session_key(pin: &[u8], nonce: &[u8; 16]) -> [u8; 32] {
    let mut mat = Vec::with_capacity(pin.len() + nonce.len());
    mat.extend_from_slice(pin);
    mat.extend_from_slice(nonce);
    blake3::derive_key("files-rs lan_drop v2 session", &mat)
}

fn xor_keystream(xof: &mut blake3::OutputReader, buf: &mut [u8]) {
    let mut ks = vec![0u8; buf.len()];
    xof.fill(&mut ks);
    for (b, k) in buf.iter_mut().zip(ks.iter()) {
        *b ^= *k;
    }
}

/// Metadata for a file received via `LanDropReceiver::accept_one`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LanDropReceivedFile {
    pub file_name: String,
    pub saved_path: PathBuf,
    pub bytes: u64,
}

fn fnv1a_update(mut hash: u64, data: &[u8]) -> u64 {
    const FNV_PRIME: u64 = 0x0000_0100_0000_01b3;
    for &b in data {
        hash ^= b as u64;
        hash = hash.wrapping_mul(FNV_PRIME);
    }
    hash
}

fn fnv1a_file(path: &Path) -> Result<(u64, u64), String> {
    let mut f = File::open(path).map_err(|e| format!("Failed to open file: {e}"))?;
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    let mut total = 0u64;
    let mut buf = vec![0u8; IO_CHUNK];
    loop {
        let n = f.read(&mut buf).map_err(|e| format!("Failed to read file: {e}"))?;
        if n == 0 {
            break;
        }
        hash = fnv1a_update(hash, &buf[..n]);
        total += n as u64;
    }
    Ok((total, hash))
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

fn sanitize_filename(raw: &str) -> String {
    let base = Path::new(raw)
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "received_file".to_string());
    let cleaned: String = base
        .chars()
        .filter(|c| !matches!(c, '/' | '\\' | ':' | '\0'))
        .collect();
    if cleaned.is_empty() || cleaned == "." || cleaned == ".." {
        "received_file".to_string()
    } else {
        cleaned
    }
}

/// Generate a 6-digit numeric pairing PIN from wall-clock entropy.
pub fn generate_pairing_pin() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let pid = std::process::id() as u128;
    let mixed = nanos.wrapping_mul(6364136223846793005).wrapping_add(pid);
    format!("{:06}", mixed % 1_000_000)
}

/// Single-shot PIN-protected TCP receiver for LAN P2P file drops.
pub struct LanDropReceiver {
    listener: TcpListener,
    port: u16,
    pin: String,
}

impl LanDropReceiver {
    pub fn bind_ephemeral(pin: String) -> Result<Self, String> {
        let listener = TcpListener::bind("0.0.0.0:0")
            .map_err(|e| format!("Failed to bind LAN Drop listener: {e}"))?;
        let port = listener
            .local_addr()
            .map_err(|e| format!("Failed to get local port: {e}"))?
            .port();
        Ok(Self { listener, port, pin })
    }

    pub fn local_port(&self) -> u16 {
        self.port
    }

    pub fn pin(&self) -> &str {
        &self.pin
    }

    /// Accept a single incoming transfer, verify PIN & checksum, and save into `dest_dir`.
    pub fn accept_one(&self, dest_dir: &Path) -> Result<LanDropReceivedFile, String> {
        let (mut stream, _) = self
            .listener
            .accept()
            .map_err(|e| format!("Failed to accept connection: {e}"))?;
        let _ = stream.set_read_timeout(Some(Duration::from_secs(30)));
        let _ = stream.set_write_timeout(Some(Duration::from_secs(15)));

        let res = receive_from_stream(&mut stream, &self.pin, dest_dir);
        match res {
            Ok(info) => {
                let _ = stream.write_all(b"OK");
                Ok(info)
            }
            Err(e) => {
                let _ = stream.write_all(b"ER");
                Err(e)
            }
        }
    }
}

fn receive_from_stream(
    stream: &mut TcpStream,
    expected_pin: &str,
    dest_dir: &Path,
) -> Result<LanDropReceivedFile, String> {
    let mut magic = [0u8; 4];
    stream
        .read_exact(&mut magic)
        .map_err(|e| format!("Failed to read header magic: {e}"))?;
    if &magic != MAGIC {
        return Err("Invalid LAN Drop protocol magic".to_string());
    }

    let mut ver = [0u8; 1];
    stream
        .read_exact(&mut ver)
        .map_err(|e| format!("Failed to read protocol version: {e}"))?;
    if ver[0] != PROTOCOL_VERSION {
        return Err(format!("Unsupported LAN Drop version: {}", ver[0]));
    }

    let mut nonce = [0u8; 16];
    stream
        .read_exact(&mut nonce)
        .map_err(|e| format!("Failed to read session nonce: {e}"))?;

    let mut pin_len = [0u8; 1];
    stream
        .read_exact(&mut pin_len)
        .map_err(|e| format!("Failed to read PIN length: {e}"))?;
    let mut pin_buf = vec![0u8; pin_len[0] as usize];
    stream
        .read_exact(&mut pin_buf)
        .map_err(|e| format!("Failed to read PIN: {e}"))?;
    if !constant_time_eq(&pin_buf, expected_pin.as_bytes()) {
        return Err("PIN verification failed".to_string());
    }

    let session_key = derive_session_key(&pin_buf, &nonce);
    let mut xof = blake3::Hasher::new_keyed(&session_key).finalize_xof();
    let mut mac_hasher = blake3::Hasher::new_keyed(&session_key);

    let mut name_len_buf = [0u8; 2];
    stream
        .read_exact(&mut name_len_buf)
        .map_err(|e| format!("Failed to read filename length: {e}"))?;
    let name_len = u16::from_le_bytes(name_len_buf) as usize;
    if name_len == 0 || name_len > MAX_FILENAME_BYTES {
        return Err("Invalid filename length".to_string());
    }
    let mut name_buf = vec![0u8; name_len];
    stream
        .read_exact(&mut name_buf)
        .map_err(|e| format!("Failed to read filename: {e}"))?;
    let file_name = sanitize_filename(&String::from_utf8_lossy(&name_buf));

    let mut size_buf = [0u8; 8];
    stream
        .read_exact(&mut size_buf)
        .map_err(|e| format!("Failed to read payload size: {e}"))?;
    let expected_size = u64::from_le_bytes(size_buf);
    if expected_size > MAX_FILE_BYTES {
        return Err("Incoming file exceeds maximum allowed size".to_string());
    }

    fs::create_dir_all(dest_dir)
        .map_err(|e| format!("Failed to create destination folder: {e}"))?;
    let saved_path = dest_dir.join(&file_name);
    let mut out = File::create(&saved_path)
        .map_err(|e| format!("Failed to create output file {}: {e}", saved_path.display()))?;

    let mut remaining = expected_size;
    let mut buf = vec![0u8; IO_CHUNK];
    while remaining > 0 {
        let to_read = remaining.min(IO_CHUNK as u64) as usize;
        let n = stream
            .read(&mut buf[..to_read])
            .map_err(|e| format!("Failed to read payload: {e}"))?;
        if n == 0 {
            let _ = fs::remove_file(&saved_path);
            return Err("Connection closed before full payload received".to_string());
        }
        xor_keystream(&mut xof, &mut buf[..n]);
        mac_hasher.update(&buf[..n]);
        out.write_all(&buf[..n])
            .map_err(|e| format!("Failed to write payload: {e}"))?;
        remaining -= n as u64;
    }

    let mut expected_mac = [0u8; 32];
    stream
        .read_exact(&mut expected_mac)
        .map_err(|e| {
            let _ = fs::remove_file(&saved_path);
            format!("Failed to read MAC: {e}")
        })?;
    let actual_mac = mac_hasher.finalize();
    if !constant_time_eq(actual_mac.as_bytes(), &expected_mac) {
        let _ = fs::remove_file(&saved_path);
        return Err("Payload MAC verification failed".to_string());
    }

    Ok(LanDropReceivedFile {
        file_name,
        saved_path,
        bytes: expected_size,
    })
}

/// Send a local file to a peer running `LanDropReceiver`.
pub fn send_file_to_peer(addr: &str, pin: &str, file_path: &Path) -> Result<u64, String> {
    if !file_path.is_file() {
        return Err(format!("Not a regular file: {}", file_path.display()));
    }
    let name = file_path
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "file".to_string());
    let name_bytes = name.as_bytes();
    if name_bytes.is_empty() || name_bytes.len() > MAX_FILENAME_BYTES {
        return Err("Filename length out of bounds".to_string());
    }
    let pin_bytes = pin.as_bytes();
    if pin_bytes.len() > 255 {
        return Err("PIN too long".to_string());
    }
    let (file_size, _csum) = fnv1a_file(file_path)?;
    if file_size > MAX_FILE_BYTES {
        return Err("File exceeds 4 GiB protocol limit".to_string());
    }

    let nonce = *uuid::Uuid::new_v4().as_bytes();
    let session_key = derive_session_key(pin_bytes, &nonce);
    let mut xof = blake3::Hasher::new_keyed(&session_key).finalize_xof();
    let mut mac_hasher = blake3::Hasher::new_keyed(&session_key);

    let mut stream =
        TcpStream::connect(addr).map_err(|e| format!("Failed to connect to {addr}: {e}"))?;
    let _ = stream.set_write_timeout(Some(Duration::from_secs(30)));
    let _ = stream.set_read_timeout(Some(Duration::from_secs(15)));

    stream.write_all(MAGIC).map_err(|e| e.to_string())?;
    stream
        .write_all(&[PROTOCOL_VERSION])
        .map_err(|e| e.to_string())?;
    stream.write_all(&nonce).map_err(|e| e.to_string())?;
    stream
        .write_all(&[pin_bytes.len() as u8])
        .map_err(|e| e.to_string())?;
    stream.write_all(pin_bytes).map_err(|e| e.to_string())?;
    stream
        .write_all(&(name_bytes.len() as u16).to_le_bytes())
        .map_err(|e| e.to_string())?;
    stream.write_all(name_bytes).map_err(|e| e.to_string())?;
    stream
        .write_all(&file_size.to_le_bytes())
        .map_err(|e| e.to_string())?;

    let mut f = File::open(file_path).map_err(|e| e.to_string())?;
    let mut buf = vec![0u8; IO_CHUNK];
    loop {
        let n = f.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        mac_hasher.update(&buf[..n]);
        xor_keystream(&mut xof, &mut buf[..n]);
        stream.write_all(&buf[..n]).map_err(|e| e.to_string())?;
    }
    let mac = mac_hasher.finalize();
    stream.write_all(mac.as_bytes()).map_err(|e| e.to_string())?;

    let mut ack = [0u8; 2];
    stream
        .read_exact(&mut ack)
        .map_err(|e| format!("Failed to read peer ack: {e}"))?;
    if &ack != b"OK" {
        return Err("Peer rejected transfer (invalid PIN or checksum error)".to_string());
    }
    Ok(file_size)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_loopback_lan_drop_transfer_and_pin_rejection() {
        let base = std::env::temp_dir().join(format!("files_core_landrop_{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let src_dir = base.join("src");
        let dst_dir = base.join("dst");
        fs::create_dir_all(&src_dir).unwrap();
        let src_file = src_dir.join("notes.txt");
        fs::write(&src_file, b"hello lan drop!").unwrap();

        // Valid transfer
        let rx = LanDropReceiver::bind_ephemeral("123456".to_string()).unwrap();
        let addr = format!("127.0.0.1:{}", rx.local_port());
        let dst_clone = dst_dir.clone();
        let handle = std::thread::spawn(move || rx.accept_one(&dst_clone));
        let sent = send_file_to_peer(&addr, "123456", &src_file).unwrap();
        assert_eq!(sent, 15);
        let recv = handle.join().unwrap().unwrap();
        assert_eq!(recv.file_name, "notes.txt");
        assert_eq!(fs::read(recv.saved_path).unwrap(), b"hello lan drop!");

        // Wrong PIN rejection
        let rx2 = LanDropReceiver::bind_ephemeral("654321".to_string()).unwrap();
        let addr2 = format!("127.0.0.1:{}", rx2.local_port());
        let dst_clone2 = dst_dir.clone();
        let handle2 = std::thread::spawn(move || rx2.accept_one(&dst_clone2));
        assert!(send_file_to_peer(&addr2, "000000", &src_file).is_err());
        assert!(handle2.join().unwrap().is_err());

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn test_peer_announcement_encode_decode() {
        let ann = LanPeerAnnouncement {
            host: "192.168.1.42".to_string(),
            port: 51234,
            device_name: "DESKTOP-TEST".to_string(),
        };
        let encoded = ann.encode();
        let decoded = LanPeerAnnouncement::decode("192.168.1.42".to_string(), &encoded).unwrap();
        assert_eq!(decoded, ann);
        assert!(LanPeerAnnouncement::decode("192.168.1.42".to_string(), b"garbage").is_none());
    }
}
