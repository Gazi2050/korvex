//! Self-contained executables: a bytecode payload appended to a copy of the
//! Korvex VM binary. The VM checks for the payload at startup and runs it.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

pub const MAGIC: &[u8; 8] = b"KORVEXBC";
pub const VERSION: u16 = 1;
/// checksum(4) + payload length(8) + version(2) + magic(8)
pub const FOOTER_LEN: u64 = 22;

fn fnv1a(bytes: &[u8]) -> u32 {
    let mut hash: u32 = 0x811c_9dc5;
    for b in bytes {
        hash ^= *b as u32;
        hash = hash.wrapping_mul(0x0100_0193);
    }
    hash
}

/// Append a bytecode payload to a VM binary image.
pub fn with_payload(mut vm_binary: Vec<u8>, bytecode: &[u8]) -> Vec<u8> {
    vm_binary.extend_from_slice(bytecode);
    vm_binary.extend_from_slice(&fnv1a(bytecode).to_le_bytes());
    vm_binary.extend_from_slice(&(bytecode.len() as u64).to_le_bytes());
    vm_binary.extend_from_slice(&VERSION.to_le_bytes());
    vm_binary.extend_from_slice(MAGIC);
    vm_binary
}

/// What the trailing footer of a binary says about an embedded payload.
#[derive(Debug, PartialEq, Eq)]
pub enum Payload {
    /// No Korvex footer: an ordinary binary.
    None,
    /// Our footer magic is present but the footer or payload is invalid
    /// (unsupported version, impossible length, unreadable or bad checksum).
    Invalid(&'static str),
    /// A validated bytecode payload.
    Valid(Vec<u8>),
}

/// Read an embedded payload from `path`, if it is a packaged Korvex binary.
/// Only the footer is read first, so normal startup stays cheap.
///
/// A file with no footer magic is [`Payload::None`]; a file that claims to be
/// packaged but fails validation is [`Payload::Invalid`], never `None`, so a
/// corrupted executable cannot silently fall back to the REPL.
pub fn read_payload(path: &Path) -> Payload {
    let Ok(mut file) = File::open(path) else {
        return Payload::None;
    };
    let Ok(metadata) = file.metadata() else {
        return Payload::None;
    };
    let len = metadata.len();
    if len < FOOTER_LEN {
        return Payload::None;
    }
    if file.seek(SeekFrom::End(-(FOOTER_LEN as i64))).is_err() {
        return Payload::None;
    }
    let mut footer = [0u8; FOOTER_LEN as usize];
    if file.read_exact(&mut footer).is_err() {
        return Payload::None;
    }
    if &footer[14..22] != MAGIC {
        return Payload::None;
    }
    let version = u16::from_le_bytes([footer[12], footer[13]]);
    if version != VERSION {
        return Payload::Invalid("unsupported payload version");
    }
    let mut len_bytes = [0u8; 8];
    len_bytes.copy_from_slice(&footer[4..12]);
    let payload_len = u64::from_le_bytes(len_bytes);
    if payload_len > len - FOOTER_LEN {
        return Payload::Invalid("payload length exceeds file size");
    }
    let checksum = u32::from_le_bytes([footer[0], footer[1], footer[2], footer[3]]);
    let start = len - FOOTER_LEN - payload_len;
    if file.seek(SeekFrom::Start(start)).is_err() {
        return Payload::Invalid("cannot read payload");
    }
    let mut payload = vec![0u8; payload_len as usize];
    if file.read_exact(&mut payload).is_err() {
        return Payload::Invalid("cannot read payload");
    }
    if fnv1a(&payload) != checksum {
        return Payload::Invalid("payload checksum mismatch");
    }
    Payload::Valid(payload)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn temp_path(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("korvex-package-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(name);
        let _ = std::fs::remove_file(&path);
        path
    }

    fn write(path: &Path, bytes: &[u8]) {
        let mut f = File::create(path).unwrap();
        f.write_all(bytes).unwrap();
    }

    #[test]
    fn payload_round_trip() {
        let path = temp_path("packed.bin");
        let bytecode = b"pretend bytecode \x00\x01\x02";
        let image = with_payload(b"VM BINARY IMAGE".to_vec(), bytecode);
        write(&path, &image);
        assert_eq!(read_payload(&path), Payload::Valid(bytecode.to_vec()));
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn plain_binary_has_no_payload() {
        let path = temp_path("plain.bin");
        write(&path, b"just a normal executable");
        assert_eq!(read_payload(&path), Payload::None);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn corrupted_payload_is_rejected() {
        let path = temp_path("corrupt.bin");
        let mut image = with_payload(b"VM".to_vec(), b"data");
        let last = image.len() - 10; // inside the checksum/length area
        image[last] ^= 0xFF;
        write(&path, &image);
        assert!(matches!(read_payload(&path), Payload::Invalid(_)));
        let _ = std::fs::remove_file(&path);
    }
}
