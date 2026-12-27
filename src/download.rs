//! Downloads that survive a bad connection.
//!
//! A model can be more than 500 MB. This module carries on where a download stopped, waits and tries
//! again when the connection drops, moves on to a second address when the first one can't help, and
//! checks the free space before it starts. Nothing is used before its SHA-256 fingerprint matches.

use ring::digest::{Context as Sha256Context, SHA256};
use std::fs::File;
use std::io::{ErrorKind, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime};

use crate::models::{is_allowed_download_url, resolve_redirect_url};

const MAX_REDIRECT_HOPS: usize = 6;
/// Tries in a row without a single new megabyte before an address is given up.
const TRIES_AFTER_DATA: u32 = 6;
/// The same, when no address has sent anything yet. Someone who is offline should hear it quickly.
const TRIES_BEFORE_DATA: u32 = 2;
const PROGRESS_BYTES: u64 = 1_000_000;
const SPARE_BYTES: u64 = 200_000_000;
const KEPT_SUFFIX: &str = ".resume";
const KEPT_FOR: Duration = Duration::from_secs(14 * 24 * 60 * 60);

pub(crate) const CANCELED: &str = "Download canceled.";
const RECONNECTING: &str = "Connection lost. Trying again…";

pub(crate) struct Job<'a> {
    /// The same file at one or more addresses, tried in this order.
    pub sources: &'a [&'a str],
    pub dest: &'a Path,
    pub label: &'a str,
    pub max_bytes: u64,
    pub sha256: &'a str,
    /// Keep an unfinished file, so that a later download carries on from it.
    pub keep: bool,
    pub cancel: Option<&'a AtomicBool>,
}

/// What the tests replace: the addresses that are allowed, the waiting and the free space.
struct Net {
    allowed: fn(&str) -> bool,
    first_pause: Duration,
    read_timeout: Duration,
    stall: Duration,
    free_space: fn(&Path) -> Option<u64>,
}

const REAL: Net = Net {
    allowed: is_allowed_download_url,
    first_pause: Duration::from_secs(1),
    read_timeout: Duration::from_secs(15),
    stall: Duration::from_secs(45),
    free_space,
};

enum Fault {
    Canceled,
    /// Another try or another address can't help.
    Final(String),
    /// This address can't help. The next one might.
    Source(String),
    /// The same address may work in a moment. The second text says what to do if it doesn't.
    Retry(String, &'static str),
}

const CHECK_CONNECTION: &str = "Check your internet connection and try again.";
const TRY_LATER: &str = "Try again in a few minutes.";

fn dropped(message: &str) -> Fault {
    Fault::Retry(message.into(), CHECK_CONNECTION)
}

pub(crate) fn fetch(job: &Job, mut on_progress: impl FnMut(&str, u64, u64)) -> Result<(), String> {
    fetch_with(&REAL, job, &mut on_progress)
}

fn fetch_with(net: &Net, job: &Job, on_progress: &mut dyn FnMut(&str, u64, u64)) -> Result<(), String> {
    on_progress(job.label, 0, 0);
    let path = partial_path(job.dest, job.sha256, job.keep);
    let result = Partial::open(&path, job.cancel)
        .and_then(|mut partial| run(net, job, &mut partial, on_progress))
        // The file is closed here. Windows won't rename an open one.
        .and_then(|()| {
            rename_patiently(&path, job.dest)
                .map_err(|e| Fault::Final(format!("Could not finalize downloaded file: {e}")))
        });
    let fault = match result {
        Ok(()) => return Ok(()),
        Err(fault) => fault,
    };
    let kept = path.metadata().map_or(0, |m| m.len());
    if !job.keep || kept == 0 {
        let _ = std::fs::remove_file(&path);
    }
    Err(match fault {
        Fault::Canceled => CANCELED.into(),
        Fault::Final(message) | Fault::Source(message) => message,
        Fault::Retry(message, _) if job.keep && kept > 0 => {
            format!("{message} {} MB is saved, so the next try carries on from there.", kept / 1_000_000)
        }
        Fault::Retry(message, advice) => format!("{message} {advice}"),
    })
}

/// A virus scanner can hold a new file for a moment.
fn rename_patiently(from: &Path, to: &Path) -> std::io::Result<()> {
    for _ in 0..20 {
        if std::fs::rename(from, to).is_ok() {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    std::fs::rename(from, to)
}

fn run(net: &Net, job: &Job, partial: &mut Partial, on_progress: &mut dyn FnMut(&str, u64, u64)) -> Result<(), Fault> {
    let agent = ureq::AgentBuilder::new()
        .redirects(0)
        .timeout_connect(Duration::from_secs(10))
        .timeout_read(net.read_timeout)
        .build();
    let mut last = Fault::Final("This file has no download address.".into());
    for source in job.sources {
        let mut misses = 0;
        // Only bytes beyond this count as progress. A site that starts over each time makes none.
        let mut furthest = partial.len;
        loop {
            let fault = match attempt(net, job, &agent, source, partial, on_progress) {
                Ok(()) => return Ok(()),
                Err(fault) => fault,
            };
            match fault {
                Fault::Canceled | Fault::Final(_) => return Err(fault),
                Fault::Source(_) => {
                    last = fault;
                    break;
                }
                Fault::Retry(..) => last = fault,
            }
            if partial.len >= furthest + PROGRESS_BYTES {
                furthest = partial.len;
                misses = 0;
            }
            misses += 1;
            if misses > if partial.received > 0 { TRIES_AFTER_DATA } else { TRIES_BEFORE_DATA } {
                break;
            }
            on_progress(RECONNECTING, partial.len, partial.total);
            pause(net.first_pause * (1 << (misses - 1)), job.cancel)?;
        }
    }
    Err(last)
}

fn attempt(
    net: &Net,
    job: &Job,
    agent: &ureq::Agent,
    source: &str,
    partial: &mut Partial,
    on_progress: &mut dyn FnMut(&str, u64, u64),
) -> Result<(), Fault> {
    let answer = open(net, job, agent, source, partial.len)?;
    let mut reader = match answer {
        Answer::Body { start, total, reader } => {
            if start != partial.len {
                // The server sent the file from its beginning.
                partial.restart()?;
            }
            partial.total = total;
            if total > job.max_bytes {
                return Err(Fault::Source("File size exceeds safety limit.".into()));
            }
            let missing = total.saturating_sub(partial.len);
            if let Some(free) = job.dest.parent().and_then(net.free_space) {
                if total > 0 && free < missing + SPARE_BYTES {
                    return Err(Fault::Final(no_space(job.dest, missing + SPARE_BYTES - free)));
                }
            }
            reader
        }
        Answer::NothingLeft => return check(job, partial),
        Answer::StartOver => {
            partial.restart()?;
            return Err(Fault::Retry("The download could not carry on.".into(), TRY_LATER));
        }
    };
    let mut buf = [0u8; 64 * 1024];
    let mut last_activity = Instant::now();
    on_progress(job.label, partial.len, partial.total);
    loop {
        if is_canceled(job.cancel) {
            return Err(Fault::Canceled);
        }
        let n = match reader.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => n,
            Err(e) if matches!(e.kind(), ErrorKind::TimedOut | ErrorKind::WouldBlock) => {
                if last_activity.elapsed() > net.stall {
                    return Err(dropped("The download stopped moving."));
                }
                continue;
            }
            Err(_) => return Err(dropped("The connection dropped.")),
        };
        last_activity = Instant::now();
        if partial.len + n as u64 > job.max_bytes {
            partial.restart()?;
            return Err(Fault::Source("Downloaded file exceeded safety limit.".into()));
        }
        partial.add(&buf[..n], job.dest)?;
        on_progress(job.label, partial.len, partial.total);
    }
    if partial.total > 0 && partial.len < partial.total {
        return Err(dropped("The connection dropped."));
    }
    check(job, partial)
}

/// The whole file is here. Use it only if it's exactly the one Draftr expects.
fn check(job: &Job, partial: &mut Partial) -> Result<(), Fault> {
    partial.file.sync_all().map_err(|e| Fault::Final(format!("Could not save the download: {e}")))?;
    if hex(partial.hasher.clone().finish().as_ref()).eq_ignore_ascii_case(job.sha256.trim()) {
        return Ok(());
    }
    // A power cut can leave damaged bytes in a saved file, so that gets one clean start. Bytes that
    // all arrived just now are simply the wrong file.
    let had_saved_bytes = partial.from_disk;
    partial.restart()?;
    let message = "The downloaded file didn't match the one Draftr expects, so it was deleted.".to_owned();
    Err(if had_saved_bytes { Fault::Retry(message, TRY_LATER) } else { Fault::Source(message) })
}

enum Answer {
    Body { start: u64, total: u64, reader: Box<dyn Read + Send + Sync + 'static> },
    /// The server has no bytes after the ones that are already here.
    NothingLeft,
    StartOver,
}

/// Always starts from the fixed address, because the address that it leads to expires.
fn open(net: &Net, job: &Job, agent: &ureq::Agent, source: &str, offset: u64) -> Result<Answer, Fault> {
    let mut url = source.to_owned();
    for _ in 0..=MAX_REDIRECT_HOPS {
        if is_canceled(job.cancel) {
            return Err(Fault::Canceled);
        }
        if !(net.allowed)(&url) {
            return Err(Fault::Source("Download URL was rejected by the allowlist.".into()));
        }
        // A compressed answer would make the byte positions wrong.
        let mut request = agent.get(&url).set("User-Agent", "draftr").set("Accept-Encoding", "identity");
        if offset > 0 {
            request = request.set("Range", &format!("bytes={offset}-"));
        }
        let response = match request.call() {
            Ok(response) => response,
            Err(ureq::Error::Status(416, response)) if offset > 0 => {
                let size = response.header("Content-Range").and_then(|v| v.trim().strip_prefix("bytes */")?.parse().ok());
                return Ok(if size == Some(offset) { Answer::NothingLeft } else { Answer::StartOver });
            }
            Err(ureq::Error::Status(code, _)) => {
                let message = format!("The download site answered with error {code}.");
                return Err(if matches!(code, 408 | 425 | 429 | 500..=599) { Fault::Retry(message, TRY_LATER) } else { Fault::Source(message) });
            }
            Err(ureq::Error::Transport(_)) => {
                return Err(dropped("Draftr could not reach the download site."));
            }
        };
        match response.status() {
            301 | 302 | 303 | 307 | 308 => {
                url = response
                    .header("Location")
                    .and_then(|location| resolve_redirect_url(&url, location))
                    .ok_or_else(|| Fault::Source("Invalid redirect Location header.".into()))?;
            }
            200 => {
                let total = response.header("Content-Length").and_then(|v| v.trim().parse().ok()).unwrap_or(0);
                return Ok(Answer::Body { start: 0, total, reader: response.into_reader() });
            }
            206 => {
                return Ok(match response.header("Content-Range").and_then(parse_content_range) {
                    Some((start, total)) if start == offset => Answer::Body { start, total, reader: response.into_reader() },
                    _ => Answer::StartOver,
                });
            }
            code => return Err(Fault::Source(format!("The download site answered with code {code}."))),
        }
    }
    Err(Fault::Source("Too many redirects while downloading file.".into()))
}

/// `bytes 100-999/1000` starts at 100 and belongs to a file of 1000 bytes.
fn parse_content_range(value: &str) -> Option<(u64, u64)> {
    let (range, total) = value.trim().strip_prefix("bytes ")?.split_once('/')?;
    let (start, end) = range.split_once('-')?;
    let (start, end, total): (u64, u64, u64) = (start.parse().ok()?, end.parse().ok()?, total.parse().ok()?);
    (start <= end && end < total).then_some((start, total))
}

/// The unfinished file, with a running fingerprint of what is in it.
struct Partial {
    file: File,
    hasher: Sha256Context,
    len: u64,
    total: u64,
    /// Bytes that arrived during this download, without the ones saved earlier.
    received: u64,
    from_disk: bool,
}

impl Partial {
    fn open(path: &Path, cancel: Option<&AtomicBool>) -> Result<Self, Fault> {
        let mut options = File::options();
        options.read(true).write(true).create(true).truncate(false);
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            // A second Draftr can't write to the same file.
            options.share_mode(windows_sys::Win32::Storage::FileSystem::FILE_SHARE_READ);
        }
        let file = options.open(path).map_err(|e| Fault::Final(format!("Could not write temporary file: {e}")))?;
        let mut partial = Self { file, hasher: Sha256Context::new(&SHA256), len: 0, total: 0, received: 0, from_disk: false };
        let mut buf = vec![0u8; 1024 * 1024];
        loop {
            if is_canceled(cancel) {
                return Err(Fault::Canceled);
            }
            let n = partial.file.read(&mut buf).map_err(|e| Fault::Final(format!("Could not read the saved download: {e}")))?;
            if n == 0 {
                break;
            }
            partial.hasher.update(&buf[..n]);
            partial.len += n as u64;
        }
        partial.from_disk = partial.len > 0;
        Ok(partial)
    }

    fn add(&mut self, bytes: &[u8], dest: &Path) -> Result<(), Fault> {
        if let Err(e) = self.file.write_all(bytes) {
            // Drop a half-written piece, so that the file and its fingerprint still agree.
            let _ = self.file.set_len(self.len);
            return Err(Fault::Final(if e.kind() == ErrorKind::StorageFull {
                no_space(dest, self.total.saturating_sub(self.len))
            } else {
                format!("Could not save downloaded bytes: {e}")
            }));
        }
        self.hasher.update(bytes);
        self.len += bytes.len() as u64;
        self.received += bytes.len() as u64;
        Ok(())
    }

    fn restart(&mut self) -> Result<(), Fault> {
        self.file
            .set_len(0)
            .and_then(|()| self.file.seek(SeekFrom::Start(0)))
            .map_err(|e| Fault::Final(format!("Could not restart the download: {e}")))?;
        self.hasher = Sha256Context::new(&SHA256);
        self.len = 0;
        self.from_disk = false;
        Ok(())
    }
}

/// A kept file carries the start of its fingerprint in its name, so that a newer version of a model
/// never carries on from an older one.
fn partial_path(dest: &Path, sha256: &str, keep: bool) -> PathBuf {
    let name = dest.file_name().map_or_else(|| "download".into(), |n| n.to_string_lossy().into_owned());
    dest.with_file_name(if keep {
        let short: String = sha256.trim().chars().take(12).collect();
        format!("{name}.{short}{KEPT_SUFFIX}")
    } else {
        format!("{name}.{}.part", std::process::id())
    })
}

fn is_kept(path: &Path) -> bool {
    path.file_name().is_some_and(|n| n.to_string_lossy().ends_with(KEPT_SUFFIX))
}

/// Someone who cancels a download wants its space back.
pub(crate) fn discard_kept(dest: &Path, sha256: &str) {
    let _ = std::fs::remove_file(partial_path(dest, sha256, true));
}

/// An unfinished file that nobody came back to in two weeks only takes up space.
pub(crate) fn sweep_forgotten(dir: &Path) {
    sweep_older_than(dir, KEPT_FOR);
}

fn sweep_older_than(dir: &Path, age: Duration) {
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let old = || {
            let changed = entry.metadata().and_then(|m| m.modified()).ok()?;
            Some(SystemTime::now().duration_since(changed).ok()? > age)
        };
        if is_kept(&entry.path()) && old() == Some(true) {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

fn is_canceled(cancel: Option<&AtomicBool>) -> bool {
    cancel.is_some_and(|flag| flag.load(Ordering::Relaxed))
}

fn pause(length: Duration, cancel: Option<&AtomicBool>) -> Result<(), Fault> {
    let end = Instant::now() + length;
    loop {
        if is_canceled(cancel) {
            return Err(Fault::Canceled);
        }
        let left = end.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Ok(());
        }
        std::thread::sleep(left.min(Duration::from_millis(100)));
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn no_space(dest: &Path, short: u64) -> String {
    let place = match dest.components().next() {
        Some(std::path::Component::Prefix(drive)) => format!("drive {}", drive.as_os_str().to_string_lossy()),
        _ => "this disk".into(),
    };
    format!("There isn't enough room on {place}. Free up about {} MB, then try again.", short.div_ceil(1_000_000).max(1))
}

#[cfg(windows)]
fn free_space(dir: &Path) -> Option<u64> {
    use std::os::windows::ffi::OsStrExt;
    let wide: Vec<u16> = dir.as_os_str().encode_wide().chain(Some(0)).collect();
    let mut free = 0u64;
    // SAFETY: `wide` ends with a zero, `free` outlives the call, and the two other results are optional.
    let ok = unsafe {
        windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW(
            wide.as_ptr(), &mut free, std::ptr::null_mut(), std::ptr::null_mut(),
        )
    };
    (ok != 0).then_some(free)
}

#[cfg(unix)]
#[allow(clippy::unnecessary_cast)] // The field types differ between macOS and Linux.
fn free_space(dir: &Path) -> Option<u64> {
    use std::os::unix::ffi::OsStrExt;
    let path = std::ffi::CString::new(dir.as_os_str().as_bytes()).ok()?;
    let mut stats = std::mem::MaybeUninit::<libc::statvfs>::uninit();
    // SAFETY: `path` ends with a zero, and `stats` is read only after the call filled it.
    let stats = unsafe {
        if libc::statvfs(path.as_ptr(), stats.as_mut_ptr()) != 0 {
            return None;
        }
        stats.assume_init()
    };
    Some(stats.f_bavail as u64 * stats.f_frsize as u64)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader};
    use std::net::{TcpListener, TcpStream};
    use std::sync::{Arc, Mutex};

    /// How the pretend download site answers one request.
    #[derive(Clone, Copy)]
    enum Reply {
        /// Sends the asked part, but hangs up after this many bytes.
        Cut(usize),
        CutFromZero(usize),
        Whole,
        IgnoresRange,
        WrongFile,
        Silent,
        Status(u16),
        Redirect,
        WrongPart,
    }

    struct Site {
        url: String,
        /// The first byte that each request asked for.
        asked: Arc<Mutex<Vec<u64>>>,
    }

    fn file() -> Vec<u8> {
        (0..3_000_000u32).map(|i| (i.wrapping_mul(2_654_435_761) >> 13) as u8).collect()
    }

    fn sha(bytes: &[u8]) -> String {
        hex(ring::digest::digest(&SHA256, bytes).as_ref())
    }

    /// Answers each request with the next reply, and repeats the last one.
    fn site(replies: &[Reply]) -> Site {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/model.gguf", listener.local_addr().unwrap());
        let asked = Arc::new(Mutex::new(Vec::new()));
        let (replies, seen, own_url, data) = (replies.to_vec(), Arc::clone(&asked), url.clone(), file());
        std::thread::spawn(move || {
            for (turn, stream) in listener.incoming().enumerate() {
                let Ok(stream) = stream else { continue };
                let reply = replies[turn.min(replies.len() - 1)];
                let (seen, own_url, data) = (Arc::clone(&seen), own_url.clone(), data.clone());
                std::thread::spawn(move || answer(stream, reply, &seen, &own_url, data));
            }
        });
        Site { url, asked }
    }

    fn answer(mut stream: TcpStream, reply: Reply, seen: &Mutex<Vec<u64>>, own_url: &str, mut data: Vec<u8>) {
        let mut start = 0usize;
        let mut reader = BufReader::new(stream.try_clone().unwrap());
        let mut line = String::new();
        while reader.read_line(&mut line).is_ok_and(|n| n > 2) {
            if let Some(range) = line.to_ascii_lowercase().strip_prefix("range: bytes=") {
                start = range.trim().trim_end_matches('-').parse().unwrap();
            }
            line.clear();
        }
        seen.lock().unwrap().push(start as u64);
        let total = data.len();
        let mut head = |text: String| {
            let _ = stream.write_all(format!("HTTP/1.1 {text}\r\nConnection: close\r\n\r\n").as_bytes());
        };
        let mut cut = usize::MAX;
        match reply {
            Reply::Status(code) => return head(format!("{code} Nope\r\nContent-Length: 0")),
            Reply::Redirect => return head(format!("302 Found\r\nLocation: {own_url}\r\nContent-Length: 0")),
            Reply::IgnoresRange => start = 0,
            Reply::WrongFile => data.iter_mut().for_each(|b| *b ^= 1),
            Reply::Cut(bytes) => cut = bytes,
            Reply::CutFromZero(bytes) => (start, cut) = (0, bytes),
            Reply::Whole | Reply::Silent | Reply::WrongPart => {}
        }
        if start >= total {
            return head(format!("416 No\r\nContent-Range: bytes */{total}\r\nContent-Length: 0"));
        }
        let said = if matches!(reply, Reply::WrongPart) { start.saturating_sub(5) } else { start };
        if start > 0 {
            head(format!("206 Partial\r\nContent-Range: bytes {said}-{}/{total}\r\nContent-Length: {}", total - 1, total - start));
        } else {
            head(format!("200 OK\r\nContent-Length: {total}"));
        }
        if matches!(reply, Reply::Silent) {
            std::thread::sleep(Duration::from_secs(5));
            return;
        }
        let end = start.saturating_add(cut).min(total);
        let _ = stream.write_all(&data[start..end]);
    }

    fn test_net() -> Net {
        Net {
            allowed: |url| url.starts_with("http://127.0.0.1:"),
            first_pause: Duration::from_millis(1),
            read_timeout: Duration::from_secs(10),
            stall: Duration::from_secs(20),
            free_space: |_| Some(u64::MAX / 2),
        }
    }

    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("draftr-download-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }
        fn dest(&self) -> PathBuf {
            self.0.join("model.gguf")
        }
        fn files(&self) -> Vec<String> {
            let mut names: Vec<String> =
                std::fs::read_dir(&self.0).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
            names.sort();
            names
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn download(net: &Net, folder: &Folder, sites: &[&Site], keep: bool) -> Result<(), String> {
        let urls: Vec<&str> = sites.iter().map(|s| s.url.as_str()).collect();
        let (dest, sha256) = (folder.dest(), sha(&file()));
        let job = Job { sources: &urls, dest: &dest, label: "Downloading…", max_bytes: 5_000_000, sha256: &sha256, keep, cancel: None };
        fetch_with(net, &job, &mut |_, _, _| {})
    }

    fn assert_whole(folder: &Folder) {
        assert!(std::fs::read(folder.dest()).unwrap() == file(), "the file must be complete and unchanged");
        assert_eq!(folder.files(), ["model.gguf"], "nothing else may stay behind");
    }

    #[test]
    fn a_dropped_connection_carries_on_from_the_same_byte() {
        let folder = Folder::new("drop");
        let site = site(&[Reply::Cut(1_200_000), Reply::Cut(900_000), Reply::Whole]);
        download(&test_net(), &folder, &[&site], true).unwrap();
        assert_whole(&folder);
        let asked = site.asked.lock().unwrap();
        assert_eq!(asked.len(), 3);
        assert_eq!(asked[0], 0);
        assert!(asked[0] < asked[1] && asked[1] < asked[2], "{asked:?}");
    }

    #[test]
    fn a_silent_connection_is_given_up_and_tried_again() {
        let folder = Folder::new("silent");
        let site = site(&[Reply::Silent, Reply::Whole]);
        let net = Net { read_timeout: Duration::from_millis(500), stall: Duration::from_millis(800), ..test_net() };
        download(&net, &folder, &[&site], true).unwrap();
        assert_whole(&folder);
    }

    #[test]
    fn a_site_that_always_starts_over_and_drops_is_given_up() {
        let folder = Folder::new("loop");
        let site = site(&[Reply::CutFromZero(1_500_000)]);
        let message = download(&test_net(), &folder, &[&site], true).unwrap_err();
        assert!(message.contains("connection dropped"), "{message}");
        assert!(site.asked.lock().unwrap().len() < 10, "it must not fetch the same bytes forever");
    }

    #[test]
    fn a_busy_site_is_not_blamed_on_the_connection() {
        let folder = Folder::new("busy");
        let message = download(&test_net(), &folder, &[&site(&[Reply::Status(503)])], true).unwrap_err();
        assert_eq!(message, "The download site answered with error 503. Try again in a few minutes.");
    }

    #[test]
    fn a_later_start_carries_on_and_a_short_lived_file_does_not_stay() {
        let folder = Folder::new("later");
        let broken = site(&[Reply::Cut(700_000), Reply::Status(503)]);
        let message = download(&test_net(), &folder, &[&broken], true).unwrap_err();
        assert!(message.contains("carries on from there"), "{message}");
        assert_eq!(folder.files().len(), 1);
        assert!(folder.files()[0].ends_with(KEPT_SUFFIX));

        let working = site(&[Reply::Whole]);
        download(&test_net(), &folder, &[&working], true).unwrap();
        assert_whole(&folder);
        assert!(working.asked.lock().unwrap()[0] > 0, "it must not start from zero");

        std::fs::remove_file(folder.dest()).unwrap();
        let broken = site(&[Reply::Cut(700_000), Reply::Status(503)]);
        download(&test_net(), &folder, &[&broken], false).unwrap_err();
        assert!(folder.files().is_empty());
    }

    #[test]
    fn a_file_that_was_already_complete_is_only_checked() {
        let folder = Folder::new("complete");
        std::fs::write(partial_path(&folder.dest(), &sha(&file()), true), file()).unwrap();
        let site = site(&[Reply::Whole]);
        download(&test_net(), &folder, &[&site], true).unwrap();
        assert_whole(&folder);
        assert_eq!(*site.asked.lock().unwrap(), [3_000_000]);
    }

    #[test]
    fn damaged_saved_bytes_lead_to_one_clean_start() {
        let folder = Folder::new("damaged");
        std::fs::write(partial_path(&folder.dest(), &sha(&file()), true), vec![0u8; 500_000]).unwrap();
        let site = site(&[Reply::Whole]);
        download(&test_net(), &folder, &[&site], true).unwrap();
        assert_whole(&folder);
        assert_eq!(*site.asked.lock().unwrap(), [500_000, 0]);
    }

    #[test]
    fn a_site_that_ignores_or_mistakes_the_position_still_gives_the_right_file() {
        for (name, reply) in [("ignores", Reply::IgnoresRange), ("mistakes", Reply::WrongPart)] {
            let folder = Folder::new(name);
            let site = site(&[Reply::Cut(800_000), reply, Reply::Whole]);
            download(&test_net(), &folder, &[&site], true).unwrap();
            assert_whole(&folder);
        }
    }

    #[test]
    fn a_wrong_file_is_never_kept_and_the_second_address_helps() {
        let folder = Folder::new("wrong");
        let wrong = site(&[Reply::WrongFile]);
        let message = download(&test_net(), &folder, &[&wrong], true).unwrap_err();
        assert!(message.contains("didn't match"), "{message}");
        assert!(folder.files().is_empty(), "{:?}", folder.files());
        assert_eq!(wrong.asked.lock().unwrap().len(), 1, "the same wrong file must not be fetched again");

        let good = site(&[Reply::Whole]);
        download(&test_net(), &folder, &[&wrong, &good], true).unwrap();
        assert_whole(&folder);
    }

    #[test]
    fn the_second_address_carries_on_with_what_the_first_one_sent() {
        let folder = Folder::new("second");
        let gone = site(&[Reply::Cut(1_500_000), Reply::Status(404)]);
        let backup = site(&[Reply::Whole]);
        download(&test_net(), &folder, &[&gone, &backup], true).unwrap();
        assert_whole(&folder);
        assert!(backup.asked.lock().unwrap()[0] > 0);
    }

    #[test]
    fn an_endless_redirect_and_a_forbidden_address_are_refused() {
        let folder = Folder::new("redirect");
        let message = download(&test_net(), &folder, &[&site(&[Reply::Redirect])], true).unwrap_err();
        assert!(message.contains("Too many redirects"), "{message}");
        let message = download(&REAL, &folder, &[&site(&[Reply::Whole])], true).unwrap_err();
        assert!(message.contains("allowlist"), "{message}");
        assert!(folder.files().is_empty());
    }

    #[test]
    fn too_little_space_stops_before_anything_is_saved() {
        let folder = Folder::new("space");
        let net = Net { free_space: |_| Some(150_000_000), ..test_net() };
        let message = download(&net, &folder, &[&site(&[Reply::Whole])], true).unwrap_err();
        assert!(message.contains("enough room") && message.contains("53 MB"), "{message}");
        assert!(folder.files().is_empty());
        assert!(free_space(&folder.0).is_some_and(|free| free > 0));
    }

    #[test]
    fn being_offline_is_said_quickly_and_plainly() {
        let folder = Folder::new("offline");
        let port = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        let nobody = Site { url: format!("http://127.0.0.1:{port}/model.gguf"), asked: Arc::default() };
        let message = download(&test_net(), &folder, &[&nobody], true).unwrap_err();
        assert_eq!(message, "Draftr could not reach the download site. Check your internet connection and try again.");
        assert!(folder.files().is_empty());
    }

    #[test]
    fn cancel_works_during_a_download_and_between_two_tries() {
        let folder = Folder::new("cancel");
        let sha256 = sha(&file());
        let dest = folder.dest();
        for (replies, pause) in [(vec![Reply::Whole], 1), (vec![Reply::Cut(900_000), Reply::Status(503)], 60_000)] {
            let site = site(&replies);
            let cancel = AtomicBool::new(false);
            let urls = [site.url.as_str()];
            let job = Job { sources: &urls, dest: &dest, label: "Downloading…", max_bytes: 5_000_000, sha256: &sha256, keep: true, cancel: Some(&cancel) };
            let net = Net { first_pause: Duration::from_millis(pause), ..test_net() };
            let started = Instant::now();
            let message = fetch_with(&net, &job, &mut |status, bytes, _| {
                if (pause == 1 && bytes > 0) || status == RECONNECTING {
                    cancel.store(true, Ordering::Relaxed);
                }
            });
            assert_eq!(message.unwrap_err(), CANCELED);
            assert!(started.elapsed() < Duration::from_secs(10));
            assert!(!dest.exists());
            let other = folder.0.join("other.gguf.0123456789ab.resume");
            std::fs::write(&other, b"another model").unwrap();
            discard_kept(&dest, &sha256);
            assert_eq!(folder.files(), ["other.gguf.0123456789ab.resume"], "another model's saved part must stay");
            std::fs::remove_file(other).unwrap();
        }
    }

    /// The real thing: stop a real model halfway, as Quit does, and carry on.
    #[test]
    #[ignore = "downloads a speech model"]
    fn live_model_download_stops_and_carries_on() {
        let folder = Folder::new("live");
        let dest = folder.dest();
        let entry = crate::models::find_speech_entry("whisper:ggml-small.en-q5_1.bin").unwrap();
        let cancel = AtomicBool::new(false);
        let sources = [entry.download_url];
        let job = Job { sources: &sources, dest: &dest, label: "Downloading…", max_bytes: 400_000_000, sha256: entry.sha256, keep: true, cancel: Some(&cancel) };
        let stopped = fetch(&job, |_, bytes, _| {
            if bytes > 60_000_000 {
                cancel.store(true, Ordering::Relaxed);
            }
        });
        assert_eq!(stopped.unwrap_err(), CANCELED);
        assert!(!dest.exists());
        cancel.store(false, Ordering::Relaxed);
        let mut first = None;
        fetch(&job, |_, bytes, total| {
            if total > 0 {
                first.get_or_insert(bytes);
            }
        })
        .unwrap();
        println!("carried on from {first:?} of {} bytes", dest.metadata().unwrap().len());
        assert!(first.unwrap() > 60_000_000, "it must not start from zero");
        assert_eq!(folder.files(), ["model.gguf"]);
    }

    #[test]
    fn only_forgotten_unfinished_files_are_swept() {
        let folder = Folder::new("sweep");
        let kept = partial_path(&folder.dest(), &sha(b"a"), true);
        std::fs::write(&kept, b"part").unwrap();
        std::fs::write(folder.dest(), b"a finished model").unwrap();
        sweep_forgotten(&folder.0);
        assert!(kept.exists());
        std::thread::sleep(Duration::from_millis(30));
        sweep_older_than(&folder.0, Duration::from_millis(5));
        assert_eq!(folder.files(), ["model.gguf"]);
        assert_ne!(kept, partial_path(&folder.dest(), &sha(b"b"), true), "a newer model must not carry on from an older one");
    }

    #[test]
    fn content_range_is_read_strictly() {
        assert_eq!(parse_content_range("bytes 100-999/1000"), Some((100, 1000)));
        for bad in ["", "bytes */1000", "bytes 5-4/10", "bytes 0-10/10", "bytes 0-9/*", "items 0-9/10", "bytes -1-9/10"] {
            assert_eq!(parse_content_range(bad), None, "{bad}");
        }
    }
}
