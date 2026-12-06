//! The send queue a phone drives (SL-J04/J05): many photographs to the paired desktop's album,
//! over the one upload protocol, with the keep-or-remove decision riding on every item.
//!
//! `client::Client::upload` is one photograph, proven against the real server in the loopback
//! harness. What the phone app needs on top of it is a *run*: read each photograph's bytes from
//! the device, send it, survive one photograph failing without losing the rest, and report the
//! whole run's progress to an interface that repaints between items. That run lives here — beside
//! the client, not in the app — so the app cannot grow a second upload flow and so the loopback
//! harness can prove the queue against the real server process the way it proves the client.
//!
//! A run owns one worker thread. The interface never blocks on it: it polls [`SendQueue::report`]
//! each frame, cancels with [`SendQueue::cancel`], and reads the run's result once through
//! [`SendQueue::take_outcome`]. Nothing here deletes anything: the ack's
//! [`LocalCopy::Remove`](crate::client::LocalCopy::Remove) is a *decision the caller carries out*,
//! and the outcome names the ids that chose it ([SendOutcome::to_remove]). On a phone the app hands
//! those ids to its own audited delete path, because only the app holds the library — the queue
//! holds a path, not a catalog.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use crate::client::{Client, ClientError, LocalCopy, Transport, UploadItem, Wire};
use crate::tls::Pin;

/// One photograph queued for the desktop.
///
/// The bytes are *not* held here: a library of photographs is megabytes a queue should not pin in
/// memory, and the worker reads each file only when its turn comes.
#[derive(Debug, Clone)]
pub struct SendItem {
    /// The device's own photo id, echoed back in a failure so the interface can name the row.
    pub id: u64,
    /// The file name it asks to land under. The server sanitises and never overwrites, so the
    /// ack's published name is the truth, not this.
    pub name: String,
    /// Where the worker reads the bytes from.
    pub path: PathBuf,
    /// The phone's content key for the file (SL-J11.6), so the run can ask the desktop which
    /// files it already holds before uploading. `0` is no identity — a file indexed before the
    /// scan read keys, or one the caller cannot key — and it matches nothing, so it is sent.
    pub key: u64,
    /// The keep-or-remove toggle (SL-J05), chosen when the item is queued and applied on the
    /// ack — including when the transfer needed a resume to get there, because the decision
    /// lives on the item, not the connection.
    pub remove_after_upload: bool,
}

/// What one finished run produced.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SendOutcome {
    /// Photographs the server accepted and verified.
    pub sent: usize,
    /// Of those, how many the toggle said keep on the device.
    pub kept: usize,
    /// Of those, how many the toggle said remove once the server held the file.
    pub removed: usize,
    /// Photographs the ack said to remove from the device, by the device's own id. The caller
    /// carries the decision out — this crate holds paths, not the library that can audit and
    /// delete a file — and one id appears here only when the server confirmed the bytes.
    pub to_remove: Vec<u64>,
    /// Photographs the desktop's library already held, so the run did not upload them. They
    /// stay on the phone whatever the toggle said: nothing was transferred, so nothing may be
    /// removed, and no ack named them.
    pub skipped: usize,
    /// The content keys the run learned the computer holds (SL-J11.6): the files its library
    /// already had, plus every file the server verified as this run uploaded. Sorted and
    /// deduplicated, and never `0` — a file with no identity is not remembered as anywhere.
    ///
    /// The phone badges its own cells these keys name, so a person choosing what to send can
    /// see what the computer already has. Empty when the run never got that far.
    pub on_server: Vec<u64>,
    /// Photographs that did not land, with the reason each one failed: a file that cannot be
    /// read, or the server's own refusal for that file. The run continues past these.
    pub failed: Vec<(u64, String)>,
    /// True when the person cancelled the run: the remaining items were never attempted.
    pub cancelled: bool,
    /// A connection-level failure that ended the run early — the device could not reach the
    /// desktop at all, so retrying the remaining items would only queue the same failure.
    pub error: Option<String>,
}

/// How a run answers a desktop that stops answering mid-run (M8's reconnect).
///
/// A phone that walks out of Wi-Fi range, or a Mac that goes to sleep between two photographs,
/// used to end the whole queue at the first refused connection: every photograph after it was
/// never attempted, and the person had to select them again. The run now waits and tries the
/// same photograph again, resuming from the server's own received count, before it calls the
/// link dead. Zero attempts keeps the old behaviour for a caller that wants it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Reconnect {
    /// How many more times one photograph may be tried after a refused connection. The first
    /// try is not counted here, so `0` means the first refusal ends the run.
    pub attempts: u32,
    /// The wait before the first retry, in milliseconds. Each later wait doubles.
    pub delay_ms: u64,
    /// The longest any single wait may be, in milliseconds.
    pub cap_ms: u64,
}

impl Default for Reconnect {
    /// Four more tries, half a second apart at first and doubling to eight: enough for a phone
    /// that has just rejoined the network or a desktop that woke, and short enough that a person
    /// waiting at the screen is never left guessing for long.
    fn default() -> Self {
        Self {
            attempts: 4,
            delay_ms: 500,
            cap_ms: 8_000,
        }
    }
}

impl Reconnect {
    /// The wait before retry number `retry` (0-based: the wait before the first retry).
    #[must_use]
    pub fn wait(&self, retry: u32) -> std::time::Duration {
        let factor = 1u64 << retry.min(20);
        let doubled = self.delay_ms.saturating_mul(factor);
        std::time::Duration::from_millis(doubled.min(self.cap_ms.max(self.delay_ms)))
    }

    /// The most attempts one photograph may take, the first try included: what the interface
    /// says as `attempt n of total`.
    #[must_use]
    pub fn total(&self) -> u32 {
        self.attempts.saturating_add(1)
    }
}

/// The attempt a waiting run is about to make, for a frame that says what it is doing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Attempt {
    /// The attempt this wait leads to, counting the first try as 1.
    pub next: u32,
    /// The most attempts one photograph may take, the first included.
    pub total: u32,
}

/// The progress one run reports while it works, read every frame.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SendReport {
    /// A worker is alive and still has photographs to send.
    pub running: bool,
    /// Photographs finished this run — landed or failed, both count as finished.
    pub done: usize,
    /// Photographs queued this run.
    pub total: usize,
    /// Bytes of the photograph in flight that the desktop has acknowledged (SL-J11.6).
    pub sent: u64,
    /// The whole size of the photograph in flight, in bytes. Zero when no file is open.
    pub size: u64,
    /// The photograph the worker is on right now, by name.
    pub current: Option<String>,
    /// The run is waiting to try again after the desktop stopped answering. `None` while it is
    /// sending, so a section that paints only this one state never claims a wait it is not in.
    pub waiting: Option<Attempt>,
}

struct Shared {
    running: bool,
    done: usize,
    total: usize,
    sent: u64,
    size: u64,
    current: Option<String>,
    waiting: Option<Attempt>,
    finished: Option<SendOutcome>,
}

/// A queued run, in flight on its own thread.
///
/// Dropping it does not stop the worker: the run finishes (or is cancelled) and its outcome sits
/// in the shared state until [`SendQueue::take_outcome`] reads it, so a phone that put the app in
/// the background does not lose the answer.
pub struct SendQueue {
    shared: Arc<Mutex<Shared>>,
    cancel: Arc<AtomicBool>,
}

impl SendQueue {
    /// Start a run: pair with the desktop at `addr` (the address its `listening` line announced)
    /// under the device's stored token, and send every item in order on the worker thread.
    pub fn spawn(addr: impl Into<String> + Send + 'static, token: impl Into<String> + Send + 'static, items: Vec<SendItem>) -> Self {
        Self::spawn_on(addr, token, None, items)
    }

    /// Start a run over the wire `pin` names: TLS when the device holds a pinned fingerprint,
    /// the plain HTTP wire when it does not.
    pub fn spawn_on(
        addr: impl Into<String> + Send + 'static,
        token: impl Into<String> + Send + 'static,
        pin: Option<Pin>,
        items: Vec<SendItem>,
    ) -> Self {
        Self::spawn_reconnecting(addr, token, pin, Reconnect::default(), items)
    }

    /// Start a run with an explicit reconnect policy (M8): how many more times a photograph is
    /// tried after the desktop stops answering, and how long the run waits between tries. The
    /// retry re-enters the resumable upload under the same transfer id, so it continues from the
    /// server's received count instead of sending the bytes again.
    pub fn spawn_reconnecting(
        addr: impl Into<String> + Send + 'static,
        token: impl Into<String> + Send + 'static,
        pin: Option<Pin>,
        reconnect: Reconnect,
        items: Vec<SendItem>,
    ) -> Self {
        let shared = Arc::new(Mutex::new(Shared {
            running: true,
            done: 0,
            total: items.len(),
            sent: 0,
            size: 0,
            current: None,
            waiting: None,
            finished: None,
        }));
        let cancel = Arc::new(AtomicBool::new(false));
        let worker_shared = shared.clone();
        let worker_cancel = cancel.clone();
        let spawned = std::thread::Builder::new()
            .name("sortlens-send".into())
            .spawn(move || run(worker_shared, worker_cancel, addr.into(), token.into(), pin, reconnect, items));
        if let Err(error) = spawned {
            // No worker means no run: report the reason once instead of a queue that claims to
            // be running forever with nothing behind it.
            finish(
                &shared,
                SendOutcome {
                    error: Some(format!("the send thread could not start: {error}")),
                    ..SendOutcome::default()
                },
            );
        }
        Self { shared, cancel }
    }

    /// The run's progress, for a frame to paint.
    #[must_use]
    pub fn report(&self) -> SendReport {
        let shared = self.shared.lock().ok();
        let Some(shared) = shared else {
            return SendReport::default();
        };
        SendReport {
            running: shared.running,
            done: shared.done,
            total: shared.total,
            sent: shared.sent,
            size: shared.size,
            current: shared.current.clone(),
            waiting: shared.waiting,
        }
    }

    /// Ask the worker to stop after the photograph it is on. A photograph half-sent stays a
    /// server-side partial: the next run resumes it from the received count, nothing is lost.
    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::SeqCst);
    }

    /// The finished run's result, once. `None` while it still works.
    pub fn take_outcome(&mut self) -> Option<SendOutcome> {
        self.shared.lock().ok()?.finished.take()
    }
}

/// The worker's whole body: connect, then one photograph at a time, reporting as it goes.
fn run(
    shared: Arc<Mutex<Shared>>,
    cancel: Arc<AtomicBool>,
    addr: String,
    token: String,
    pin: Option<Pin>,
    reconnect: Reconnect,
    items: Vec<SendItem>,
) {
    let mut outcome = SendOutcome::default();
    let mut client = match Wire::new(addr, pin) {
        Ok(wire) => Client::paired(token, wire),
        // A run that would have crossed the network in the clear is refused before its first
        // byte: no file is read and nothing is sent (SL-J11.8).
        Err(error) => {
            outcome.error = Some(error.to_string());
            finish(&shared, outcome);
            return;
        }
    };
    if let Err(error) = client.health() {
        // The first look is not retried: a run started against an address that never answers
        // should say so at once, not hold the person at "Sending…" through a minute of waiting.
        outcome.error = Some(error.to_string());
        finish(&shared, outcome);
        return;
    }
    // One "which of these do you have?" for the whole run, before the first byte moves: the
    // files the desktop's library already holds are not uploaded again (SL-J11.6).
    let held = held_on_the_desktop(&mut client, &items);
    for item in &items {
        if cancel.load(Ordering::SeqCst) {
            outcome.cancelled = true;
            break;
        }
        if item.key != 0 && held.contains(&item.key) {
            outcome.skipped += 1;
            outcome.on_server.push(item.key);
            if let Ok(mut shared) = shared.lock() {
                shared.done += 1;
                shared.waiting = None;
                shared.sent = 0;
                shared.size = 0;
            }
            continue;
        }
        {
            let Ok(mut shared) = shared.lock() else { return };
            shared.current = Some(item.name.clone());
            shared.waiting = None;
        }
        let stop = send_one(&shared, &cancel, &mut client, &reconnect, item, &mut outcome);
        if let Ok(mut shared) = shared.lock() {
            shared.done += 1;
            shared.waiting = None;
            shared.sent = 0;
            shared.size = 0;
        }
        if stop {
            break;
        }
    }
    if let Ok(mut shared) = shared.lock() {
        shared.current = None;
        shared.waiting = None;
    }
    // The badge reads a set: a file the desktop already had and one this run uploaded are one
    // fact, and the queue's order is the selection's, not an identity's.
    outcome.on_server.sort_unstable();
    outcome.on_server.dedup();
    finish(&shared, outcome);
}

/// The keys the desktop says it already holds, among those the run's items carry (SL-J11.6).
///
/// Dedupe is a courtesy, never a gate: a check that fails still sends every item, which is
/// exactly what the queue did before this question existed. `0` is no identity and is never
/// asked, so an unkeyed item is sent rather than skipped on a key it does not have.
fn held_on_the_desktop<T: Transport>(client: &mut Client<T>, items: &[SendItem]) -> std::collections::HashSet<u64> {
    let keys: Vec<u64> = items.iter().map(|item| item.key).filter(|key| *key != 0).collect();
    if keys.is_empty() {
        return std::collections::HashSet::new();
    }
    client.held_keys(&keys).map(|held| held.into_iter().collect()).unwrap_or_default()
}

/// Send one photograph, recording exactly one of the three ways it can go: landed, refused, or
/// the device could not reach the desktop at all.
///
/// A refused connection is retried under the policy — the same transfer id, so the upload
/// resumes from the server's received count — and only when every retry is refused does the run
/// stop with one reason, because a dead link fails each remaining item the same way. Returns
/// whether the run must stop. The wait between tries is published on the shared state as it
/// starts, so the section says what the run is doing instead of sitting on the last photograph.
fn send_one(
    shared: &Mutex<Shared>,
    cancel: &AtomicBool,
    client: &mut Client<Wire>,
    reconnect: &Reconnect,
    item: &SendItem,
    outcome: &mut SendOutcome,
) -> bool {
    let bytes = match std::fs::read(&item.path) {
        Ok(bytes) => bytes,
        Err(error) => {
            outcome.failed.push((item.id, format!("the file could not be read: {error}")));
            return false;
        }
    };
    let size = bytes.len() as u64;
    if let Ok(mut shared) = shared.lock() {
        shared.sent = 0;
        shared.size = size;
    }
    let upload = UploadItem::new(item.name.clone(), bytes, item.remove_after_upload);
    let mut progress = |sent: u64| {
        if let Ok(mut shared) = shared.lock() {
            shared.sent = sent.min(size);
        }
    };
    let mut retry = 0u32;
    loop {
        if cancel.load(Ordering::SeqCst) {
            return false;
        }
        match client.upload_with_progress(&upload, &mut progress) {
            Ok(ack) => {
                outcome.sent += 1;
                if item.key != 0 {
                    outcome.on_server.push(item.key);
                }
                match ack.local_copy {
                    LocalCopy::Keep => outcome.kept += 1,
                    LocalCopy::Remove => {
                        outcome.removed += 1;
                        outcome.to_remove.push(item.id);
                    }
                }
                return false;
            }
            Err(ClientError::Connection(reason)) => {
                if retry >= reconnect.attempts {
                    let reason = format!("could not reach the server: {reason}");
                    outcome.failed.push((item.id, reason.clone()));
                    outcome.error = Some(reason);
                    return true;
                }
                let attempt = Attempt {
                    next: retry + 2,
                    total: reconnect.total(),
                };
                if let Ok(mut shared) = shared.lock() {
                    shared.waiting = Some(attempt);
                }
                // The wait is the run's own sleep, so it never reaches a frame: the worker is
                // its own thread and the interface reads the state above.
                std::thread::sleep(reconnect.wait(retry));
                retry += 1;
                continue;
            }
            Err(error) => {
                outcome.failed.push((item.id, error.to_string()));
                return false;
            }
        }
    }
}

/// Publish the result and let the report say the run is over.
fn finish(shared: &Mutex<Shared>, outcome: SendOutcome) {
    if let Ok(mut shared) = shared.lock() {
        shared.finished = Some(outcome);
        shared.current = None;
        shared.sent = 0;
        shared.size = 0;
        shared.running = false;
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use std::collections::HashMap;
    use std::io::{Read, Write};
    use std::net::TcpListener;

    /// How the fake desktop treats a request it recognises (M8's reconnect): a desktop that
    /// drops the link and stops answering, or one that answers a refusal it means.
    #[derive(Clone, Copy)]
    enum Failure {
        /// Close the connection without a word — the phone reads that as "could not reach".
        /// `times` says how many matching requests go unanswered; `0` means every one, which
        /// is a desktop that never comes back.
        Drop {
            header: &'static str,
            contains: &'static str,
            times: usize,
        },
        /// Answer a refusal with a status and a reason.
        Refuse {
            header: &'static str,
            contains: &'static str,
            status: u16,
            message: &'static str,
        },
    }

    /// A minimal upload server in-process, over real TCP: the same wire the phone speaks,
    /// without spawning `sortlens-server`. It keeps one partial per transfer id, answers an
    /// intermediate chunk with the received count, and answers the completing chunk — the one
    /// carrying `X-Content-Sha256` — with `saved`. With a [Failure], every request it
    /// recognises (after the connection test, which always answers so a run can start) is
    /// dropped or refused, and how many it treated that way is counted.
    struct FakeServer {
        addr: String,
        stop: Arc<AtomicBool>,
        failed: Arc<std::sync::atomic::AtomicUsize>,
        /// What the server holds per transfer id, reachable after the run: a resumed transfer
        /// must leave one copy of the bytes, not the first attempt's plus the retry's.
        partials: Arc<Mutex<HashMap<String, Vec<u8>>>>,
    }

    impl FakeServer {
        fn start() -> Self {
            Self::start_with_optional(None, Some(Vec::new()))
        }

        fn start_with(failure: Failure) -> Self {
            Self::start_with_optional(Some(failure), Some(Vec::new()))
        }

        /// A desktop whose library holds `keys`, for the upload dedupe (SL-J11.6).
        fn start_holding(keys: Vec<u64>) -> Self {
            Self::start_with_optional(None, Some(keys))
        }

        /// A desktop older than the dedupe route: it refuses `library.keys`.
        fn start_without_keys() -> Self {
            Self::start_with_optional(None, None)
        }

        /// How many requests the failure mode treated this way.
        fn failed(&self) -> usize {
            self.failed.load(Ordering::SeqCst)
        }

        /// A desktop that takes `delay` to answer each upload, for a test that reads the
        /// report while one photograph is still on the wire.
        fn start_delayed(delay: std::time::Duration) -> Self {
            Self::start_with_optional_delay(None, Some(Vec::new()), Some(delay))
        }

        fn start_with_optional(failure: Option<Failure>, held: Option<Vec<u64>>) -> Self {
            Self::start_with_optional_delay(failure, held, None)
        }

        fn start_with_optional_delay(failure: Option<Failure>, held: Option<Vec<u64>>, delay: Option<std::time::Duration>) -> Self {
            let failed = Arc::new(std::sync::atomic::AtomicUsize::new(0));
            let worker_failed = failed.clone();
            let partials: Arc<Mutex<HashMap<String, Vec<u8>>>> = Arc::new(Mutex::new(HashMap::new()));
            let worker_partials = partials.clone();
            let held = Arc::new(Mutex::new(held));
            let worker_held = held.clone();
            let listener = TcpListener::bind("127.0.0.1:0").expect("the fake server binds");
            let addr = listener.local_addr().expect("local addr").to_string();
            let stop = Arc::new(AtomicBool::new(false));
            let worker_stop = stop.clone();
            std::thread::spawn(move || {
                listener.set_nonblocking(true).expect("nonblocking");
                while !worker_stop.load(Ordering::SeqCst) {
                    match listener.accept() {
                        Ok((mut stream, _)) => {
                            stream.set_nonblocking(false).expect("blocking");
                            if let Some(request) = read_request(&mut stream) {
                                match failure {
                                    Some(Failure::Drop { header, contains, times })
                                        if header_is(&request, header, contains)
                                            && (times == 0 || worker_failed.load(Ordering::SeqCst) < times) =>
                                    {
                                        worker_failed.fetch_add(1, Ordering::SeqCst);
                                        // No answer at all: the connection is closed here.
                                    }
                                    Some(Failure::Refuse {
                                        header,
                                        contains,
                                        status,
                                        message,
                                    }) if header_is(&request, header, contains) => {
                                        worker_failed.fetch_add(1, Ordering::SeqCst);
                                        let body = format!("{{\"ok\":false,\"error\":\"{message}\"}}");
                                        let response = format!("HTTP/1.1 {status} Refused\r\nContent-Length: {}\r\n\r\n{body}", body.len());
                                        let _ = stream.write_all(response.as_bytes());
                                    }
                                    _ => {
                                        let Ok(mut partials) = worker_partials.lock() else { return };
                                        let held = worker_held.lock().ok().and_then(|held| held.clone());
                                        let response = answer(&request, &mut partials, held.as_deref());
                                        if let Some(delay) = delay
                                            && request.line.contains("/upload")
                                        {
                                            std::thread::sleep(delay);
                                        }
                                        let _ = stream.write_all(response.as_bytes());
                                    }
                                }
                            }
                        }
                        Err(_) => std::thread::sleep(std::time::Duration::from_millis(2)),
                    }
                }
            });
            Self {
                addr,
                stop,
                failed,
                partials,
            }
        }

        fn addr(&self) -> String {
            self.addr.clone()
        }

        /// How many bytes the server holds across every transfer id it saw: a resumed transfer
        /// leaves one copy of its bytes, a repeated one leaves two.
        fn held_total(&self) -> usize {
            self.partials
                .lock()
                .map(|partials| partials.values().map(Vec::len).sum())
                .unwrap_or_default()
        }

        /// How many files this desktop was asked to upload at all.
        fn uploads(&self) -> usize {
            self.partials.lock().map(|partials| partials.len()).unwrap_or_default()
        }
    }

    impl Drop for FakeServer {
        fn drop(&mut self) {
            self.stop.store(true, Ordering::SeqCst);
        }
    }

    struct RawRequest {
        /// The request line, e.g. `POST /api HTTP/1.1`: the fake server routes on its path.
        line: String,
        headers: Vec<(String, String)>,
        body: Vec<u8>,
    }

    fn read_request(stream: &mut std::net::TcpStream) -> Option<RawRequest> {
        let mut raw = Vec::new();
        let mut byte = [0u8; 1];
        loop {
            match stream.read(&mut byte) {
                Ok(0) => return None,
                Ok(_) => {
                    raw.push(byte[0]);
                    if raw.ends_with(b"\r\n\r\n") {
                        break;
                    }
                }
                Err(_) => return None,
            }
        }
        let head = String::from_utf8_lossy(&raw).into_owned();
        let line = head.lines().next().unwrap_or_default().to_string();
        let mut length = 0usize;
        let mut headers = Vec::new();
        for line in head.lines().skip(1) {
            if let Some((name, value)) = line.split_once(':') {
                if name.trim().eq_ignore_ascii_case("Content-Length") {
                    length = value.trim().parse().unwrap_or(0);
                } else {
                    headers.push((name.trim().to_owned(), value.trim().to_owned()));
                }
            }
        }
        let mut body = vec![0u8; length];
        stream.read_exact(&mut body).ok()?;
        Some(RawRequest { line, headers, body })
    }

    /// Whether a request carries `header` with `contains` somewhere in its value.
    fn header_is(request: &RawRequest, header: &str, contains: &str) -> bool {
        request
            .headers
            .iter()
            .any(|(name, value)| name.eq_ignore_ascii_case(header) && value.contains(contains))
    }

    fn answer(request: &RawRequest, partials: &mut HashMap<String, Vec<u8>>, held: Option<&[u64]>) -> String {
        let path = request.line.split_whitespace().nth(1).unwrap_or_default();
        if path == "/health" {
            return http_answer(200, "{\"ok\":true}");
        }
        if path == "/api" {
            // The dedupe's question (SL-J11.6): the keys this fake library holds among the ones
            // asked for. Without the route, this is a desktop older than the check.
            let call: serde_json::Value = serde_json::from_slice(&request.body).unwrap_or_default();
            if call["method"] == "library.keys" {
                let Some(known) = held else {
                    return http_answer(404, "{\"ok\":false,\"error\":\"unknown command: library.keys\"}");
                };
                let asked: Vec<u64> = call["params"]["keys"]
                    .as_array()
                    .map(|rows| rows.iter().filter_map(serde_json::Value::as_u64).collect())
                    .unwrap_or_default();
                let mut answer: Vec<u64> = asked.into_iter().filter(|key| known.contains(key)).collect();
                answer.sort_unstable();
                answer.dedup();
                let held = serde_json::to_string(&answer).unwrap_or_else(|_| "[]".to_string());
                return http_answer(200, &format!("{{\"ok\":true,\"result\":{{\"held\":{held}}}}}"));
            }
            return http_answer(400, "{\"ok\":false,\"error\":\"the fake desktop knows only library.keys\"}");
        }
        let header = |name: &str| {
            request
                .headers
                .iter()
                .find(|(key, _)| key.eq_ignore_ascii_case(name))
                .map(|(_, value)| value.clone())
                .unwrap_or_default()
        };
        let id = header("X-Upload-Id");
        let file = partials.entry(id).or_default();
        // The real server's guard: a chunk that does not start where the file ends answers 409
        // with the count it holds, and the client continues from there. A retry after a lost
        // connection meets this and resumes instead of appending the bytes a second time.
        let start = header("Content-Range")
            .strip_prefix("bytes ")
            .and_then(|rest| rest.split_once('-'))
            .and_then(|(start, _)| start.parse::<u64>().ok());
        if let Some(start) = start
            && start != file.len() as u64
        {
            let body = format!(
                "{{\"ok\":false,\"error\":\"the chunk does not start where the file ends\",\"received\":{}}}",
                file.len()
            );
            return format!("HTTP/1.1 409 Conflict\r\nContent-Length: {}\r\n\r\n{body}", body.len());
        }
        file.extend_from_slice(&request.body);
        let received = file.len();
        // The completing chunk (the one carrying the digest) earns the ack; every chunk before it
        // earns the received count. Both name their own body's length, the way a real server does.
        let body = if request.headers.iter().any(|(key, _)| key.eq_ignore_ascii_case("X-Content-Sha256")) {
            let digest = header("X-Content-Sha256");
            format!("{{\"ok\":true,\"received\":{received},\"saved\":\"kept.jpg\",\"sha256\":\"{digest}\"}}")
        } else {
            format!("{{\"ok\":true,\"received\":{received}}}")
        };
        http_answer(200, &body)
    }

    /// One HTTP answer with its own length, the way the real server writes it.
    fn http_answer(status: u16, body: &str) -> String {
        format!("HTTP/1.1 {status} OK\r\nContent-Length: {}\r\n\r\n{body}", body.len())
    }

    fn item(id: u64, name: &str, path: &std::path::Path, remove: bool) -> SendItem {
        SendItem {
            id,
            name: name.to_owned(),
            path: path.to_path_buf(),
            key: 0,
            remove_after_upload: remove,
        }
    }

    /// The same item with the phone's content key for the file (SL-J11.6).
    fn keyed(id: u64, key: u64, name: &str, path: &std::path::Path, remove: bool) -> SendItem {
        SendItem {
            key,
            ..item(id, name, path, remove)
        }
    }

    fn wait_done(queue: &mut SendQueue) -> SendOutcome {
        for _ in 0..4000 {
            if let Some(outcome) = queue.take_outcome() {
                return outcome;
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        panic!("the run finished");
    }

    #[test]
    fn a_run_sends_every_item_and_applies_the_ack_both_ways() {
        let server = FakeServer::start();
        let dir = std::env::temp_dir().join("sortlens-send-ok");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("writable dir");
        let a = dir.join("a.jpg");
        let b = dir.join("b.jpg");
        std::fs::write(&a, vec![1, 2, 3, 4]).expect("writable");
        std::fs::write(&b, vec![5, 6]).expect("writable");
        let mut queue = SendQueue::spawn(
            server.addr(),
            "tok-1",
            vec![item(1, "a.jpg", &a, false), item(2, "b.jpg", &b, true)],
        );
        let outcome = wait_done(&mut queue);
        assert_eq!(outcome.sent, 2);
        assert_eq!(outcome.kept, 1, "the toggle rides on the item, both ways");
        assert_eq!(outcome.removed, 1);
        assert_eq!(
            outcome.to_remove,
            vec![2],
            "the remove decision names the device's own id, so the caller can carry it out"
        );
        assert!(outcome.failed.is_empty());
        assert!(!outcome.cancelled);
        assert_eq!(outcome.error, None);
        let report = queue.report();
        assert_eq!(report.total, 2);
        assert!(!report.running, "a finished run does not claim to be running");
    }

    /// The dedupe (SL-J11.6): a photograph whose content key the desktop's library already holds
    /// is not uploaded again, and — whatever the keep-or-remove toggle said — it is never named
    /// for removal, because nothing moved. The rest of the selection still lands.
    #[test]
    fn a_photograph_the_desktop_already_holds_is_not_sent_again() {
        let server = FakeServer::start_holding(vec![0x5eed]);
        let dir = std::env::temp_dir().join("sortlens-send-dedupe");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("writable dir");
        let a = dir.join("a.jpg");
        let b = dir.join("b.jpg");
        std::fs::write(&a, vec![1, 2, 3, 4]).expect("writable");
        std::fs::write(&b, vec![5, 6]).expect("writable");
        let mut queue = SendQueue::spawn(
            server.addr(),
            "tok-1",
            vec![keyed(1, 0x5eed, "a.jpg", &a, true), keyed(2, 0xbeef, "b.jpg", &b, false)],
        );
        let outcome = wait_done(&mut queue);
        assert_eq!(outcome.skipped, 1, "the held photograph is counted as skipped");
        assert_eq!(
            outcome.on_server,
            vec![0x5eed, 0xbeef],
            "the run remembers both the file the computer already had and the one it just verified"
        );
        assert_eq!(outcome.sent, 1, "and the rest of the selection still lands");
        assert_eq!(outcome.kept, 1);
        assert_eq!(outcome.removed, 0);
        assert!(
            outcome.to_remove.is_empty(),
            "a skipped photograph is never removed, even with the toggle on: nothing moved"
        );
        assert!(outcome.failed.is_empty());
        assert_eq!(server.uploads(), 1, "the held file never reached /upload");
        assert_eq!(server.held_total(), 2, "only the file the desktop lacked was transferred");
        assert_eq!(queue.report().done, 2, "a skipped item is finished, so progress reaches the total");
    }

    /// A desktop older than the dedupe route still receives every file: the check is a courtesy,
    /// never a gate that loses a send.
    #[test]
    fn a_desktop_without_the_dedupe_route_still_receives_every_file() {
        let server = FakeServer::start_without_keys();
        let dir = std::env::temp_dir().join("sortlens-send-old-desktop");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("writable dir");
        let a = dir.join("a.jpg");
        let b = dir.join("b.jpg");
        std::fs::write(&a, vec![1, 2, 3, 4]).expect("writable");
        std::fs::write(&b, vec![5, 6]).expect("writable");
        let mut queue = SendQueue::spawn(
            server.addr(),
            "tok-1",
            vec![keyed(1, 0x5eed, "a.jpg", &a, false), keyed(2, 0xbeef, "b.jpg", &b, false)],
        );
        let outcome = wait_done(&mut queue);
        assert_eq!(outcome.skipped, 0, "a refused check skips nothing");
        assert_eq!(outcome.sent, 2, "every selected file is sent");
        assert_eq!(outcome.on_server, vec![0x5eed, 0xbeef], "the files that landed are on the computer");
        assert_eq!(server.uploads(), 2);
        assert!(outcome.failed.is_empty());
        assert_eq!(outcome.error, None);
    }

    #[test]
    fn a_file_that_cannot_be_read_is_one_failure_and_the_rest_still_land() {
        let server = FakeServer::start();
        let dir = std::env::temp_dir().join("sortlens-send-missing");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("writable dir");
        let good = dir.join("good.jpg");
        std::fs::write(&good, vec![7, 8]).expect("writable");
        let gone = dir.join("gone.jpg");
        let mut queue = SendQueue::spawn(
            server.addr(),
            "tok-1",
            vec![item(1, "gone.jpg", &gone, false), item(2, "good.jpg", &good, false)],
        );
        let outcome = wait_done(&mut queue);
        assert_eq!(outcome.sent, 1, "one missing file does not lose the run");
        assert_eq!(outcome.failed.len(), 1);
        assert_eq!(outcome.failed[0].0, 1, "the failure names the device's own id");
        assert!(outcome.failed[0].1.contains("could not be read"));
        assert_eq!(outcome.error, None);
        assert!(outcome.to_remove.is_empty(), "nothing landed, so nothing is to be removed");
    }

    #[test]
    fn an_unreachable_desktop_ends_the_run_with_one_reason() {
        // Port 1 on loopback is refused; nothing else may be listening there.
        let dir = std::env::temp_dir().join("sortlens-send-dead");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("writable dir");
        let a = dir.join("a.jpg");
        std::fs::write(&a, vec![1]).expect("writable");
        let mut queue = SendQueue::spawn("127.0.0.1:1", "tok-1", vec![item(1, "a.jpg", &a, false)]);
        let outcome = wait_done(&mut queue);
        assert_eq!(outcome.sent, 0);
        assert!(outcome.error.as_deref().unwrap_or("").contains("could not reach"), "{outcome:?}");
    }

    /// The failure that ends the run when the retries are spent: the desktop stops answering
    /// for good, so the run names one reason and stops instead of failing every item in turn.
    #[test]
    fn a_desktop_that_never_comes_back_ends_the_run_with_one_reason() {
        let server = FakeServer::start_with(Failure::Drop {
            header: "X-Filename",
            contains: "second",
            times: 0,
        });
        let dir = std::env::temp_dir().join("sortlens-send-dead-link");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("writable dir");
        let first = dir.join("first.jpg");
        let second = dir.join("second.jpg");
        let third = dir.join("third.jpg");
        for path in [&first, &second, &third] {
            std::fs::write(path, vec![9; 4]).expect("writable");
        }
        let mut queue = SendQueue::spawn_reconnecting(
            server.addr(),
            "tok-1",
            None,
            Reconnect {
                attempts: 2,
                delay_ms: 20,
                cap_ms: 40,
            },
            vec![
                item(1, "first.jpg", &first, true),
                item(2, "second.jpg", &second, true),
                item(3, "third.jpg", &third, true),
            ],
        );
        let outcome = wait_done(&mut queue);
        assert_eq!(outcome.sent, 1, "the first photograph landed before the link died");
        assert_eq!(outcome.to_remove, vec![1], "only what the server acked is to be removed");
        assert_eq!(
            outcome.failed.len(),
            1,
            "the run stops after the item it could not reach: {outcome:?}"
        );
        assert_eq!(outcome.failed[0].0, 2);
        assert!(outcome.error.as_deref().unwrap_or("").contains("could not reach"), "{outcome:?}");
        assert_eq!(server.failed(), 3, "the first try plus two retries, and nothing after them");
    }

    #[test]
    fn a_cancelled_run_stops_between_items_and_names_itself() {
        let server = FakeServer::start();
        let dir = std::env::temp_dir().join("sortlens-send-cancel");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("writable dir");
        let a = dir.join("a.jpg");
        let b = dir.join("b.jpg");
        std::fs::write(&a, vec![1]).expect("writable");
        std::fs::write(&b, vec![2]).expect("writable");
        let mut queue = SendQueue::spawn(
            server.addr(),
            "tok-1",
            vec![item(1, "a.jpg", &a, false), item(2, "b.jpg", &b, false)],
        );
        queue.cancel();
        let outcome = wait_done(&mut queue);
        assert!(outcome.cancelled, "the person's cancel is the run's own verdict");
        assert_eq!(outcome.sent, 0, "cancel lands before the first item when asked early");
        assert!(outcome.to_remove.is_empty());
        assert!(outcome.error.is_none());
    }

    /// A desktop that stops answering after the first photograph: the run says what it is
    /// doing (the attempt it is waiting on), then finishes the queue instead of ending at the
    /// first refused connection. The fake drops every request whose file name holds `b-x`, so
    /// the photograph named `b-x.jpg` is the one the link drops on.
    #[test]
    fn a_desktop_that_stops_answering_is_waited_for_and_the_run_finishes() {
        let server = FakeServer::start_with(Failure::Drop {
            header: "X-Filename",
            contains: "b-x",
            times: 1,
        });
        let dir = std::env::temp_dir().join("sortlens-send-reconnect");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("writable dir");
        let a = dir.join("a.jpg");
        let b = dir.join("b-x.jpg");
        let c = dir.join("c.jpg");
        // The dropped photograph is larger than one chunk, so its first chunk is a ranged request
        // the server records: the retry must continue past those bytes, not append them again.
        const LARGE: usize = 600 * 1024;
        std::fs::write(&a, vec![1u8; 8]).expect("writable");
        std::fs::write(&b, vec![2u8; LARGE]).expect("writable");
        std::fs::write(&c, vec![3u8; 8]).expect("writable");
        let items = vec![
            item(1, "a.jpg", &a, false),
            item(2, "b-x.jpg", &b, false),
            item(3, "c.jpg", &c, false),
        ];
        let mut queue = SendQueue::spawn_reconnecting(
            server.addr(),
            "tok-1",
            None,
            Reconnect {
                attempts: 3,
                delay_ms: 30,
                cap_ms: 60,
            },
            items,
        );
        // The wait is published while it lasts: 1 is the first try, so the first retry is 2 of 4.
        let mut seen = None;
        for _ in 0..4000 {
            if let Some(waiting) = queue.report().waiting {
                seen = Some(waiting);
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        assert_eq!(
            seen,
            Some(Attempt { next: 2, total: 4 }),
            "the run says which attempt it is waiting for"
        );
        let outcome = wait_done(&mut queue);
        assert_eq!(
            outcome.sent, 3,
            "the photograph the link dropped on lands after the wait: {outcome:?}"
        );
        assert!(outcome.failed.is_empty(), "{outcome:?}");
        assert_eq!(outcome.error, None, "one dropped connection is not a dead link");
        assert_eq!(queue.report().waiting, None, "a finished run is not waiting");
        assert_eq!(
            server.held_total(),
            8 + LARGE + 8,
            "the retry resumed from the desktop's received count instead of sending those bytes twice"
        );
    }

    /// Per-item progress (SL-J11.6): the report names how much of the photograph in flight the
    /// desktop has acknowledged, so the section can show that one file's bytes instead of only
    /// its place in the queue.
    #[test]
    fn the_report_names_the_photograph_s_bytes_while_they_land() {
        let server = FakeServer::start_delayed(std::time::Duration::from_millis(60));
        let dir = std::env::temp_dir().join("sortlens-send-bytes");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("writable dir");
        let big = dir.join("big.jpg");
        // One byte past the default chunk, so the transfer has a ranged first chunk to report.
        const SIZE: usize = 600 * 1024;
        std::fs::write(&big, vec![7u8; SIZE]).expect("writable");
        let mut queue = SendQueue::spawn(server.addr(), "tok-1", vec![item(1, "big.jpg", &big, false)]);
        let mut seen = None;
        for _ in 0..4000 {
            let report = queue.report();
            if report.sent > 0 && report.sent < report.size {
                seen = Some(report);
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        let seen = seen.expect("the report names the bytes the desktop has so far");
        assert_eq!(seen.size, SIZE as u64, "the item's whole size is the denominator");
        assert_eq!(seen.sent, 512 * 1024, "the first chunk the desktop acknowledged");
        assert_eq!(seen.current.as_deref(), Some("big.jpg"));
        let outcome = wait_done(&mut queue);
        assert_eq!(outcome.sent, 1);
        let report = queue.report();
        assert_eq!((report.sent, report.size), (0, 0), "a finished run carries no item bytes");
    }

    /// A refusal the server meant — a bad name, a digest the bytes do not match — is not a
    /// dropped connection, so it is not waited on: the item fails once and the run moves on.
    #[test]
    fn a_refusal_the_server_meant_is_not_retried() {
        let server = FakeServer::start_with(Failure::Refuse {
            header: "X-Filename",
            contains: "b-x",
            status: 422,
            message: "the digest does not match the bytes that arrived",
        });
        let dir = std::env::temp_dir().join("sortlens-send-refused");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("writable dir");
        let a = dir.join("a.jpg");
        let b = dir.join("b-x.jpg");
        std::fs::write(&a, vec![1; 8]).expect("writable");
        std::fs::write(&b, vec![2; 8]).expect("writable");
        let mut queue = SendQueue::spawn_reconnecting(
            server.addr(),
            "tok-1",
            None,
            Reconnect {
                attempts: 3,
                delay_ms: 30,
                cap_ms: 60,
            },
            vec![item(1, "b-x.jpg", &b, false), item(2, "a.jpg", &a, false)],
        );
        let outcome = wait_done(&mut queue);
        assert_eq!(outcome.sent, 1, "the refusal is one failure, not the whole run: {outcome:?}");
        assert_eq!(outcome.failed.len(), 1);
        assert_eq!(outcome.failed[0].0, 1, "the refusal names the item it refused");
        assert!(
            outcome.error.is_none(),
            "a refusal the server meant is not a dead link: {outcome:?}"
        );
        assert_eq!(queue.report().waiting, None, "a refusal is never waited on");
    }

    /// The policy's waits are short, doubling, and never past their cap: what a frame promises
    /// when it says a run is waiting rather than dead.
    #[test]
    fn a_reconnect_policy_backs_off_and_stops_at_its_cap() {
        let policy = Reconnect {
            attempts: 5,
            delay_ms: 100,
            cap_ms: 500,
        };
        let waits: Vec<u128> = (0..6).map(|retry| policy.wait(retry).as_millis()).collect();
        assert_eq!(waits, vec![100, 200, 400, 500, 500, 500]);
        assert_eq!(policy.total(), 6, "the first try plus five retries");
        assert_eq!(Reconnect::default().total(), 5, "the default waits four times after the first try");
        let none = Reconnect {
            attempts: 0,
            delay_ms: 100,
            cap_ms: 500,
        };
        assert_eq!(none.total(), 1, "no retries means the first refusal ends the item");
    }

    #[test]
    fn progress_counts_items_as_they_finish() {
        let server = FakeServer::start();
        let dir = std::env::temp_dir().join("sortlens-send-progress");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("writable dir");
        let paths: Vec<_> = (0..3)
            .map(|n| {
                let path = dir.join(format!("p{n}.jpg"));
                std::fs::write(&path, vec![n as u8]).expect("writable");
                path
            })
            .collect();
        let items: Vec<SendItem> = paths
            .iter()
            .enumerate()
            .map(|(n, path)| item(n as u64, &format!("p{n}.jpg"), path, false))
            .collect();
        let mut queue = SendQueue::spawn(server.addr(), "tok-1", items);
        // The queue starts at zero and climbs to the whole run; never past it.
        let first = queue.report();
        assert!(first.total == 3, "the run's total is the queue's own count");
        let outcome = wait_done(&mut queue);
        assert_eq!(outcome.sent, 3);
        assert_eq!(queue.report().done, 3);
    }
}
