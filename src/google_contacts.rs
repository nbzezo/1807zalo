//! One-time read of the user's Google address book through the People API.
//!
//! The permission is asked for on its own, apart from the Drive backup, so neither depends on the
//! other. The access token lives only for one import and is never stored; importing again signs in
//! again. Errors never carry a URL or a response body.

use anyhow::{anyhow, bail, Context, Result};
use reqwest::{Client, StatusCode};
use serde_json::Value;
use zeroize::Zeroizing;

use crate::contact_import::{parse_people_page, ImportedContact};
use crate::drive_backup::{authorize, grants, Credentials, Endpoints};

pub const SCOPE: &str = "https://www.googleapis.com/auth/contacts.readonly";
/// Most the API returns per page.
const PAGE_SIZE: &str = "1000";
const MAX_PAGES: usize = 100;

/// Sign in with the browser that `open_browser` starts and read every contact from `people_api`
/// ([`crate::endpoints::PEOPLE_API`]).
///
/// # Errors
/// Returns a Vietnamese error when the user refuses or leaves out the permission, and when Google
/// cannot be reached or refuses.
pub async fn fetch(
    client: &Client,
    credentials: &Credentials,
    endpoints: &Endpoints,
    people_api: &str,
    open_browser: &dyn Fn(&str) -> Result<(), String>,
) -> Result<Vec<ImportedContact>> {
    let answer = authorize(client, credentials, endpoints, SCOPE, open_browser).await.map_err(|error| {
        if error.to_string() == crate::drive_backup::UNREACHABLE {
            error.context("Không kết nối được Google")
        } else {
            error
        }
    })?;
    if !grants(&answer, SCOPE) {
        bail!("Bạn chưa cho phép ứng dụng xem danh bạ Google; hãy thử lại và đánh dấu quyền đó");
    }
    let token = Zeroizing::new(answer["access_token"].as_str().context("Google không trả quyền truy cập")?.to_owned());
    let mut contacts = Vec::new();
    let mut page_token = None;
    for _ in 0..MAX_PAGES {
        let page = read_page(client, people_api, &token, page_token.as_deref()).await?;
        let (mut found, next) = parse_people_page(&page);
        contacts.append(&mut found);
        page_token = next;
        if page_token.is_none() {
            break;
        }
    }
    Ok(contacts)
}

async fn read_page(client: &Client, people_api: &str, token: &str, page: Option<&str>) -> Result<Value> {
    let unreachable = |e: reqwest::Error| anyhow!(e.without_url()).context("Không kết nối được Google Danh bạ");
    let mut request = client
        .get(format!("{people_api}/people/me/connections"))
        .query(&[("personFields", "names,phoneNumbers"), ("pageSize", PAGE_SIZE)])
        .bearer_auth(token);
    if let Some(page) = page {
        request = request.query(&[("pageToken", page)]);
    }
    let response = request.send().await.map_err(unreachable)?;
    match response.status() {
        status if status.is_success() => response.json().await.map_err(unreachable),
        StatusCode::FORBIDDEN => bail!(
            "Google không cho đọc danh bạ (mã 403). Người phát hành cần bật Google People API cho ứng dụng; bạn vẫn có thể nhập bằng tệp .vcf hoặc .csv"
        ),
        status => bail!("Google Danh bạ từ chối yêu cầu (mã {})", status.as_u16()),
    }
}
