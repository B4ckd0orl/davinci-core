//! `POST /api/update`: the browser pushes the new release ELF and the payload verifies it before
//! swapping it in. No TLS client and no new dependency (DESIGN.md "Web API"): the console already
//! has a browser with internet, and the swap is atomic, so a failed upload can never damage the
//! copy the tile boots. The digest GitHub publishes for the asset is checked by the browser and
//! re-checked here against the bytes that actually arrived.

use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crate::sha256::{self, Sha256};

/// Request header carrying the expected SHA-256 (lowercase hex, optional `sha256:` prefix).
pub const SHA_HEADER: &str = "X-Davinci-Sha256";
/// Smaller than any payload we ship (the release ELF is ~17 MiB) → refuse before writing.
pub const MIN_UPDATE: usize = 4 << 10;
/// Hard ceiling for one push; checked before a single byte reaches the disk.
pub const MAX_UPDATE: usize = 64 << 20;
/// One upload at a time: they share the temp file name.
static UPLOAD: std::sync::Mutex<()> = std::sync::Mutex::new(());
/// A client that stalls must not hold the upload slot forever (the socket timeout is per read).
const DEADLINE: Duration = Duration::from_secs(120);
const CHUNK: usize = 64 << 10;

/// `dest` plus `.tmp`, in the same directory so the final rename stays on one filesystem.
fn temp_of(dest: &Path) -> PathBuf {
    let mut name = dest.as_os_str().to_os_string();
    name.push(".update.tmp");
    PathBuf::from(name)
}

fn parse_sha(text: &str) -> Result<[u8; 32], (u16, String)> {
    let bad = || {
        (
            400u16,
            format!("{SHA_HEADER} must be the 64 hex digits of the file's SHA-256"),
        )
    };
    let text = text.trim();
    // GitHub's API reports the digest as "sha256:<hex>"; accept both spellings.
    let text = text.strip_prefix("sha256:").unwrap_or(text);
    if text.len() != 64 || !text.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(bad());
    }
    let mut out = [0u8; 32];
    for (i, byte) in out.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&text[i * 2..i * 2 + 2], 16).map_err(|_| bad())?;
    }
    Ok(out)
}

/// The header every DAVVINCI payload carries: 64-bit, little-endian, x86-64, ET_EXEC or ET_DYN
/// (the published release ELF starts `7f 45 4c 46 02 01 01 … 03 00 3e 00`, e_ehsize 64).
fn elf_header_ok(b: &[u8]) -> bool {
    b.len() >= 56
        && b.starts_with(b"\x7fELF")
        && b[4] == 2
        && b[5] == 1
        && b[6] == 1
        && matches!(u16::from_le_bytes([b[16], b[17]]), 2 | 3)
        && u16::from_le_bytes([b[18], b[19]]) == 0x3e
        && u16::from_le_bytes([b[52], b[53]]) == 64
}

/// Appends one chunk to the temp file, the hash and the first 64 bytes (the ELF header).
fn push(
    file: &mut fs::File,
    hasher: &mut Sha256,
    prefix: &mut Vec<u8>,
    offset: usize,
    chunk: &[u8],
    len: usize,
) -> Result<(), (u16, String)> {
    if offset.saturating_add(chunk.len()) > len {
        return Err((400, "the request body is longer than its Content-Length".into()));
    }
    file.write_all(chunk)
        .map_err(|e| (500u16, format!("writing the update failed: {e}")))?;
    hasher.update(chunk);
    if prefix.len() < 64 {
        let take = (64 - prefix.len()).min(chunk.len());
        prefix.extend_from_slice(&chunk[..take]);
    }
    Ok(())
}

/// Streams `len` bytes (the ones already past the request header come in `first`, the rest from
/// `rest`) into a temp file beside `dest`, verifies size, ELF header and SHA-256, and only then
/// renames it over `dest`. Every failure removes the temp file and leaves `dest` untouched.
/// Returns the number of bytes saved.
pub fn receive(
    first: Vec<u8>,
    rest: &mut impl Read,
    len: usize,
    sha: &str,
    dest: &Path,
) -> Result<usize, (u16, String)> {
    let _slot = UPLOAD
        .try_lock()
        .map_err(|_| (409u16, "another update upload is already running".into()))?;
    let expected = parse_sha(sha)?;
    if len < MIN_UPDATE {
        return Err((400, format!("the update is too small ({len} bytes)")));
    }
    if len > MAX_UPDATE {
        return Err((413, format!("the update is too large ({len} bytes; limit {MAX_UPDATE})")));
    }
    let tmp = temp_of(dest);
    let mut file = fs::File::create(&tmp)
        .map_err(|e| (500u16, format!("creating {} failed: {e}", tmp.display())))?;
    let mut hasher = Sha256::new();
    let mut prefix: Vec<u8> = Vec::with_capacity(64);
    let mut buf = vec![0u8; CHUNK];
    let (pending, mut at, mut got) = (first, 0usize, 0usize);
    let deadline = Instant::now() + DEADLINE;
    let mut outcome: Result<(), (u16, String)> = Ok(());
    while got < len {
        if Instant::now() >= deadline {
            outcome = Err((408u16, "the upload did not finish in time".into()));
            break;
        }
        let want = (len - got).min(buf.len());
        let mut filled = 0usize;
        if at < pending.len() {
            let n = (pending.len() - at).min(want);
            buf[..n].copy_from_slice(&pending[at..at + n]);
            at += n;
            filled = n;
        }
        while filled < want {
            match rest.read(&mut buf[filled..want]) {
                Ok(0) => break,
                Ok(n) => filled += n,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(e) => {
                    outcome = Err((400, format!("reading the upload failed: {e}")));
                    break;
                }
            }
        }
        if outcome.is_err() {
            break;
        }
        if filled == 0 {
            outcome = Err((400, "the upload ended before Content-Length bytes arrived".into()));
            break;
        }
        if let Err(e) = push(&mut file, &mut hasher, &mut prefix, got, &buf[..filled], len) {
            outcome = Err(e);
            break;
        }
        got += filled;
    }
    let _ = file.sync_all();
    drop(file);
    if let Err((code, message)) = outcome {
        let _ = fs::remove_file(&tmp);
        return Err((code, message));
    }
    if got != len {
        let _ = fs::remove_file(&tmp);
        return Err((400, format!("the upload carried {got} of {len} bytes")));
    }
    let digest = hasher.finish();
    if digest != expected {
        let _ = fs::remove_file(&tmp);
        return Err((
            400,
            format!(
                "SHA-256 mismatch (expected {}, received {}); nothing was saved",
                sha256::to_hex(&expected),
                sha256::to_hex(&digest)
            ),
        ));
    }
    if !elf_header_ok(&prefix) {
        let _ = fs::remove_file(&tmp);
        return Err((400, "the file is not a 64-bit little-endian x86-64 ELF payload".into()));
    }
    if let Err(e) = fs::rename(&tmp, dest) {
        let _ = fs::remove_file(&tmp);
        return Err((500, format!("saving the update over {} failed: {e}", dest.display())));
    }
    Ok(got)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;
    use std::sync::Mutex;

    /// The tests share the upload slot; serialise them like installer-tests does.
    static LOCK: Mutex<()> = Mutex::new(());

    fn synthetic_elf(size: usize) -> Vec<u8> {
        let mut v = vec![0u8; size];
        v[0..4].copy_from_slice(b"\x7fELF");
        v[4] = 2;
        v[5] = 1;
        v[6] = 1;
        v[16..18].copy_from_slice(&3u16.to_le_bytes()); // ET_DYN
        v[18..20].copy_from_slice(&0x3eu16.to_le_bytes()); // EM_X86_64
        v[52..54].copy_from_slice(&64u16.to_le_bytes()); // e_ehsize
        for (i, byte) in v.iter_mut().enumerate().skip(64) {
            *byte = (i % 251) as u8;
        }
        v
    }

    fn fixture() -> (PathBuf, PathBuf) {
        let dir = std::env::temp_dir().join(format!("davinci-update-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let dest = dir.join("davinci-core.elf");
        fs::write(&dest, b"the running copy").unwrap();
        (dir, dest)
    }

    fn upload(dest: &Path, bytes: &[u8], sha: &str, split: usize) -> Result<usize, (u16, String)> {
        let (head, tail) = bytes.split_at(split.min(bytes.len()));
        let mut rest = Cursor::new(tail.to_vec());
        receive(head.to_vec(), &mut rest, bytes.len(), sha, dest)
    }

    #[test]
    fn a_verified_upload_replaces_the_copy_and_leaves_no_temp_file() {
        let _g = LOCK.lock().unwrap();
        let (dir, dest) = fixture();
        let bytes = synthetic_elf(9_000);
        let sha = sha256::hex(&bytes);
        // The head bytes already consumed by the request reader, and an empty split, both work.
        for split in [0usize, 100, 9_000] {
            assert_eq!(upload(&dest, &bytes, &sha, split).unwrap(), bytes.len());
        }
        assert_eq!(fs::read(&dest).unwrap(), bytes);
        assert!(!temp_of(&dest).exists());
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_wrong_digest_never_touches_the_running_copy() {
        let _g = LOCK.lock().unwrap();
        let (dir, dest) = fixture();
        let bytes = synthetic_elf(9_000);
        let err = upload(&dest, &bytes, &"0".repeat(64), 64).unwrap_err();
        assert_eq!(err.0, 400);
        assert!(err.1.contains("SHA-256 mismatch"), "{}", err.1);
        assert_eq!(fs::read(&dest).unwrap(), b"the running copy");
        assert!(!temp_of(&dest).exists());
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_file_that_is_not_an_elf_is_refused() {
        let _g = LOCK.lock().unwrap();
        let (dir, dest) = fixture();
        let bytes = vec![b'x'; 9_000];
        let sha = sha256::hex(&bytes);
        let err = upload(&dest, &bytes, &sha, 0).unwrap_err();
        assert_eq!(err.0, 400);
        assert!(err.1.contains("ELF"), "{}", err.1);
        assert_eq!(fs::read(&dest).unwrap(), b"the running copy");
        assert!(!temp_of(&dest).exists());
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn size_limits_and_truncated_streams_fail_before_the_swap() {
        let _g = LOCK.lock().unwrap();
        let (dir, dest) = fixture();
        let sha = "0".repeat(64);
        assert_eq!(receive(Vec::new(), &mut Cursor::new(Vec::new()), MIN_UPDATE - 1, &sha, &dest).unwrap_err().0, 400);
        assert_eq!(receive(Vec::new(), &mut Cursor::new(Vec::new()), MAX_UPDATE + 1, &sha, &dest).unwrap_err().0, 413);
        // Declares 9000 bytes, sends 100: nothing may reach the destination.
        let bytes = synthetic_elf(9_000);
        let sha = sha256::hex(&bytes);
        let short = bytes[..100].to_vec();
        let err = receive(short, &mut Cursor::new(Vec::new()), bytes.len(), &sha, &dest).unwrap_err();
        assert_eq!(err.0, 400);
        assert_eq!(fs::read(&dest).unwrap(), b"the running copy");
        assert!(!temp_of(&dest).exists());
        // The size rejections above never created a temp file either.
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_sha_header_accepts_the_github_digest_spelling() {
        let _g = LOCK.lock().unwrap();
        let hex = sha256::hex(b"abc");
        assert_eq!(parse_sha(&hex).unwrap(), parse_sha(&format!("sha256:{hex}")).unwrap());
        assert_eq!(parse_sha("sha256:xyz").unwrap_err().0, 400);
        assert_eq!(parse_sha("").unwrap_err().0, 400);
        assert_eq!(parse_sha(&"A".repeat(64)).unwrap()[0], 0xaa);
    }
}
