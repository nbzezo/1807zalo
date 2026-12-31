//! Scheduled backup (`auto_backup`) and the Google Drive client (`drive_backup`). Temporary folders
//! and a fake Google on localhost only.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{json, Value};
use zalo_rust::auto_backup::{
    continue_on_drive, list_folder, load, percent_progress, progress_fraction, remove, update, AutoBackup,
    BackupSource, Destination, Period, Run, KEEP,
};
use zalo_rust::drive_backup::{connect, Credentials, Drive, Endpoints, Grant, RECONNECT};
use zalo_rust::local_backup::{restore, AccountPaths, BackupSummary};
use zalo_rust::store::MessageStore;
use zeroize::Zeroizing;

#[path = "support/drive_files.rs"]
mod drive_files;
#[path = "support/google_copies.rs"]
mod google_copies;

const UIN: &str = "100200300";
const PASSWORD: &str = "mật khẩu đủ dài";
const REFRESH: &str = "refresh-secret";
const SCOPE: &str = "https://www.googleapis.com/auth/drive.file";

#[derive(Clone)]
struct StoredFile {
    id: String,
    meta: Value,
    data: Vec<u8>,
}

#[derive(Default)]
struct Google {
    files: Vec<StoredFile>,
    uploads: HashMap<String, (Value, Vec<u8>)>,
    next: usize,
    challenge: String,
    scope: String,
    /// Keep half of the next chunk, then answer 503.
    interrupt: bool,
    revoked: bool,
    quota_full: bool,
    corrupt: bool,
    /// Where a document that the user opens is shown; `{id}` stands for the file.
    link: String,
}

struct FakeGoogle {
    base: String,
    state: Arc<Mutex<Google>>,
}

struct Request {
    method: String,
    url: reqwest::Url,
    headers: HashMap<String, String>,
    body: Vec<u8>,
}

fn read_request(stream: &TcpStream) -> Option<Request> {
    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    reader.read_line(&mut line).ok()?;
    let mut parts = line.split(' ');
    let method = parts.next()?.to_owned();
    let url = reqwest::Url::parse("http://fake").unwrap().join(parts.next()?).ok()?;
    let mut headers = HashMap::new();
    loop {
        let mut line = String::new();
        reader.read_line(&mut line).ok()?;
        let Some((name, value)) = line.trim().split_once(':') else { break };
        headers.insert(name.to_ascii_lowercase(), value.trim().to_owned());
    }
    let length = headers.get("content-length").and_then(|v| v.parse().ok()).unwrap_or(0);
    let mut body = vec![0; length];
    reader.read_exact(&mut body).ok()?;
    Some(Request { method, url, headers, body })
}

fn form(body: &[u8]) -> HashMap<String, String> {
    let mut url = reqwest::Url::parse("http://fake").unwrap();
    url.set_query(std::str::from_utf8(body).ok());
    url.query_pairs().into_owned().collect()
}

type Reply = (u16, Vec<(&'static str, String)>, Vec<u8>);

fn json_reply(status: u16, value: &Value) -> Reply {
    (status, vec![("Content-Type", "application/json".into())], value.to_string().into_bytes())
}

fn matches(file: &StoredFile, query: &str) -> bool {
    // Every `key='k' and value='v'` pair of the query must be on the file.
    query.split("key='").skip(1).all(|part| {
        let key = part.split('\'').next().unwrap();
        let value = part.split("value='").nth(1).unwrap().split('\'').next().unwrap();
        file.meta["appProperties"][key] == value
    })
}

fn answer(state: &Mutex<Google>, base: &str, request: &Request) -> Reply {
    let mut google = state.lock().unwrap();
    let path = request.url.path().to_owned();
    if path == "/token" {
        let form = form(&request.body);
        assert_eq!(form["client_secret"], "client-secret");
        if form["grant_type"] == "authorization_code" {
            use base64::Engine;
            use sha2::Digest;
            let hash = sha2::Sha256::digest(form["code_verifier"].as_bytes());
            let challenge = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(hash);
            assert_eq!(challenge, google.challenge);
            assert_eq!(form["code"], "the-code");
            return json_reply(
                200,
                &json!({"access_token": "access", "refresh_token": REFRESH, "scope": google.scope}),
            );
        }
        if google.revoked || form["refresh_token"] != REFRESH {
            return json_reply(400, &json!({"error": "invalid_grant"}));
        }
        return json_reply(200, &json!({"access_token": "access"}));
    }
    if path == "/revoke" {
        google.revoked = true;
        return json_reply(200, &json!({}));
    }
    if let Some(id) = path.strip_prefix("/session/") {
        return put_chunk(&mut google, id, request);
    }
    assert_eq!(request.headers["authorization"], "Bearer access");
    match (request.method.as_str(), path.as_str()) {
        ("GET", "/drive/about") if request.url.query().unwrap().contains("storageQuota") => {
            json_reply(200, &json!({"storageQuota": {"limit": "15000", "usage": "9800"}}))
        }
        ("GET", "/drive/about") => json_reply(200, &json!({"user": {"emailAddress": "an@example.com"}})),
        ("GET", "/drive/files") => {
            let query = request.url.query_pairs().find(|(k, _)| k == "q").unwrap().1.into_owned();
            let files: Vec<Value> = google
                .files
                .iter()
                .rev()
                .filter(|file| matches(file, &query))
                .map(|file| {
                    json!({
                        "id": file.id,
                        "name": file.meta["name"],
                        "size": file.data.len().to_string(),
                        "createdTime": "2026-01-02T03:04:05.000Z",
                    })
                })
                .collect();
            json_reply(200, &json!({ "files": files }))
        }
        ("POST", "/drive/files") => {
            google.next += 1;
            let id = format!("f{}", google.next);
            let meta = serde_json::from_slice(&request.body).unwrap();
            google.files.push(StoredFile { id: id.clone(), meta, data: Vec::new() });
            json_reply(200, &json!({ "id": id }))
        }
        ("POST", "/upload/files") => {
            if google.quota_full {
                let error = json!({"error": {"errors": [{"reason": "storageQuotaExceeded"}]}});
                return json_reply(403, &error);
            }
            google.next += 1;
            let id = format!("f{}", google.next);
            let meta = serde_json::from_slice(&request.body).unwrap();
            google.uploads.insert(id.clone(), (meta, Vec::new()));
            (200, vec![("Location", format!("{base}/session/{id}"))], Vec::new())
        }
        ("GET", path) => {
            let id = path.rsplit('/').next().unwrap();
            match google.files.iter().find(|f| f.id == id) {
                Some(file) if request.url.query().is_some_and(|q| q.contains("fields=")) => {
                    let trashed = file.meta["trashed"] == true;
                    json_reply(200, &json!({"size": file.data.len().to_string(), "trashed": trashed}))
                }
                Some(file) => (200, Vec::new(), file.data.clone()),
                None => json_reply(404, &json!({"error": {"errors": [{"reason": "notFound"}]}})),
            }
        }
        ("PATCH", path) => {
            let id = path.rsplit('/').next().unwrap();
            let Some(file) = google.files.iter_mut().find(|f| f.id == id) else {
                return json_reply(404, &json!({"error": {"errors": [{"reason": "notFound"}]}}));
            };
            let change: Value = serde_json::from_slice(&request.body).unwrap();
            assert_eq!(change, json!({"trashed": true}), "nothing else is ever changed");
            file.meta["trashed"] = true.into();
            json_reply(200, &json!({ "id": id }))
        }
        ("DELETE", path) => {
            let id = path.rsplit('/').next().unwrap().to_owned();
            google.files.retain(|f| f.id != id);
            (204, Vec::new(), Vec::new())
        }
        other => panic!("unexpected request {other:?}"),
    }
}

fn put_chunk(google: &mut Google, id: &str, request: &Request) -> Reply {
    let range = &request.headers["content-range"];
    let total: usize = range.rsplit('/').next().unwrap().parse().unwrap();
    let interrupt = !request.body.is_empty() && std::mem::take(&mut google.interrupt);
    let (meta, mut data) = google.uploads.remove(id).unwrap();
    if !request.body.is_empty() {
        let start: usize = range["bytes ".len()..].split('-').next().unwrap().parse().unwrap();
        assert_eq!(start, data.len(), "the upload must continue where it stopped");
        let keep = if interrupt { request.body.len() / 2 } else { request.body.len() };
        data.extend_from_slice(&request.body[..keep]);
    }
    if data.len() == total {
        let size = if google.corrupt { total + 1 } else { total };
        let mut made = json!({"id": id, "size": size.to_string()});
        if meta["appProperties"]["shown1807"].is_string() {
            made["webViewLink"] = google.link.replace("{id}", id).into();
        }
        google.files.push(StoredFile { id: id.into(), meta, data });
        return json_reply(200, &made);
    }
    let mut headers = Vec::new();
    if !data.is_empty() {
        headers.push(("Range", format!("bytes=0-{}", data.len() - 1)));
    }
    google.uploads.insert(id.into(), (meta, data));
    (if interrupt { 503 } else { 308 }, headers, Vec::new())
}

impl FakeGoogle {
    fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let state = Arc::new(Mutex::new(Google { scope: SCOPE.into(), link: google_copies::LINK.into(), ..Default::default() }));
        let (served, address) = (state.clone(), base.clone());
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let mut stream = stream.unwrap();
                let Some(request) = read_request(&stream) else { continue };
                let (status, headers, body) = answer(&served, &address, &request);
                let mut head = format!("HTTP/1.1 {status} X\r\nConnection: close\r\n");
                if status != 204 {
                    head.push_str(&format!("Content-Length: {}\r\n", body.len()));
                }
                for (name, value) in headers {
                    head.push_str(&format!("{name}: {value}\r\n"));
                }
                head.push_str("\r\n");
                let _ = stream.write_all(head.as_bytes());
                let _ = stream.write_all(&body);
            }
        });
        Self { base, state }
    }

    fn endpoints(&self) -> Endpoints {
        Endpoints {
            authorize: format!("{}/authorize", self.base),
            token: format!("{}/token", self.base),
            revoke: format!("{}/revoke", self.base),
            api: format!("{}/drive", self.base),
            upload: format!("{}/upload", self.base),
            retry_delay: Duration::from_millis(1),
        }
    }

    fn drive(&self, refresh: &str) -> Drive {
        Drive::new(client(), credentials(), self.endpoints(), Zeroizing::new(refresh.into()))
    }

    fn backups(&self) -> Vec<StoredFile> {
        let google = self.state.lock().unwrap();
        google.files.iter().filter(|f| f.meta["mimeType"].is_null()).cloned().collect()
    }
}

fn client() -> reqwest::Client {
    reqwest::Client::builder().no_proxy().build().unwrap()
}

fn credentials() -> Credentials {
    Credentials { client_id: "client-id".into(), client_secret: "client-secret".into() }
}

fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_multi_thread().worker_threads(1).enable_all().build().unwrap()
}

struct Machine {
    root: tempfile::TempDir,
}

impl Machine {
    fn new() -> Self {
        let root = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(root.path().join("accounts").join(UIN)).unwrap();
        std::fs::create_dir_all(root.path().join("backups")).unwrap();
        let machine = Self { root };
        let db = machine.accounts().join(format!("{UIN}_history.db"));
        drop(MessageStore::open(db.to_str().unwrap()).unwrap());
        machine
    }

    fn accounts(&self) -> PathBuf {
        self.root.path().join("accounts")
    }

    fn backups(&self) -> PathBuf {
        self.root.path().join("backups")
    }

    fn paths(&self) -> AccountPaths {
        AccountPaths { accounts_root: self.accounts(), media_dir: self.root.path().join("media") }
    }

    fn enable(&self, destination: Destination) -> AutoBackup {
        update(&self.accounts(), UIN, |c| {
            c.enabled = true;
            c.password = Zeroizing::new(PASSWORD.into());
            c.destination = destination;
            c.folder = Some(self.backups());
            c.drive = Some(Grant {
                refresh_token: Zeroizing::new(REFRESH.into()),
                email: "an@example.com".into(),
            });
        })
        .unwrap()
    }

    fn run(&self, google: Option<&FakeGoogle>, cancelled: bool) -> anyhow::Result<BackupSummary> {
        let runtime = runtime();
        Run {
            paths: &self.paths(),
            uin: UIN,
            iterations: 10_000,
            runtime: runtime.handle(),
            cancelled: &AtomicBool::new(cancelled),
            progress: &|_| {},
        }
        .start(|grant| Ok(google.unwrap().drive(&grant.refresh_token)))
    }

    fn config(&self) -> AutoBackup {
        load(&self.accounts(), UIN).unwrap()
    }

    fn names(&self) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(self.backups())
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }
}

#[test]
fn is_due_once_a_day_and_an_hour_after_a_failure() {
    let day = 24 * 60 * 60;
    let now = 1_800_000_000;
    let config = |enabled, last_success, last_attempt| AutoBackup {
        enabled,
        last_success,
        last_attempt,
        ..Default::default()
    };
    assert!(config(true, 0, 0).is_due(now));
    assert!(!config(false, 0, 0).is_due(now));
    assert!(!config(true, now - day + 1, now - day + 1).is_due(now));
    assert!(config(true, now - day, now - day).is_due(now));
    assert!(!config(true, now - 2 * day, now - 60).is_due(now));
    assert!(config(true, now - 2 * day, now - 3600).is_due(now));
    // A clock that was ahead must not stop backups for good.
    assert!(config(true, now + 400 * day, now + 400 * day).is_due(now));
}

#[test]
fn the_chosen_period_decides_when_a_run_is_due() {
    let day = 24 * 3600;
    let now = 1_800_000_000;
    let due = |period, age: i64| {
        AutoBackup {
            enabled: true,
            period,
            last_success: now - age,
            last_attempt: now - age,
            ..Default::default()
        }
        .is_due(now)
    };
    for (period, days) in [(Period::Daily, 1), (Period::Weekly, 7), (Period::Monthly, 30)] {
        assert!(!due(period, days * day - 1), "{period:?}");
        assert!(due(period, days * day), "{period:?}");
    }
    assert!(!due(Period::Manual, 400 * day));
}

#[test]
fn settings_saved_before_periods_stay_daily() {
    let mut old = serde_json::to_value(AutoBackup { enabled: true, ..Default::default() }).unwrap();
    assert!(old.as_object_mut().unwrap().remove("period").is_some());
    let config: AutoBackup = serde_json::from_value(old).unwrap();
    assert!(config.enabled);
    assert_eq!(config.period, Period::Daily);
}

#[test]
fn folder_list_shows_only_this_installation_newest_first() {
    let dir = tempfile::tempdir().unwrap();
    let write = |name: &str, age: u64| {
        let file = std::fs::File::create(dir.path().join(name)).unwrap();
        file.set_modified(std::time::SystemTime::now() - Duration::from_secs(age)).unwrap();
    };
    write("1807zalo-auto-dev1-a.1807backup", 500);
    write("1807zalo-auto-dev1-b.1807backup", 100);
    write("1807zalo-auto-dev2-c.1807backup", 50);
    write("1807zalo-auto-dev1-d.tmp", 10);
    let found = list_folder(dir.path(), "dev1").unwrap();
    let names: Vec<_> = found
        .iter()
        .map(|copy| match &copy.source {
            BackupSource::File(path) => path.file_name().unwrap().to_str().unwrap(),
            BackupSource::Drive(id) => panic!("{id}"),
        })
        .collect();
    assert_eq!(names, ["1807zalo-auto-dev1-b.1807backup", "1807zalo-auto-dev1-a.1807backup"]);
    assert!(list_folder(&dir.path().join("không có"), "dev1").is_err());
}

#[test]
fn progress_lines_give_their_fraction() {
    let lines = Mutex::new(Vec::new());
    let show = |line: &str| lines.lock().unwrap().push(line.to_owned());
    percent_progress("Đang tải lên…", &show)(1, 2);
    let line = lines.lock().unwrap().last().unwrap().clone();
    assert_eq!(progress_fraction(&line), Some(0.5), "{line}");
    assert_eq!(progress_fraction("Đang chuẩn bị…"), None);
}

#[test]
fn settings_are_sealed_and_removable() {
    let machine = Machine::new();
    assert!(!machine.config().enabled);
    let saved = machine.enable(Destination::Drive);
    let raw = std::fs::read_to_string(machine.accounts().join(UIN).join("auto_backup.json")).unwrap();
    for secret in [PASSWORD, REFRESH, "an@example.com"] {
        assert!(!raw.contains(secret));
    }
    let config = machine.config();
    assert_eq!(*config.password, PASSWORD);
    assert_eq!(config.device, saved.device);
    assert_eq!(config.view().drive_email.as_deref(), Some("an@example.com"));

    let off = update(&machine.accounts(), UIN, |c| c.forget_drive()).unwrap();
    assert!(!off.enabled && off.drive.is_none() && off.password.is_empty());
    remove(&machine.accounts(), UIN).unwrap();
    assert!(machine.config().device.is_empty());
}

#[test]
fn a_restore_from_drive_goes_on_backing_up_there() {
    let machine = Machine::new();
    let root = machine.accounts();
    continue_on_drive(&root, UIN, Zeroizing::new("mật khẩu khác".into())).unwrap();
    assert!(!machine.config().enabled, "no Drive, no backup");
    machine.enable(Destination::Drive);
    update(&root, UIN, AutoBackup::disable).unwrap();
    continue_on_drive(&root, UIN, Zeroizing::new("mật khẩu khác".into())).unwrap();
    let on = machine.config();
    assert!(on.enabled && on.destination == Destination::Drive && on.period == Period::Daily);
    assert_eq!(*on.password, "mật khẩu khác");
    continue_on_drive(&root, UIN, Zeroizing::new("mật khẩu thứ ba".into())).unwrap();
    assert_eq!(*machine.config().password, "mật khẩu khác", "a running backup keeps its password");
}

#[test]
fn damaged_settings_are_reported_and_kept() {
    let machine = Machine::new();
    let file = machine.accounts().join(UIN).join("auto_backup.json");
    std::fs::write(&file, "broken").unwrap();
    assert!(load(&machine.accounts(), UIN).is_err());
    assert!(update(&machine.accounts(), UIN, |c| c.enabled = true).is_err());
    assert_eq!(std::fs::read_to_string(file).unwrap(), "broken");
}

#[test]
fn folder_backup_keeps_the_newest_of_this_installation() {
    let machine = Machine::new();
    let device = machine.enable(Destination::Folder).device;
    let old: Vec<String> =
        (1..=6).map(|n| format!("1807zalo-auto-{device}-2020010{n}-000000.1807backup")).collect();
    let foreign = [
        "1807zalo-20200101-0000.1807backup".to_owned(),
        "1807zalo-auto-ffffffffffffffff-20200101-000000.1807backup".to_owned(),
        "ảnh cưới.jpg".to_owned(),
    ];
    for name in old.iter().chain(&foreign) {
        std::fs::write(machine.backups().join(name), "x").unwrap();
    }
    std::fs::write(machine.backups().join(format!("{}.part", old[5])), "x").unwrap();

    let done = machine.run(None, false).unwrap();

    let names = machine.names();
    assert!(foreign.iter().all(|name| names.contains(name)));
    assert!(names.contains(&done.path.file_name().unwrap().to_str().unwrap().to_owned()));
    assert_eq!(names.len(), foreign.len() + KEEP);
    assert!(!names.contains(&old[0]) && !names.contains(&old[1]) && names.contains(&old[2]));
    let config = machine.config();
    assert!(config.last_success > 0 && config.last_error.is_empty());

    let quiet = |_: &str| {};
    restore(&Machine::new().paths(), UIN, &done.path, PASSWORD, &AtomicBool::new(false), &quiet).unwrap();
}

#[test]
fn missing_folder_is_recorded_but_a_stop_is_not() {
    let machine = Machine::new();
    machine.enable(Destination::Folder);
    assert!(machine.run(None, true).is_err());
    assert!(machine.config().last_error.is_empty());
    std::fs::remove_dir(machine.backups()).unwrap();
    assert!(machine.run(None, false).is_err());
    let config = machine.config();
    assert!(config.last_error.contains("Không thấy thư mục sao lưu"));
    assert_eq!(config.last_success, 0);
}

#[test]
fn drive_backup_survives_an_interruption_and_restores_elsewhere() {
    let google = FakeGoogle::start();
    let machine = Machine::new();
    // Large enough for several upload chunks after compression.
    let mut noise = vec![0u8; 9 * 1024 * 1024];
    getrandom::fill(&mut noise).unwrap();
    let photos = machine.root.path().join("media").join("photos");
    std::fs::create_dir_all(&photos).unwrap();
    std::fs::write(photos.join("a.jpg"), &noise).unwrap();
    machine.enable(Destination::Drive);
    update(&machine.accounts(), UIN, |c| c.include_media = true).unwrap();
    google.state.lock().unwrap().interrupt = true;

    let done = machine.run(Some(&google), false).unwrap();

    let stored = google.backups();
    assert_eq!(stored.len(), 1);
    assert_eq!(stored[0].data.len() as u64, done.bytes);
    assert!(!stored[0].meta.to_string().contains(UIN));
    assert!(!machine.accounts().join(UIN).join("drive_transfer").exists());

    let other = Machine::new();
    let file = other.root.path().join("got.1807backup");
    let drive = google.drive(REFRESH);
    runtime().block_on(async {
        assert!(drive.list("999", None).await.unwrap().is_empty());
        assert!(drive.list(UIN, Some("another")).await.unwrap().is_empty());
        let found = drive.list(UIN, None).await.unwrap();
        assert_eq!((found.len(), found[0].bytes), (1, done.bytes));
        drive.download(&found[0].id, &file, &|_, _| {}).await.unwrap();
    });
    restore(&other.paths(), UIN, &file, PASSWORD, &AtomicBool::new(false), &|_| {}).unwrap();
    assert_eq!(std::fs::read(other.root.path().join("media/photos/a.jpg")).unwrap(), noise);
}

#[test]
fn drive_keeps_the_newest_and_leaves_other_devices_alone() {
    let google = FakeGoogle::start();
    let (one, two) = (Machine::new(), Machine::new());
    one.enable(Destination::Drive);
    two.enable(Destination::Drive);
    two.run(Some(&google), false).unwrap();
    let others = google.backups()[0].id.clone();
    for _ in 0..=KEEP {
        one.run(Some(&google), false).unwrap();
    }
    let stored = google.backups();
    assert_eq!(stored.len(), KEEP + 1);
    assert!(stored.iter().any(|f| f.id == others));
    let folders = google.state.lock().unwrap().files.len() - stored.len();
    assert_eq!(folders, 1);
}

#[test]
fn drive_failures_are_explained_and_nothing_old_is_lost() {
    let google = FakeGoogle::start();
    let machine = Machine::new();
    machine.enable(Destination::Drive);
    machine.run(Some(&google), false).unwrap();

    google.state.lock().unwrap().quota_full = true;
    assert!(machine.run(Some(&google), false).is_err());
    assert!(machine.config().last_error.contains("hết dung lượng"));
    google.state.lock().unwrap().quota_full = false;

    google.state.lock().unwrap().corrupt = true;
    assert!(machine.run(Some(&google), false).is_err());
    assert!(machine.config().last_error.contains("không khớp"));
    assert_eq!(google.backups().len(), 1);

    runtime().block_on(google.drive(REFRESH).revoke()).unwrap();
    assert!(machine.run(Some(&google), false).is_err());
    assert_eq!(machine.config().last_error, RECONNECT);
}

/// Sign in with a browser that answers `reply(state)` on the redirect address.
fn sign_in(google: &FakeGoogle, reply: fn(&str) -> String) -> anyhow::Result<Grant> {
    let state = google.state.clone();
    let browser = move |url: &str| {
        let url = reqwest::Url::parse(url).unwrap();
        let query: HashMap<String, String> = url.query_pairs().into_owned().collect();
        assert_eq!(query["scope"], SCOPE);
        assert_eq!(query["code_challenge_method"], "S256");
        state.lock().unwrap().challenge.clone_from(&query["code_challenge"]);
        let address = query["redirect_uri"].strip_prefix("http://").unwrap().to_owned();
        assert!(address.starts_with("127.0.0.1:"));
        let answer = reply(&query["state"]);
        std::thread::spawn(move || {
            // An idle connection, a stray request and a forged answer come first.
            let _idle = TcpStream::connect(&address).unwrap();
            for target in ["/favicon.ico", "/?code=forged&state=wrong", answer.as_str()] {
                let mut stream = TcpStream::connect(&address).unwrap();
                write!(stream, "GET {target} HTTP/1.1\r\nHost: x\r\n\r\n").unwrap();
                let mut page = String::new();
                stream.read_to_string(&mut page).unwrap();
                assert!(!page.contains("the-code"));
            }
        });
        Ok(())
    };
    runtime().block_on(connect(client(), credentials(), google.endpoints(), &browser))
}

#[test]
fn sign_in_checks_the_answer_and_the_permission() {
    let google = FakeGoogle::start();
    let grant = sign_in(&google, |state| format!("/?state={state}&code=the-code")).unwrap();
    assert_eq!(grant.email, "an@example.com");
    assert_eq!(*grant.refresh_token, REFRESH);

    let refused = sign_in(&google, |state| format!("/?state={state}&error=access_denied"));
    assert!(refused.err().unwrap().to_string().contains("chưa cho phép"));

    google.state.lock().unwrap().scope = "openid".into();
    let unticked = sign_in(&google, |state| format!("/?state={state}&code=the-code"));
    assert!(unticked.err().unwrap().to_string().contains("đánh dấu quyền"));
}
