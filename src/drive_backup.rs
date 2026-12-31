//! Google Drive client of the encrypted backup: sign-in through the system browser, then
//! upload, list, download and delete of the files this app created.
//!
//! Only the `drive.file` permission is requested, so no other file of the user is reachable.
//! What is uploaded is already encrypted by [`crate::local_backup`]. Errors never carry a URL or
//! a response body: both can hold tokens.

use std::io::{Read, Seek, SeekFrom, Write};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use anyhow::{anyhow, bail, Context, Result};
use base64::engine::general_purpose::URL_SAFE_NO_PAD as B64;
use base64::Engine;
use reqwest::{header, Client, RequestBuilder, Response, StatusCode, Url};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use zeroize::Zeroizing;

/// The connection must be made again by the user.
pub const RECONNECT: &str = "Kết nối Google Drive đã hết hiệu lực, hãy kết nối lại";
/// The Drive API is off in the Google project of the app.
pub const API_DISABLED: &str = "Google Drive API chưa được bật cho ứng dụng này. Người phát hành cần bật API này trong dự án Google";
/// Google does not accept the client id and secret built into the app.
pub const WRONG_CLIENT: &str = "Google không nhận mã kết nối của ứng dụng này. Người phát hành cần kiểm tra lại Client ID và Client secret";

/// The Google account has no room left.
pub const DRIVE_FULL: &str = "Google Drive đã hết dung lượng";

const SCOPE: &str = "https://www.googleapis.com/auth/drive.file";
const FOLDER_NAME: &str = "1807zalo Backup";
const STORE_NAME: &str = "Kho file";
/// Folder of the documents the user opened with Google.
const SHOWN_NAME: &str = "Mở từ 1807zalo";
const FOLDER_MIME: &str = "application/vnd.google-apps.folder";
/// Upload chunk; Google requires a multiple of 256 KiB.
pub(crate) const CHUNK: usize = 4 * 1024 * 1024;
const MAX_FAILURES: u32 = 5;
const SIGN_IN_TIMEOUT: Duration = Duration::from_secs(300);
/// Access tokens last an hour; they are renewed before that.
const ACCESS_LIFETIME: Duration = Duration::from_secs(45 * 60);

/// OAuth client of the app, set at build time.
#[derive(Clone)]
pub struct Credentials {
    pub client_id: String,
    pub client_secret: String,
}

impl Credentials {
    /// Client built into this binary, or `None` when it was built without one.
    #[must_use]
    pub fn built_in() -> Option<Self> {
        let read = |value: Option<&str>| {
            value.map(str::trim).filter(|v| !v.is_empty()).map(str::to_owned)
        };
        Some(Self {
            client_id: read(option_env!("GOOGLE_CLIENT_ID"))?,
            client_secret: read(option_env!("GOOGLE_CLIENT_SECRET"))?,
        })
    }
}

/// Service addresses; tests point them at a local server.
#[derive(Clone)]
pub struct Endpoints {
    pub authorize: String,
    pub token: String,
    pub revoke: String,
    pub api: String,
    pub upload: String,
    /// First pause before an interrupted upload continues; it doubles on every failure.
    pub retry_delay: Duration,
}

impl Default for Endpoints {
    fn default() -> Self {
        Self {
            authorize: "https://accounts.google.com/o/oauth2/v2/auth".into(),
            token: "https://oauth2.googleapis.com/token".into(),
            revoke: "https://oauth2.googleapis.com/revoke".into(),
            api: "https://www.googleapis.com/drive/v3".into(),
            upload: "https://www.googleapis.com/upload/drive/v3".into(),
            retry_delay: Duration::from_secs(1),
        }
    }
}

/// A connected Google account.
#[derive(Clone, Serialize, Deserialize)]
pub struct Grant {
    #[serde(with = "crate::auto_backup::secret")]
    pub refresh_token: Zeroizing<String>,
    pub email: String,
}

/// One backup stored on Drive.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteBackup {
    pub id: String,
    pub name: String,
    pub bytes: u64,
    /// Unix seconds.
    pub created_at: i64,
    /// Installation that made it.
    pub device: String,
}

/// HTTP client for Google that goes through the account's proxy.
///
/// # Errors
/// Returns an error when the proxy setting is unusable; the request never goes direct then.
pub fn http_client(proxy_url: Option<&str>) -> Result<Client> {
    Ok(crate::session::proxied_client_builder(proxy_url)?
        .connect_timeout(Duration::from_secs(20))
        .read_timeout(Duration::from_secs(120))
        .build()?)
}

/// Run `work` until it ends or the user stops the task.
///
/// # Errors
/// Returns the error of `work`, or the cancellation text.
pub async fn until_cancelled<T>(
    cancelled: &AtomicBool,
    work: impl std::future::Future<Output = Result<T>>,
) -> Result<T> {
    let stop = async {
        while !cancelled.load(Ordering::SeqCst) {
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
    };
    tokio::select! {
        biased;
        () = stop => bail!(crate::local_backup::CANCELLED),
        done = work => done,
    }
}

/// Mark of an account on its Drive files, so the raw account id is not written there.
fn account_mark(uin: &str) -> String {
    hex_prefix(&Sha256::digest(format!("1807zalo-drive:{uin}")), 16)
}

fn hex_prefix(bytes: &[u8], chars: usize) -> String {
    let mut out: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
    out.truncate(chars);
    out
}

fn random_token() -> Result<String> {
    let mut raw = Zeroizing::new([0u8; 32]);
    getrandom::fill(raw.as_mut()).map_err(|_| anyhow!("Không tạo được số ngẫu nhiên"))?;
    Ok(B64.encode(raw.as_ref()))
}

fn network_error(error: reqwest::Error) -> anyhow::Error {
    anyhow!(error.without_url()).context(UNREACHABLE)
}

const NOT_TAKEN: &str = "Google Drive không nhận tệp tải lên";

/// Google could not be reached at all.
pub const UNREACHABLE: &str = "Không kết nối được Google Drive";

/// Turn a refused request into a Vietnamese reason, without quoting the answer.
async fn check(response: Response) -> Result<Response> {
    let status = response.status();
    if status.is_success() {
        return Ok(response);
    }
    let body: Value = response.json().await.unwrap_or_default();
    let reason = body
        .pointer("/error/errors/0/reason")
        .or_else(|| body.get("error"))
        .and_then(Value::as_str)
        .unwrap_or_default();
    match reason {
        "invalid_grant" => bail!(RECONNECT),
        "storageQuotaExceeded" => bail!(DRIVE_FULL),
        "accessNotConfigured" => bail!(API_DISABLED),
        "invalid_client" | "unauthorized_client" => bail!(WRONG_CLIENT),
        _ if status == StatusCode::UNAUTHORIZED => bail!(RECONNECT),
        _ if status == StatusCode::NOT_FOUND => bail!("Tệp không còn trên Google Drive"),
        _ => bail!("Google Drive từ chối yêu cầu (mã {})", status.as_u16()),
    }
}

async fn send(request: RequestBuilder) -> Result<Response> {
    check(request.send().await.map_err(network_error)?).await
}

pub(crate) async fn send_json(request: RequestBuilder) -> Result<Value> {
    send(request).await?.json().await.map_err(network_error)
}

/// Sign in to Google in the browser that `open_browser` starts and wait for the answer on a
/// local port.
///
/// # Errors
/// Returns a Vietnamese error when the user refuses, does not answer in time or leaves out the
/// Drive permission, and when Google cannot be reached.
pub async fn connect(
    client: Client,
    credentials: Credentials,
    endpoints: Endpoints,
    open_browser: &dyn Fn(&str) -> Result<(), String>,
) -> Result<Grant> {
    let answer = authorize(&client, &credentials, &endpoints, SCOPE, open_browser).await?;
    if !grants(&answer, SCOPE) {
        bail!("Bạn chưa cho phép ứng dụng lưu tệp vào Google Drive; hãy kết nối lại và đánh dấu quyền đó");
    }
    let refresh_token = answer["refresh_token"]
        .as_str()
        .map(|t| Zeroizing::new(t.to_owned()))
        .context("Google không cấp quyền truy cập lâu dài, hãy thử kết nối lại")?;
    let drive = Drive::new(client, credentials, endpoints, refresh_token.clone());
    let about = drive.get("about", &[("fields", "user(emailAddress)")]).await?;
    let email = about["user"]["emailAddress"].as_str().unwrap_or("Google Drive").to_owned();
    Ok(Grant { refresh_token, email })
}

/// Whether the answer of [`authorize`] includes `scope`; the user can leave out a permission.
pub(crate) fn grants(answer: &Value, scope: &str) -> bool {
    answer["scope"].as_str().unwrap_or_default().split(' ').any(|granted| granted == scope)
}

/// Ask for `scope` in the browser that `open_browser` starts, wait for the answer on a local port
/// and trade it for tokens. Only the Drive permission is asked for lasting access; any other one
/// ends with its access token.
pub(crate) async fn authorize(
    client: &Client,
    credentials: &Credentials,
    endpoints: &Endpoints,
    scope: &str,
    open_browser: &dyn Fn(&str) -> Result<(), String>,
) -> Result<Value> {
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
        .await
        .context("Không mở được cổng nhận kết quả đăng nhập")?;
    let redirect = format!("http://127.0.0.1:{}", listener.local_addr()?.port());
    let state = random_token()?;
    let verifier = Zeroizing::new(random_token()?);
    let challenge = B64.encode(Sha256::digest(verifier.as_bytes()));
    let url = Url::parse_with_params(
        &endpoints.authorize,
        &[
            ("client_id", credentials.client_id.as_str()),
            ("redirect_uri", &redirect),
            ("response_type", "code"),
            ("scope", scope),
            ("code_challenge", &challenge),
            ("code_challenge_method", "S256"),
            ("access_type", if scope == SCOPE { "offline" } else { "online" }),
            ("prompt", "consent"),
            ("state", &state),
        ],
    )?;
    open_browser(url.as_str()).map_err(|e| anyhow!("Không mở được trình duyệt: {e}"))?;
    let code = tokio::time::timeout(SIGN_IN_TIMEOUT, wait_for_code(&listener, &state))
        .await
        .map_err(|_| anyhow!("Hết thời gian chờ đăng nhập Google, hãy thử lại"))??;
    send_json(client.post(&endpoints.token).form(&[
        ("grant_type", "authorization_code"),
        ("code", code.as_str()),
        ("client_id", &credentials.client_id),
        ("client_secret", &credentials.client_secret),
        ("redirect_uri", &redirect),
        ("code_verifier", &verifier),
    ]))
    .await
}

/// Accept connections until one carries the answer to this sign-in. Browsers also open idle
/// connections, so each gets only a short time to speak.
async fn wait_for_code(
    listener: &tokio::net::TcpListener,
    state: &str,
) -> Result<Zeroizing<String>> {
    loop {
        let (mut socket, _) = listener.accept().await?;
        let head = tokio::time::timeout(Duration::from_secs(3), read_head(&mut socket)).await;
        let Ok(Ok(head)) = head else { continue };
        let answer = parse_answer(&head, state);
        let (status, text) = match &answer {
            Some(Ok(_)) => ("200 OK", "Đã nhận đăng nhập. Bạn có thể đóng trang này và quay lại ứng dụng."),
            Some(Err(_)) => ("200 OK", "Chưa kết nối Google. Hãy quay lại ứng dụng để thử lại."),
            None => ("404 Not Found", "Không có nội dung."),
        };
        let page = format!(
            "<!DOCTYPE html><html lang=\"vi\"><meta charset=\"utf-8\"><title>1807zalo</title><p>{text}</p></html>"
        );
        let reply = format!(
            "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nCache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nConnection: close\r\n\r\n{page}",
            page.len()
        );
        let _ = tokio::time::timeout(Duration::from_secs(3), async {
            socket.write_all(reply.as_bytes()).await?;
            socket.shutdown().await
        })
        .await;
        if let Some(answer) = answer {
            return answer;
        }
    }
}

async fn read_head(socket: &mut tokio::net::TcpStream) -> std::io::Result<Zeroizing<String>> {
    let mut head = Zeroizing::new(Vec::new());
    let mut buffer = [0u8; 1024];
    while head.len() < 16 * 1024 && !head.windows(4).any(|w| w == b"\r\n\r\n") {
        let read = socket.read(&mut buffer).await?;
        if read == 0 {
            break;
        }
        head.extend_from_slice(&buffer[..read]);
    }
    Ok(Zeroizing::new(String::from_utf8_lossy(&head).into_owned()))
}

/// `None` for a request that is not the answer to this sign-in.
fn parse_answer(head: &str, state: &str) -> Option<Result<Zeroizing<String>>> {
    let target = head.strip_prefix("GET ")?.split(' ').next()?;
    let url = Url::parse("http://127.0.0.1").ok()?.join(target).ok()?;
    let value = |name: &str| {
        url.query_pairs().find(|(key, _)| key == name).map(|(_, v)| v.into_owned())
    };
    if !crate::app_lock::constant_time_eq(value("state")?.as_bytes(), state.as_bytes()) {
        return None;
    }
    if let Some(code) = value("code") {
        return Some(Ok(Zeroizing::new(code)));
    }
    value("error").map(|_| Err(anyhow!("Bạn chưa cho phép kết nối Google")))
}

/// How a file goes to Drive that the user opens in the browser.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Shown<'a> {
    pub title: &'a str,
    pub content_type: &'a str,
    /// Type of the document of Google it is turned into.
    pub becomes: Option<&'a str>,
}

/// Drive of one connected Google account.
pub struct Drive {
    client: Client,
    credentials: Credentials,
    endpoints: Endpoints,
    refresh_token: Zeroizing<String>,
    access: tokio::sync::Mutex<Option<(Zeroizing<String>, Instant)>>,
    /// Folders already found or made, by role.
    folders: tokio::sync::Mutex<std::collections::HashMap<String, String>>,
}

impl Drive {
    #[must_use]
    pub fn new(
        client: Client,
        credentials: Credentials,
        endpoints: Endpoints,
        refresh_token: Zeroizing<String>,
    ) -> Self {
        Self { client, credentials, endpoints, refresh_token, access: Default::default(), folders: Default::default() }
    }

    async fn access_token(&self) -> Result<Zeroizing<String>> {
        let mut access = self.access.lock().await;
        if let Some((token, since)) = access.as_ref() {
            if since.elapsed() < ACCESS_LIFETIME {
                return Ok(token.clone());
            }
        }
        let answer = send_json(self.client.post(&self.endpoints.token).form(&[
            ("grant_type", "refresh_token"),
            ("refresh_token", self.refresh_token.as_str()),
            ("client_id", &self.credentials.client_id),
            ("client_secret", &self.credentials.client_secret),
        ]))
        .await?;
        let token = Zeroizing::new(answer["access_token"].as_str().context(RECONNECT)?.to_owned());
        *access = Some((token.clone(), Instant::now()));
        Ok(token)
    }

    async fn get(&self, path: &str, query: &[(&str, &str)]) -> Result<Value> {
        let token = self.access_token().await?;
        let url = format!("{}/{path}", self.endpoints.api);
        send_json(self.client.get(url).query(query).bearer_auth(token.as_str())).await
    }

    fn file_url(&self, id: &str) -> Result<Url> {
        let mut url = Url::parse(&format!("{}/files", self.endpoints.api))?;
        url.path_segments_mut()
            .map_err(|()| anyhow!("Địa chỉ Google Drive không hợp lệ"))?
            .push(id);
        Ok(url)
    }

    /// Size of the file `id`, `None` when it is gone or in the trash.
    ///
    /// # Errors
    /// Returns an error when Google cannot be reached or refuses.
    pub async fn size_of(&self, id: &str) -> Result<Option<u64>> {
        let token = self.access_token().await?;
        let request = self.client.get(self.file_url(id)?).query(&[("fields", "size,trashed")]);
        let answer = request.bearer_auth(token.as_str()).send().await.map_err(network_error)?;
        if answer.status() == StatusCode::NOT_FOUND {
            return Ok(None);
        }
        let file: Value = check(answer).await?.json().await.map_err(network_error)?;
        let size = file["size"].as_str().and_then(|size| size.parse().ok());
        Ok(size.filter(|_| file["trashed"] != true))
    }

    /// Bytes used in this Google account and its limit, `None` for no limit.
    ///
    /// # Errors
    /// Returns an error when Google cannot be reached or refuses.
    pub async fn room(&self) -> Result<(u64, Option<u64>)> {
        let about = self.get("about", &[("fields", "storageQuota(limit,usage)")]).await?;
        let read = |name: &str| about["storageQuota"][name].as_str().and_then(|n| n.parse().ok());
        Ok((read("usage").context("Google Drive không cho biết dung lượng")?, read("limit")))
    }

    /// Give up the permission on Google's side.
    ///
    /// # Errors
    /// Returns an error when Google cannot be reached or refuses.
    pub async fn revoke(&self) -> Result<()> {
        send(self.client.post(&self.endpoints.revoke).form(&[("token", self.refresh_token.as_str())]))
            .await?;
        Ok(())
    }

    /// The app's folder, created when it is missing or was moved to the trash.
    async fn folder(&self) -> Result<String> {
        self.named_folder("folder", FOLDER_NAME, None).await
    }

    /// Folder of the stored files of `uin` from `month`, below the app's folder.
    async fn store_folder(&self, uin: &str, month: &str) -> Result<String> {
        let mark = account_mark(uin);
        let steps = [
            ("store".to_owned(), STORE_NAME),
            (format!("store-{mark}"), mark.as_str()),
            (format!("store-{mark}-{month}"), month),
        ];
        let mut folders = self.folders.lock().await;
        if let Some(id) = folders.get(&steps[2].0) {
            return Ok(id.clone());
        }
        let mut parent = self.folder().await?;
        for (role, name) in steps {
            parent = self.named_folder(&role, name, Some(&parent)).await?;
            folders.insert(role, parent.clone());
        }
        Ok(parent)
    }

    async fn named_folder(&self, role: &str, name: &str, parent: Option<&str>) -> Result<String> {
        let query = format!(
            "trashed = false and mimeType = '{FOLDER_MIME}' and appProperties has {{ key='role1807' and value='{role}' }}"
        );
        let found = self.get("files", &[("q", &query), ("fields", "files(id)")]).await?;
        if let Some(id) = found.pointer("/files/0/id").and_then(Value::as_str) {
            return Ok(id.to_owned());
        }
        let token = self.access_token().await?;
        let created = send_json(
            self.client
                .post(format!("{}/files", self.endpoints.api))
                .query(&[("fields", "id")])
                .bearer_auth(token.as_str())
                .json(&json!({
                    "name": name,
                    "mimeType": FOLDER_MIME,
                    "parents": [parent.unwrap_or("root")],
                    "appProperties": { "role1807": role },
                })),
        )
        .await?;
        Ok(created["id"].as_str().context("Không tạo được thư mục trên Google Drive")?.to_owned())
    }

    /// Upload the finished backup `path` of `uin`, made by the installation `device`, and check
    /// that Drive holds the same bytes. An interrupted transfer continues where it stopped.
    ///
    /// # Errors
    /// Returns a Vietnamese error when the file cannot be read, Drive is full or refuses, or the
    /// connection keeps failing.
    pub async fn upload(
        &self,
        path: &Path,
        uin: &str,
        device: &str,
        progress: &dyn Fn(u64, u64),
    ) -> Result<()> {
        let folder = self.folder().await?;
        let tags = json!({ "account1807": account_mark(uin), "device1807": device });
        self.upload_checked(path, &folder, &tags, progress).await?;
        Ok(())
    }

    /// Upload the sealed chat file `path` of `uin` and return its id. Its tag differs from the
    /// backups', so the removal of old backups never sees it.
    ///
    /// # Errors
    /// As [`Self::upload`].
    pub async fn upload_stored(
        &self,
        path: &Path,
        uin: &str,
        month: &str,
        progress: &dyn Fn(u64, u64),
    ) -> Result<String> {
        let folder = self.store_folder(uin, month).await?;
        let sent = self.upload_checked(path, &folder, &json!({ "store1807": account_mark(uin) }), progress).await;
        if sent.is_err() {
            self.folders.lock().await.clear();
        }
        sent
    }

    /// Whether Drive holds chat files of `uin`, uploaded by any machine.
    ///
    /// # Errors
    /// Returns an error when Google cannot be reached or refuses.
    pub async fn has_stored(&self, uin: &str) -> Result<bool> {
        let query = format!(
            "trashed = false and appProperties has {{ key='store1807' and value='{}' }}",
            account_mark(uin)
        );
        let found = self.get("files", &[("q", query.as_str()), ("pageSize", "1"), ("fields", "files(id)")]).await?;
        Ok(found.pointer("/files/0/id").is_some())
    }

    /// Upload `path` for the user `uin` to open in the browser, readable for Google. Returns its id
    /// and the link of its page. It is never taken for a backup or a file of the store.
    ///
    /// # Errors
    /// As [`Self::upload`].
    pub(crate) async fn upload_shown(
        &self,
        path: &Path,
        uin: &str,
        shown: Shown<'_>,
        progress: &dyn Fn(u64, u64),
    ) -> Result<(String, String)> {
        let mut file = std::fs::File::open(path).context("Không đọc được tệp cần tải lên")?;
        let total = file.metadata()?.len();
        let folder = self.named_folder("shown", SHOWN_NAME, None).await?;
        let about = json!({
            "name": shown.title,
            "mimeType": shown.becomes.unwrap_or(shown.content_type),
            "parents": [folder],
            "appProperties": { "shown1807": account_mark(uin) },
        });
        let session = self.start_upload(&about, shown.content_type, total, "id,webViewLink").await?;
        let made = self.send_chunks(&mut file, total, &session, progress).await?;
        let id = made["id"].as_str().context(NOT_TAKEN)?.to_owned();
        Ok((id, made["webViewLink"].as_str().unwrap_or_default().to_owned()))
    }

    /// Whether the file `id` is on Drive and not in the trash.
    ///
    /// # Errors
    /// Returns an error when Google cannot be reached or refuses.
    pub(crate) async fn has(&self, id: &str) -> Result<bool> {
        let token = self.access_token().await?;
        let request = self.client.get(self.file_url(id)?).query(&[("fields", "trashed")]);
        let answer = request.bearer_auth(token.as_str()).send().await.map_err(network_error)?;
        if answer.status() == StatusCode::NOT_FOUND {
            return Ok(false);
        }
        let file: Value = check(answer).await?.json().await.map_err(network_error)?;
        Ok(file["trashed"] != true)
    }

    /// Move the file `id` to the trash, where the user can still get it back; one that is already
    /// gone counts as moved.
    ///
    /// # Errors
    /// Returns an error when Google cannot be reached or refuses.
    pub(crate) async fn trash(&self, id: &str) -> Result<()> {
        let token = self.access_token().await?;
        let request = self.client.patch(self.file_url(id)?).query(&[("fields", "id")]);
        let answer = request.bearer_auth(token.as_str()).json(&json!({ "trashed": true })).send().await;
        let answer = answer.map_err(network_error)?;
        if answer.status() != StatusCode::NOT_FOUND {
            check(answer).await?;
        }
        Ok(())
    }

    /// Announce a file of `total` bytes and return the address its content goes to. `fields`: what
    /// Google tells about the file once it is there.
    async fn start_upload(&self, about: &Value, content_type: &str, total: u64, fields: &str) -> Result<String> {
        let token = self.access_token().await?;
        let started = send(
            self.client
                .post(format!("{}/files", self.endpoints.upload))
                .query(&[("uploadType", "resumable"), ("fields", fields)])
                .bearer_auth(token.as_str())
                .header("X-Upload-Content-Type", content_type)
                .header("X-Upload-Content-Length", total)
                .json(about),
        )
        .await?;
        let session = started.headers().get(header::LOCATION).and_then(|v| v.to_str().ok());
        Ok(session.context(NOT_TAKEN)?.to_owned())
    }

    async fn upload_checked(
        &self,
        path: &Path,
        folder: &str,
        tags: &Value,
        progress: &dyn Fn(u64, u64),
    ) -> Result<String> {
        let mut file = std::fs::File::open(path).context("Không đọc được tệp cần tải lên")?;
        let total = file.metadata()?.len();
        let mut hash = Sha256::new();
        std::io::copy(&mut file, &mut hash)?;
        let digest = hex_prefix(&hash.finalize(), 64);
        let name = path.file_name().and_then(|n| n.to_str()).context("Tên tệp không hợp lệ")?;
        let about = json!({ "name": name, "parents": [folder], "appProperties": tags });
        let session = self.start_upload(&about, "application/octet-stream", total, "id,size,sha256Checksum").await?;
        let stored = self.send_chunks(&mut file, total, &session, progress).await?;
        let size_ok = stored["size"].as_str().and_then(|s| s.parse().ok()) == Some(total);
        let hash_ok = stored["sha256Checksum"].as_str().is_none_or(|h| h.eq_ignore_ascii_case(&digest));
        if !size_ok || !hash_ok {
            if let Some(id) = stored["id"].as_str() {
                let _ = self.delete(id).await;
            }
            bail!("Tệp trên Google Drive không khớp với bản gốc, hãy thử lại");
        }
        Ok(stored["id"].as_str().context(NOT_TAKEN)?.to_owned())
    }

    async fn send_chunks(
        &self,
        file: &mut std::fs::File,
        total: u64,
        session: &str,
        progress: &dyn Fn(u64, u64),
    ) -> Result<Value> {
        let mut offset = 0u64;
        let mut failures = 0u32;
        let mut ask = false;
        loop {
            progress(offset, total);
            let request = self.client.put(session);
            let request = if ask {
                request.header(header::CONTENT_RANGE, format!("bytes */{total}")).body(Vec::new())
            } else {
                file.seek(SeekFrom::Start(offset))?;
                let mut chunk = Vec::new();
                (&mut *file).take(CHUNK as u64).read_to_end(&mut chunk)?;
                if chunk.is_empty() {
                    bail!("Google Drive không xác nhận đã nhận đủ tệp");
                }
                let end = offset + chunk.len() as u64 - 1;
                request
                    .header(header::CONTENT_RANGE, format!("bytes {offset}-{end}/{total}"))
                    .body(chunk)
            };
            let failed = match request.send().await {
                Ok(answer) if answer.status() == StatusCode::PERMANENT_REDIRECT => {
                    let next = answer
                        .headers()
                        .get(header::RANGE)
                        .and_then(|v| v.to_str().ok())
                        .and_then(|v| v.rsplit('-').next()?.parse::<u64>().ok())
                        .map_or(0, |last| last.saturating_add(1));
                    if next > offset {
                        failures = 0;
                    } else if !ask {
                        failures += 1;
                    }
                    offset = next;
                    ask = false;
                    if failures >= MAX_FAILURES {
                        bail!("Google Drive không nhận thêm dữ liệu, hãy thử lại sau");
                    }
                    continue;
                }
                Ok(answer)
                    if answer.status().is_server_error()
                        || answer.status() == StatusCode::TOO_MANY_REQUESTS =>
                {
                    anyhow!("Google Drive đang bận (mã {})", answer.status().as_u16())
                }
                Ok(answer) => return check(answer).await?.json().await.map_err(network_error),
                Err(error) => network_error(error),
            };
            failures += 1;
            if failures >= MAX_FAILURES {
                return Err(failed);
            }
            ask = true;
            tokio::time::sleep(self.endpoints.retry_delay * 2u32.pow(failures - 1)).await;
        }
    }

    /// Backups of `uin` on Drive, newest first; only those of installation `device` when given.
    ///
    /// # Errors
    /// Returns an error when Google cannot be reached or refuses.
    pub async fn list(&self, uin: &str, device: Option<&str>) -> Result<Vec<RemoteBackup>> {
        let mut query = format!(
            "trashed = false and appProperties has {{ key='account1807' and value='{}' }}",
            account_mark(uin)
        );
        if let Some(device) = device {
            query.push_str(&format!(
                " and appProperties has {{ key='device1807' and value='{device}' }}"
            ));
        }
        let found = self
            .get(
                "files",
                &[
                    ("q", query.as_str()),
                    ("orderBy", "createdTime desc"),
                    ("pageSize", "100"),
                    ("fields", "files(id,name,size,createdTime,appProperties)"),
                ],
            )
            .await?;
        let files = found["files"].as_array().map(Vec::as_slice).unwrap_or_default();
        Ok(files
            .iter()
            .filter_map(|file| {
                Some(RemoteBackup {
                    id: file["id"].as_str()?.to_owned(),
                    name: file["name"].as_str()?.to_owned(),
                    bytes: file["size"].as_str()?.parse().ok()?,
                    device: file["appProperties"]["device1807"].as_str().unwrap_or_default().to_owned(),
                    created_at: chrono::DateTime::parse_from_rfc3339(file["createdTime"].as_str()?)
                        .ok()?
                        .timestamp(),
                })
            })
            .collect())
    }

    /// Save the file `id` as the new file `target`.
    ///
    /// # Errors
    /// Returns an error when the file cannot be read from Drive or written here.
    pub async fn download(
        &self,
        id: &str,
        target: &Path,
        progress: &dyn Fn(u64, u64),
    ) -> Result<()> {
        let token = self.access_token().await?;
        let mut answer = send(
            self.client
                .get(self.file_url(id)?)
                .query(&[("alt", "media")])
                .bearer_auth(token.as_str()),
        )
        .await?;
        let total = answer.content_length().unwrap_or(0);
        let mut file = crate::local_backup::new_archive_file(target)?;
        let mut done = 0u64;
        while let Some(part) = answer.chunk().await.map_err(network_error)? {
            file.write_all(&part)?;
            done += part.len() as u64;
            progress(done, total);
        }
        file.sync_all()?;
        Ok(())
    }

    /// Delete the file `id` for good; one that is already gone counts as deleted.
    ///
    /// # Errors
    /// Returns an error when Google cannot be reached or refuses.
    pub async fn delete(&self, id: &str) -> Result<()> {
        let token = self.access_token().await?;
        let answer = self.client.delete(self.file_url(id)?).bearer_auth(token.as_str()).send().await;
        let answer = answer.map_err(network_error)?;
        if answer.status() != StatusCode::NOT_FOUND {
            check(answer).await?;
        }
        Ok(())
    }
}
