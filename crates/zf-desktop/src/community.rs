use std::{
    collections::BTreeMap,
    fs,
    io::{ErrorKind, Write},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        Arc, Mutex,
    },
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use crate::community_models::{catalog, Model, Relay};
use crate::community_oauth::{open_browser, Attempt, Registrations};
use chrono::{DateTime, Utc};
use cookie::Cookie;
use reqwest::{header, redirect, Client, Response, StatusCode, Url};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use windows::{
    core::PCWSTR,
    Win32::{
        Foundation::{LocalFree, HLOCAL},
        Security::Cryptography::{
            CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
        },
    },
};

const COMMUNITY_URL: &str = "https://www.zf3d.com/";
const MAX_RESPONSE: usize = 512 * 1024;
type Result<T> = std::result::Result<T, &'static str>;

pub(crate) struct Community {
    client: Client,
    base: Url,
    file: PathBuf,
    generation: Arc<AtomicU64>,
    catalog_attempted: AtomicBool,
    oauth: Mutex<Option<PendingAuth>>,
}

struct PendingAuth {
    attempt: Attempt,
    account_id: Option<String>,
}

#[derive(Deserialize)]
struct Login {
    username: String,
    password: String,
    account_id: Option<String>,
}

#[derive(Serialize, Deserialize)]
struct Session {
    #[serde(default)]
    account_id: String,
    #[serde(default)]
    expired: bool,
    #[serde(default)]
    migrated_legacy: bool,
    username: String,
    cookies: BTreeMap<String, String>,
    #[serde(default)]
    key: String,
    #[serde(default)]
    uid: Option<u64>,
    #[serde(default)]
    group: String,
    #[serde(default)]
    models: Vec<Model>,
    #[serde(default)]
    catalog_error: bool,
    #[serde(default)]
    catalog_source: String,
    #[serde(default)]
    stats: Value,
    #[serde(default)]
    verified_at: Option<DateTime<Utc>>,
}

#[derive(Default, Serialize, Deserialize)]
struct Accounts {
    active_id: Option<String>,
    accounts: Vec<Session>,
}

impl Accounts {
    fn active(&self) -> Option<&Session> {
        self.accounts
            .iter()
            .find(|session| Some(&session.account_id) == self.active_id.as_ref())
    }

    fn get(&self, id: &str) -> Option<&Session> {
        self.accounts
            .iter()
            .find(|session| session.account_id == id)
    }
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Preferences {
    display_name: String,
    default_model: String,
    instructions: String,
}

impl Community {
    #[cfg(test)]
    pub(crate) fn test_site(&mut self, url: Url) {
        self.base = url;
    }
    pub(crate) fn new(data: PathBuf) -> anyhow::Result<Self> {
        Ok(Self {
            client: Client::builder()
                .timeout(Duration::from_secs(14))
                .redirect(redirect::Policy::none())
                .user_agent("Mozilla/5.0 (Windows NT 10.0; Win64; x64) ZhufengWorkbench/0.1")
                .build()?,
            base: Url::parse(COMMUNITY_URL)?,
            generation: Arc::default(),
            catalog_attempted: AtomicBool::default(),
            oauth: Mutex::default(),
            file: data.join("community-session.dpapi"),
        })
    }

    pub(crate) fn reset(&self) -> Result<()> {
        for path in [
            &self.file,
            &self.file.with_file_name("community-profiles.dpapi"),
        ] {
            match fs::remove_file(path) {
                Ok(()) => {}
                Err(error) if error.kind() == ErrorKind::NotFound => {}
                Err(_) => return Err("communityStore"),
            }
        }
        self.invalidate_relay(false);
        self.oauth.lock().map_err(|_| "communityRequest")?.take();
        Ok(())
    }

    pub(crate) async fn dispatch(&self, method: &str, params: Value) -> Result<Value> {
        match method {
            "community.balance" | "community.recharge" => {
                self.check_current(&params)?;
                self.load()?.ok_or("communityExpired")?;
                use windows::{
                    core::w,
                    Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL},
                };
                let page = if method == "community.balance" {
                    w!("https://www.zf3d.com/aitoken.asp")
                } else {
                    w!("https://www.zf3d.com/airecharge.asp")
                };
                let result =
                    unsafe { ShellExecuteW(None, w!("open"), page, None, None, SW_SHOWNORMAL) };
                if result.0 as isize <= 32 {
                    return Err("communityRequest");
                }
                Ok(json!({"opened":true}))
            }
            "community.status" => self.status(),
            "community.accounts" => self.account_list(),
            "community.switch" => self.switch_account(&params),
            "community.oauth.providers" => {
                let registrations = self.oauth_registrations();
                Ok(json!([
                    {"id":"community","enabled":registrations.enabled("community", &self.base)},
                    {"id":"github","enabled":registrations.enabled("github", &self.base)}
                ]))
            }
            "community.oauth.start" => {
                let account_id = self.expected_account(&params)?.map(str::to_owned);
                let provider = params["provider"]
                    .as_str()
                    .ok_or("communityOAuthUnavailable")?;
                let attempt = self
                    .oauth_registrations()
                    .begin(provider, &self.base, open_browser)
                    .await?;
                let id = attempt.id.clone();
                self.oauth
                    .lock()
                    .map_err(|_| "communityRequest")?
                    .replace(PendingAuth {
                        attempt,
                        account_id,
                    });
                Ok(json!({"id":id}))
            }
            "community.oauth.poll" => self.poll_oauth(&params).await,
            "community.oauth.cancel" => {
                let mut current = self.oauth.lock().map_err(|_| "communityRequest")?;
                if current
                    .as_ref()
                    .is_some_and(|pending| params["id"] == pending.attempt.id)
                {
                    current.take();
                }
                Ok(json!({"cancelled":true}))
            }
            "community.login" => {
                let fields = serde_json::from_value(params).map_err(|_| "communityFields")?;
                self.oauth.lock().map_err(|_| "communityRequest")?.take();
                self.login(fields).await
            }
            "community.refresh" => {
                self.check_current(&params)?;
                self.refresh(false).await
            }
            "community.checkin" => {
                self.check_current(&params)?;
                self.refresh(true).await
            }
            "community.profile" => self.profile(),
            "community.saveProfile" => self.save_profile(params),
            "community.syncModels" => {
                self.check_current(&params)?;
                let mut session = self.load()?.ok_or("communityExpired")?;
                self.sync_models(&mut session).await?;
                self.save(session)?;
                self.profile()
            }
            "community.logout" => self.remove_account(&params),
            _ => Err("communityRequest"),
        }
    }

    fn oauth_registrations(&self) -> Registrations {
        Registrations::load(&self.file.with_file_name("community-oauth.toml"))
    }

    async fn poll_oauth(&self, params: &Value) -> Result<Value> {
        let (pending, code) = {
            let mut current = self.oauth.lock().map_err(|_| "communityRequest")?;
            let attempt = current
                .as_mut()
                .filter(|pending| params["id"] == pending.attempt.id)
                .ok_or("communityOAuthTimeout")?;
            match attempt.attempt.code() {
                Ok(None) => return Ok(json!({"pending":true})),
                Ok(Some(code)) => (current.take().ok_or("communityOAuthTimeout")?, code),
                Err(error) => {
                    current.take();
                    return Err(error);
                }
            }
        };
        let response = pending.attempt.exchange(&self.client, &code).await?;
        self.finish_login(response, None, pending.account_id.as_deref())
            .await
    }

    async fn login(&self, fields: Login) -> Result<Value> {
        if let Some(id) = &fields.account_id {
            self.read_accounts()?
                .get(id)
                .ok_or("communityAccountMissing")?;
        }
        let username = fields.username.trim();
        if username.is_empty()
            || username.chars().count() > 160
            || username.chars().any(char::is_control)
            || fields.password.is_empty()
            || fields.password.len() > 4096
        {
            return Err("communityFields");
        }
        let url = self.endpoint("api/auth.asp")?;
        let response = self
            .client
            .post(url)
            .header(header::REFERER, self.base.as_str())
            .form(&[
                ("a", "login"),
                ("username", username),
                ("password", fields.password.as_str()),
            ])
            .send()
            .await
            .map_err(|_| "communityNetwork")?;
        if response.status() == StatusCode::UNAUTHORIZED
            || response.status() == StatusCode::FORBIDDEN
        {
            return Err("communityRejected");
        }
        if !response.status().is_success() {
            return Err("communityNetwork");
        }
        self.finish_login(response, Some(username), fields.account_id.as_deref())
            .await
    }

    async fn finish_login(
        &self,
        response: Response,
        username: Option<&str>,
        expected: Option<&str>,
    ) -> Result<Value> {
        let mut session = Session {
            account_id: String::new(),
            expired: false,
            migrated_legacy: false,
            username: String::new(),
            cookies: BTreeMap::new(),
            key: String::new(),
            uid: None,
            group: String::new(),
            models: Vec::new(),
            stats: Value::Null,
            verified_at: None,
            catalog_error: false,
            catalog_source: String::new(),
        };
        self.apply_cookies(response.headers(), &mut session.cookies);
        let body = read_response(response).await?;
        let data = decoded_data(&body);
        if expired(&body) || expired(&data) || failed(&body) || failed(&data) {
            return Err("communityRejected");
        }
        let user = data
            .get("user")
            .or_else(|| body.get("user"))
            .unwrap_or(&data);
        let valid_username = |name: &str| {
            !name.trim().is_empty()
                && name.chars().count() <= 160
                && !name.chars().any(char::is_control)
        };
        let server_username = user["username"]
            .as_str()
            .filter(|name| valid_username(name));
        let authenticated = success(&body)
            || success(&data)
            || (username.is_none() && body["access_token"].is_string());
        if !authenticated || session.cookies.is_empty() {
            return Err("communityProtocol");
        }
        session.username = server_username
            .or(username)
            .ok_or("communityProtocol")?
            .trim()
            .to_owned();
        session.verified_at = Some(Utc::now());
        update_checkin_stats(&mut session.stats, &body, &data);
        session.key = data["agent_api_key"]
            .as_str()
            .or_else(|| body["agent_api_key"].as_str())
            .or_else(|| user["agent_api_key"].as_str())
            .filter(|key| {
                !key.is_empty() && key.len() <= 4096 && header::HeaderValue::from_str(key).is_ok()
            })
            .unwrap_or_default()
            .into();
        session.uid = [
            user.get("user_id"),
            user.get("id"),
            data.get("user_id"),
            body.get("user_id"),
        ]
        .into_iter()
        .flatten()
        .find_map(|v| v.as_u64().or_else(|| v.as_str()?.parse().ok()))
        .filter(|uid| *uid > 0);
        session.group = user["user_group"]
            .as_str()
            .or_else(|| data["user_group"].as_str())
            .or_else(|| body["user_group"].as_str())
            .unwrap_or_default()
            .chars()
            .take(80)
            .collect();
        let mut accounts = self.read_accounts()?;
        let previous = match expected {
            Some(id) => {
                let account = accounts.get(id).ok_or("communityAccountMissing")?;
                if !session.same_identity(account) {
                    return Err("communityAccountMismatch");
                }
                Some(account)
            }
            None => accounts
                .accounts
                .iter()
                .find(|item| session.same_identity(item)),
        };
        session.migrated_legacy = previous.is_some_and(|account| account.migrated_legacy);
        session.account_id = previous
            .map(|account| account.account_id.clone())
            .unwrap_or_else(|| session.scope_id());
        if !session.key.is_empty() {
            session.catalog_error = self.sync_models(&mut session).await.is_err();
        }
        accounts.active_id = Some(session.account_id.clone());
        if let Some(index) = accounts
            .accounts
            .iter()
            .position(|item| item.account_id == session.account_id)
        {
            accounts.accounts[index] = session;
        } else {
            accounts.accounts.push(session);
        }
        self.write_accounts(&accounts)?;
        self.invalidate_relay(
            accounts
                .active()
                .is_some_and(|account| !account.key.is_empty()),
        );
        self.active_summary(&accounts)
    }

    async fn refresh(&self, checkin: bool) -> Result<Value> {
        let Some(mut session) = self.load()? else {
            return self.status();
        };
        let request = if checkin {
            self.client
                .post(self.endpoint("api/user.asp")?)
                .form(&[("a", "checkin")])
        } else {
            self.client
                .get(self.endpoint("api/user.asp?a=checkin_status")?)
        };
        let cookies = session
            .cookies
            .iter()
            .map(|(name, value)| format!("{name}={value}"))
            .collect::<Vec<_>>()
            .join("; ");
        let response = request
            .header(header::REFERER, self.base.as_str())
            .header(header::COOKIE, cookies)
            .send()
            .await
            .map_err(|_| "communityNetwork")?;
        let status = response.status();
        if status == StatusCode::UNAUTHORIZED {
            return self.expire_active();
        }
        if !status.is_success() && status != StatusCode::FORBIDDEN {
            return Err("communityNetwork");
        }
        let headers = response.headers().clone();
        let body = read_response(response).await?;
        let data = decoded_data(&body);
        if expired(&body) || expired(&data) {
            return self.expire_active();
        }
        if status == StatusCode::FORBIDDEN {
            return Err("communityNetwork");
        }
        let acknowledged = checkin && (checkin_acknowledged(&body) || checkin_acknowledged(&data));
        let accepted = !failed(&body)
            && !failed(&data)
            && [&body, &data].iter().any(|value| {
                success(value) || (!checkin && as_flag(&value["logged_in"]) == Some(true))
            });
        if !accepted && !acknowledged {
            return Err("communityProtocol");
        }
        self.apply_cookies(&headers, &mut session.cookies);
        if session.cookies.is_empty() {
            return self.expire_active();
        }
        update_checkin_stats(&mut session.stats, &body, &data);
        if checkin {
            session.stats["checked_today"] = json!(true);
        }
        session.verified_at = Some(Utc::now());
        self.save(session)?;
        self.status()
    }

    async fn sync_models(&self, session: &mut Session) -> Result<()> {
        if session.key.is_empty() {
            return Err("communityMissingKey");
        }
        let mut url = self.endpoint("api/agent_api.asp?a=zf_models_get")?;
        url.query_pairs_mut().append_pair("key", &session.key);
        let primary = self.fetch_catalog(url).await.and_then(|body| {
            // The official endpoint has used both an object and a serialized JSON config.
            if failed(&body) || !success(&body) {
                return Err("communityCatalog");
            }
            let candidate = body
                .get("config")
                .or_else(|| body.get("data"))
                .unwrap_or(&body);
            let decoded = candidate
                .as_str()
                .and_then(|s| serde_json::from_str::<Value>(s).ok());
            let config = decoded.as_ref().unwrap_or(candidate);
            catalog(config.get("config").unwrap_or(config)).ok_or("communityCatalog")
        });
        session.models = match primary {
            Ok(models) => {
                session.catalog_source = "account".into();
                models
            }
            Err(primary_error) => {
                let public = self
                    .fetch_catalog(self.endpoint("api/zf_models_config.json")?)
                    .await
                    .ok()
                    .and_then(|body| catalog(&body))
                    .filter(|models| !models.is_empty());
                match public {
                    Some(models) => {
                        session.catalog_source = "public".into();
                        models
                    }
                    None => return Err(primary_error),
                }
            }
        };
        session.catalog_error = false;
        Ok(())
    }

    async fn fetch_catalog(&self, url: Url) -> Result<Value> {
        let response = self
            .client
            .get(url)
            .timeout(Duration::from_secs(7))
            .header(header::REFERER, self.base.as_str())
            .send()
            .await
            .map_err(|_| "communityNetwork")?;
        match response.status() {
            StatusCode::UNAUTHORIZED => Err("communityExpired"),
            status if status.is_success() => read_response(response).await,
            status if status.is_server_error() => Err("communityNetwork"),
            _ => Err("communityCatalog"),
        }
    }

    pub async fn resume_catalog(&self) -> Result<()> {
        if self.catalog_attempted.swap(true, Ordering::SeqCst) {
            return Ok(());
        }
        if let Some(mut session) = self.load()? {
            if session.models.is_empty()
                && !session.key.is_empty()
                && self.sync_models(&mut session).await.is_ok()
            {
                self.save(session)?;
            }
        }
        Ok(())
    }

    fn preferences(&self) -> Result<BTreeMap<String, Preferences>> {
        match fs::read(self.file.with_file_name("community-profiles.dpapi")) {
            Ok(bytes) => {
                serde_json::from_slice(&crypt(&bytes, false)?).map_err(|_| "communityStore")
            }
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(BTreeMap::new()),
            _ => Err("communityStore"),
        }
    }

    fn profile(&self) -> Result<Value> {
        let session = self.load()?.ok_or("communityExpired")?;
        let prefs = self
            .preferences()?
            .remove(&session.identity())
            .unwrap_or_default();
        Ok(
            json!({"account_id":session.account_id,"username":session.username,"uid":session.uid,"group":session.group,"models":session.models,
            "has_key":!session.key.is_empty(),"catalog_error":session.catalog_error,"catalog_source":session.catalog_source,"stats":session.stats,"verified_at":session.verified_at,"preferences":prefs}),
        )
    }

    fn save_profile(&self, mut params: Value) -> Result<Value> {
        self.check_current(&params)?;
        if let Some(fields) = params.as_object_mut() {
            fields.remove("account_id");
        }
        let session = self.load()?.ok_or("communityExpired")?;
        let prefs: Preferences = serde_json::from_value(params).map_err(|_| "communityFields")?;
        if prefs.display_name.chars().count() > 80
            || prefs.display_name.chars().any(char::is_control)
            || prefs.instructions.chars().count() > 2000
            || (!prefs.default_model.is_empty()
                && !session.models.iter().any(|m| m.id == prefs.default_model))
        {
            return Err("communityFields");
        }
        let mut profiles = self.preferences()?;
        profiles.insert(session.identity(), prefs);
        protected_write(
            &self.file.with_file_name("community-profiles.dpapi"),
            &profiles,
        )?;
        self.profile()
    }

    pub fn relay(&self) -> Result<Option<Relay>> {
        let Some(session) = self.load()? else {
            return Ok(None);
        };
        if session.key.is_empty() || session.models.is_empty() {
            return Ok(None);
        }
        let prefs = self
            .preferences()?
            .remove(&session.identity())
            .unwrap_or_default();
        let selected = session
            .models
            .iter()
            .find(|m| m.id == prefs.default_model)
            .unwrap_or(&session.models[0])
            .id
            .clone();
        let mut key =
            header::HeaderValue::from_str(&session.key).map_err(|_| "communityProtocol")?;
        key.set_sensitive(true);
        Ok(Some(Relay {
            account_id: session.account_id,
            url: self.endpoint("api/zf_models_relay.asp")?,
            client: self.client.clone(),
            key,
            user: session.uid,
            models: session.models,
            selected,
            instructions: prefs.instructions,
            generation: self.generation.clone(),
            issued: self.generation.load(Ordering::SeqCst),
        }))
    }

    fn endpoint(&self, path: &str) -> Result<Url> {
        self.base.join(path).map_err(|_| "communityProtocol")
    }

    fn apply_cookies(&self, headers: &header::HeaderMap, cookies: &mut BTreeMap<String, String>) {
        let Some(host) = self.base.host_str() else {
            return;
        };
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs() as i64;
        for value in headers.get_all(header::SET_COOKIE) {
            let Some(cookie) = value
                .to_str()
                .ok()
                .and_then(|text| Cookie::parse(text).ok())
            else {
                continue;
            };
            if cookie.domain().is_some_and(|domain| {
                let domain = domain.trim_start_matches('.');
                !host.eq_ignore_ascii_case(domain)
                    && !(host == "www.zf3d.com" && domain.eq_ignore_ascii_case("zf3d.com"))
            }) {
                continue;
            }
            if cookie
                .path()
                .is_some_and(|path| !matches!(path, "/" | "/api" | "/api/" | "/api/user.asp"))
            {
                continue;
            }
            let is_expired = if let Some(age) = cookie.max_age() {
                age.whole_seconds() <= 0
            } else {
                cookie
                    .expires_datetime()
                    .is_some_and(|date| date.unix_timestamp() <= now)
            };
            if is_expired || cookie.value().is_empty() {
                cookies.remove(cookie.name());
            } else if cookies.len() < 24 || cookies.contains_key(cookie.name()) {
                cookies.insert(cookie.name().to_owned(), cookie.value().to_owned());
            }
        }
    }

    fn read_accounts(&self) -> Result<Accounts> {
        let encrypted = match fs::read(&self.file) {
            Ok(value) => value,
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Accounts::default()),
            Err(_) => return Err("communityStore"),
        };
        let decoded = crypt(&encrypted, false)?;
        let value: Value = serde_json::from_slice(&decoded).map_err(|_| "communityStore")?;
        if value.get("accounts").is_some() {
            return serde_json::from_value(value).map_err(|_| "communityStore");
        }
        // A legacy file is read in place until the next successful vault update.
        let mut session: Session = serde_json::from_value(value).map_err(|_| "communityStore")?;
        session.account_id = session.scope_id();
        session.migrated_legacy = true;
        Ok(Accounts {
            active_id: Some(session.account_id.clone()),
            accounts: vec![session],
        })
    }

    fn write_accounts(&self, accounts: &Accounts) -> Result<()> {
        if !accounts.accounts.is_empty() {
            return protected_write(&self.file, accounts);
        }
        match fs::remove_file(&self.file) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
            Err(_) => Err("communityStore"),
        }
    }

    fn load(&self) -> Result<Option<Session>> {
        let accounts = self.read_accounts()?;
        Ok(accounts.accounts.into_iter().find(|session| {
            Some(&session.account_id) == accounts.active_id.as_ref() && !session.expired
        }))
    }

    fn save(&self, session: Session) -> Result<()> {
        let mut accounts = self.read_accounts()?;
        let active = accounts
            .accounts
            .iter_mut()
            .find(|account| {
                account.account_id == session.account_id
                    && Some(&account.account_id) == accounts.active_id.as_ref()
            })
            .ok_or("communityAccountChanged")?;
        *active = session;
        self.write_accounts(&accounts)
    }

    fn invalidate_relay(&self, catalog_attempted: bool) {
        self.generation.fetch_add(1, Ordering::SeqCst);
        self.catalog_attempted
            .store(catalog_attempted, Ordering::SeqCst);
    }

    fn expected_account<'a>(&self, params: &'a Value) -> Result<Option<&'a str>> {
        let id = params["account_id"].as_str();
        if let Some(id) = id {
            self.read_accounts()?
                .get(id)
                .ok_or("communityAccountMissing")?;
        }
        Ok(id)
    }

    fn check_current(&self, params: &Value) -> Result<()> {
        if let Some(id) = params["account_id"].as_str() {
            if self.read_accounts()?.active_id.as_deref() != Some(id) {
                return Err("communityAccountChanged");
            }
        }
        Ok(())
    }

    fn status(&self) -> Result<Value> {
        self.active_summary(&self.read_accounts()?)
    }

    fn active_summary(&self, accounts: &Accounts) -> Result<Value> {
        let Some(account) = accounts.active() else {
            return Ok(json!({"connected":false,"has_accounts":!accounts.accounts.is_empty()}));
        };
        Ok(account.summary(self.preferences()?.get(&account.identity())))
    }

    fn account_list(&self) -> Result<Value> {
        let accounts = self.read_accounts()?;
        let profiles = self.preferences()?;
        let rows: Vec<_> = accounts
            .accounts
            .iter()
            .map(|account| account.summary(profiles.get(&account.identity())))
            .collect();
        Ok(json!({"active_id":accounts.active_id,"accounts":rows}))
    }

    fn switch_account(&self, params: &Value) -> Result<Value> {
        let id = params["id"].as_str().ok_or("communityAccountMissing")?;
        let mut accounts = self.read_accounts()?;
        if accounts.get(id).ok_or("communityAccountMissing")?.expired {
            return Err("communityExpired");
        }
        if accounts.active_id.as_deref() != Some(id) {
            accounts.active_id = Some(id.into());
            self.write_accounts(&accounts)?;
            self.invalidate_relay(false);
            self.oauth.lock().map_err(|_| "communityRequest")?.take();
        }
        self.active_summary(&accounts)
    }

    fn remove_account(&self, params: &Value) -> Result<Value> {
        let mut accounts = self.read_accounts()?;
        let Some(id) = params["id"]
            .as_str()
            .or(accounts.active_id.as_deref())
            .map(str::to_owned)
        else {
            return self.active_summary(&accounts);
        };
        let was_active = accounts.active_id.as_deref() == Some(&id);
        accounts.accounts.retain(|account| account.account_id != id);
        if was_active {
            accounts.active_id = None;
        }
        self.write_accounts(&accounts)?;
        if was_active {
            self.invalidate_relay(false);
        }
        let mut pending = self.oauth.lock().map_err(|_| "communityRequest")?;
        if was_active
            || pending
                .as_ref()
                .is_some_and(|pending| pending.account_id.as_deref() == Some(&id))
        {
            pending.take();
        }
        self.active_summary(&accounts)
    }

    fn expire_active(&self) -> Result<Value> {
        let mut accounts = self.read_accounts()?;
        if let Some(account) = accounts
            .accounts
            .iter_mut()
            .find(|account| Some(&account.account_id) == accounts.active_id.as_ref())
        {
            account.cookies.clear();
            account.key.clear();
            account.models.clear();
            account.stats = Value::Null;
            account.expired = true;
            self.write_accounts(&accounts)?;
            self.invalidate_relay(false);
        }
        self.active_summary(&accounts)
    }

    pub(crate) fn legacy_account_id(&self) -> Result<Option<String>> {
        Ok(self
            .read_accounts()?
            .accounts
            .into_iter()
            .find(|account| account.migrated_legacy)
            .map(|account| account.account_id))
    }
}

impl Session {
    fn scope_id(&self) -> String {
        use sha2::{Digest, Sha256};
        format!(
            "{:x}",
            Sha256::digest(format!("vesper:community:{}", self.identity()))
        )
    }

    fn same_identity(&self, other: &Self) -> bool {
        match (self.uid, other.uid) {
            (Some(left), Some(right)) => left == right,
            _ => self.username.to_lowercase() == other.username.to_lowercase(),
        }
    }

    fn summary(&self, preferences: Option<&Preferences>) -> Value {
        json!({"connected":!self.expired, "expired":self.expired, "account_id":self.account_id,
            "username":self.username, "migrated_legacy":self.migrated_legacy,
            "display_name":preferences.map(|prefs| prefs.display_name.as_str()).unwrap_or_default(),
            "default_model":preferences.map(|prefs| prefs.default_model.as_str()).unwrap_or_default()})
    }

    fn identity(&self) -> String {
        self.uid
            .map(|uid| format!("id:{uid}"))
            .unwrap_or_else(|| format!("name:{}", self.username.to_lowercase()))
    }
}

fn decoded_data(body: &Value) -> Value {
    match &body["data"] {
        Value::String(text) => serde_json::from_str(text).unwrap_or(Value::Null),
        Value::Null => body.clone(),
        other => other.clone(),
    }
}

pub(crate) fn protected_write(path: &Path, value: &impl Serialize) -> Result<()> {
    let bytes = serde_json::to_vec(value).map_err(|_| "communityStore")?;
    let encrypted = crypt(&bytes, true)?;
    let directory = path.parent().unwrap_or(Path::new("."));
    let mut temp = tempfile::NamedTempFile::new_in(directory).map_err(|_| "communityStore")?;
    temp.write_all(&encrypted).map_err(|_| "communityStore")?;
    temp.as_file().sync_all().map_err(|_| "communityStore")?;
    temp.persist(path).map_err(|_| "communityStore")?;
    Ok(())
}

async fn read_response(mut response: Response) -> Result<Value> {
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| "communityNetwork")? {
        if body.len() + chunk.len() > MAX_RESPONSE {
            return Err("communityProtocol");
        }
        body.extend_from_slice(&chunk);
    }
    if body.starts_with(&[0xff, 0xfe]) || body.starts_with(&[0xfe, 0xff]) {
        let little = body[0] == 0xff;
        if body.len() % 2 != 0 {
            return Err("communityProtocol");
        }
        let words = body[2..]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|p| {
                if little {
                    u16::from_le_bytes([p[0], p[1]])
                } else {
                    u16::from_be_bytes([p[0], p[1]])
                }
            })
            .collect::<Vec<_>>();
        let text = String::from_utf16(&words).map_err(|_| "communityProtocol")?;
        return serde_json::from_str(&text).map_err(|_| "communityProtocol");
    }
    serde_json::from_slice(body.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(&body))
        .map_err(|_| "communityProtocol")
}

fn as_flag(value: &Value) -> Option<bool> {
    match value {
        Value::Bool(value) => Some(*value),
        Value::Number(value) => match value.as_i64()? {
            0 => Some(false),
            1 => Some(true),
            _ => None,
        },
        Value::String(value) => match value.trim().to_ascii_lowercase().as_str() {
            "false" | "0" => Some(false),
            "true" | "1" => Some(true),
            _ => None,
        },
        _ => None,
    }
}

fn number(value: &Value) -> Option<u64> {
    value
        .as_u64()
        .or_else(|| value.as_str()?.trim().parse().ok())
}

fn success(body: &Value) -> bool {
    if let Some(explicit) = as_flag(&body["success"]) {
        return explicit;
    }
    matches!(number(&body["code"]), Some(0 | 200))
        || number(&body["status"]) == Some(0)
        || matches!(body["status"].as_str(), Some("ok" | "success"))
}

fn failed(body: &Value) -> bool {
    as_flag(&body["success"]) == Some(false)
}

fn expired(body: &Value) -> bool {
    as_flag(&body["logged_in"]) == Some(false)
        || [&body["code"], &body["status"]]
            .into_iter()
            .any(|value| number(value) == Some(401))
        || ["code", "status", "error", "err", "message", "msg"]
            .iter()
            .any(|field| {
                body[*field].as_str().is_some_and(|value| {
                    matches!(
                        value.trim(),
                        "not_login"
                            | "not_logged_in"
                            | "unauthorized"
                            | "login_expired"
                            | "未登录"
                            | "请先登录"
                            | "登录已过期"
                            | "登录过期"
                    )
                })
            })
}

fn checkin_acknowledged(body: &Value) -> bool {
    as_flag(&body["checked_today"]) == Some(true)
        || ["msg", "message"].iter().any(|field| {
            body[*field].as_str().is_some_and(|message| {
                matches!(
                    message.trim().trim_end_matches(['。', '！', '!', '.']),
                    "已签到"
                        | "今日已签到"
                        | "今天已签到"
                        | "今日已经签到"
                        | "今天已经签到"
                        | "签到成功"
                        | "已领取"
                        | "already_checked_in"
                )
            })
        })
}

fn update_checkin_stats(stats: &mut Value, body: &Value, data: &Value) {
    let sources = [&data["checkin"], data, &body["checkin"], body];
    if let Some(checked) = sources
        .iter()
        .find_map(|source| as_flag(&source["checked_today"]))
    {
        stats["checked_today"] = json!(checked);
    }
    for key in ["continuous_days", "total_days", "points"] {
        if let Some(value) = sources.iter().find_map(|source| {
            let value = &source[key];
            value
                .as_number()
                .cloned()
                .or_else(|| value.as_str()?.trim().parse().ok())
        }) {
            stats[key] = Value::Number(value);
        }
    }
}

pub(crate) fn crypt(bytes: &[u8], encrypt: bool) -> Result<Vec<u8>> {
    let input = CRYPT_INTEGER_BLOB {
        cbData: bytes.len().try_into().map_err(|_| "communityStore")?,
        pbData: bytes.as_ptr().cast_mut(),
    };
    let mut output = CRYPT_INTEGER_BLOB::default();
    let result = unsafe {
        if encrypt {
            CryptProtectData(
                &input,
                PCWSTR::null(),
                None,
                None,
                None,
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        } else {
            CryptUnprotectData(
                &input,
                None,
                None,
                None,
                None,
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        }
    };
    result.map_err(|_| "communityStore")?;
    if output.pbData.is_null() {
        return Err("communityStore");
    }
    // DPAPI transfers an allocation owned by LocalFree.
    let bytes = unsafe {
        let bytes = std::slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec();
        let _ = LocalFree(Some(HLOCAL(output.pbData.cast())));
        bytes
    };
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use axum::{
        extract::Form,
        routing::{get, post},
        Json, Router,
    };

    use super::*;

    #[tokio::test]
    async fn account_vault_migrates_legacy_and_switches_cookies_and_preferences() {
        let router = Router::new()
            .route(
                "/api/auth.asp",
                post(|Form(form): Form<BTreeMap<String, String>>| async move {
                    let user = &form["username"];
                    let uid = if user == "first" { 101 } else { 202 };
                    (
                        [(
                            header::SET_COOKIE,
                            format!("fixture={user}; Path=/; HttpOnly"),
                        )],
                        Json(json!({"success":true,"user":{"id":uid}})),
                    )
                }),
            )
            .route(
                "/api/user.asp",
                get(|headers: header::HeaderMap| async move {
                    let first = headers[header::COOKIE] == "fixture=first";
                    Json(json!({"success":true,"points":if first {11} else {22}}))
                }),
            );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = Url::parse(&format!("http://{}/", listener.local_addr().unwrap())).unwrap();
        let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
        let data = tempfile::tempdir().unwrap();
        let mut account = Community::new(data.path().into()).unwrap();
        account.test_site(base.clone());
        let login = |name| json!({"username":name,"password":"fixture-only"});
        account
            .dispatch("community.login", login("first"))
            .await
            .unwrap();
        let old = account.load().unwrap().unwrap();
        protected_write(&account.file, &old).unwrap();
        let legacy = account.status().unwrap()["account_id"].clone();
        assert_eq!(legacy, old.account_id);
        assert_eq!(account.status().unwrap()["migrated_legacy"], true);
        account
            .dispatch(
                "community.saveProfile",
                json!({
                    "display_name":"Saved first name","default_model":"","instructions":"First only"
                }),
            )
            .await
            .unwrap();
        let second = account
            .dispatch("community.login", login("second"))
            .await
            .unwrap()["account_id"]
            .clone();
        let list = account
            .dispatch("community.accounts", Value::Null)
            .await
            .unwrap();
        assert_eq!(list["accounts"].as_array().unwrap().len(), 2);
        assert!(!list.to_string().contains("cookie"));
        assert!(!list.to_string().contains("fixture-only"));
        assert_eq!(list["accounts"][0]["display_name"], "Saved first name");
        account
            .dispatch("community.refresh", json!({"account_id":second}))
            .await
            .unwrap();
        assert_eq!(account.profile().unwrap()["stats"]["points"], 22);
        account
            .dispatch("community.switch", json!({"id":legacy}))
            .await
            .unwrap();
        assert_eq!(
            account.profile().unwrap()["preferences"]["instructions"],
            "First only"
        );
        assert_eq!(
            account
                .dispatch("community.refresh", json!({"account_id":second}))
                .await
                .unwrap_err(),
            "communityAccountChanged"
        );
        account
            .dispatch("community.refresh", Value::Null)
            .await
            .unwrap();
        assert_eq!(account.profile().unwrap()["stats"]["points"], 11);
        assert_eq!(
            account
                .dispatch(
                    "community.login",
                    json!({
                        "username":"second","password":"fixture-only","account_id":legacy
                    })
                )
                .await
                .unwrap_err(),
            "communityAccountMismatch"
        );
        let mut resumed = Community::new(data.path().into()).unwrap();
        resumed.test_site(base);
        assert_eq!(resumed.status().unwrap()["account_id"], legacy);
        resumed
            .dispatch("community.logout", json!({"id":second}))
            .await
            .unwrap();
        assert_eq!(
            resumed.account_list().unwrap()["accounts"]
                .as_array()
                .unwrap()
                .len(),
            1
        );
        assert_eq!(resumed.status().unwrap()["account_id"], legacy);
        resumed
            .dispatch("community.logout", json!({"id":legacy}))
            .await
            .unwrap();
        assert_eq!(resumed.status().unwrap()["connected"], false);
        let again = resumed
            .dispatch("community.login", login("first"))
            .await
            .unwrap();
        assert_eq!(again["account_id"], legacy);
        assert_eq!(again["display_name"], "Saved first name");
        assert_eq!(
            resumed.account_list().unwrap()["accounts"]
                .as_array()
                .unwrap()
                .len(),
            1
        );
        server.abort();
    }

    #[tokio::test]
    async fn oauth_validates_state_and_pkce_before_storing_the_account() {
        use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
        use sha2::{Digest, Sha256};

        let expected = Arc::new(Mutex::new(String::new()));
        let challenge = expected.clone();
        let router = Router::new().route(
            "/token",
            post(move |Form(fields): Form<BTreeMap<String, String>>| async move {
                assert_eq!(fields["grant_type"], "authorization_code");
                assert_eq!(fields["client_id"], "desktop-fixture");
                assert_eq!(fields["code"], "synthetic-code");
                assert!(fields["redirect_uri"].starts_with("http://127.0.0.1:"));
                assert_eq!(
                    *challenge.lock().unwrap(),
                    URL_SAFE_NO_PAD.encode(Sha256::digest(fields["code_verifier"].as_bytes()))
                );
                (
                    [(header::SET_COOKIE, "fixture=synthetic; Path=/; HttpOnly")],
                    Json(json!({"access_token":"test-only","user":{"username":"Fixture OAuth","id":42}})),
                )
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = Url::parse(&format!("http://{}/", listener.local_addr().unwrap())).unwrap();
        let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("community-oauth.toml"),
            "[community]\nclient_id='desktop-fixture'\nauthorization_path='/authorize'\ntoken_path='/token'\n").unwrap();
        let mut account = Community::new(dir.path().into()).unwrap();
        account.test_site(base);
        let mut authorize = None;
        let attempt = account
            .oauth_registrations()
            .begin("community", &account.base, |url| {
                authorize = Some(url.clone());
                Ok(())
            })
            .await
            .unwrap();
        let id = attempt.id.clone();
        account.oauth.lock().unwrap().replace(PendingAuth {
            attempt,
            account_id: None,
        });
        let params = json!({"id":id});
        let query: BTreeMap<_, _> = authorize.unwrap().query_pairs().into_owned().collect();
        assert_eq!(query["code_challenge_method"], "S256");
        *expected.lock().unwrap() = query["code_challenge"].clone();
        let mut callback = Url::parse(&query["redirect_uri"]).unwrap();
        callback
            .query_pairs_mut()
            .append_pair("code", "synthetic-code")
            .append_pair("state", "incorrect");
        assert_eq!(
            account
                .client
                .get(callback.clone())
                .send()
                .await
                .unwrap()
                .status(),
            StatusCode::BAD_REQUEST
        );
        assert_eq!(
            account
                .dispatch("community.oauth.poll", params.clone())
                .await
                .unwrap()["pending"],
            true
        );
        callback
            .query_pairs_mut()
            .clear()
            .append_pair("code", "synthetic-code")
            .append_pair("state", &query["state"]);
        assert_eq!(
            account.client.get(callback).send().await.unwrap().status(),
            StatusCode::OK
        );
        let result = account
            .dispatch("community.oauth.poll", params.clone())
            .await
            .unwrap();
        assert_eq!(result["username"], "Fixture OAuth");
        assert_eq!(result["connected"], true);
        assert!(result.get("access_token").is_none());
        assert!(!fs::read(&account.file)
            .unwrap()
            .windows(9)
            .any(|window| window == b"synthetic"));
        assert_eq!(
            account
                .dispatch("community.oauth.poll", params)
                .await
                .unwrap_err(),
            "communityOAuthTimeout"
        );
        server.abort();
    }

    #[tokio::test]
    async fn accepts_legacy_checkin_envelopes_and_rotates_only_the_active_cookie() {
        let router = Router::new()
            .route("/api/auth.asp", post(|Form(fields): Form<BTreeMap<String, String>>| async move {
                let username = &fields["username"];
                let cookie = format!("session={username}; HttpOnly; Path=/");
                let profile = json!({"user":{"username":username.to_uppercase(),"user_id":"82"},
                    "user_group":"member","points":"11"});
                let payload = if username == "rejected" {
                    json!({"success":false,"code":200})
                } else {
                    json!({"code":"200","data":profile.to_string()})
                };
                ([(header::SET_COOKIE, cookie)], Json(payload))
            }))
            .route("/api/user.asp", get(|headers: header::HeaderMap| async move {
                if headers[header::COOKIE] == "session=alpha" {
                    ([(header::SET_COOKIE, "session=rotated; HttpOnly; Path=/api")],
                        Json(json!({"status":"ok","data":json!({"checkin":{
                            "checked_today":"0","continuous_days":"2","total_days":7,"points":"13"
                        }}).to_string()})))
                } else {
                    assert_eq!(headers[header::COOKIE], "session=rotated");
                    ([(header::SET_COOKIE, "irrelevant=unused; Path=/")],
                        Json(json!({"data":json!({"logged_in":"0","code":"401"}).to_string()})))
                }
            }).post(|headers: header::HeaderMap, Form(fields): Form<BTreeMap<String,String>>| async move {
                assert_eq!(fields["a"], "checkin");
                assert_eq!(headers[header::COOKIE], "session=rotated");
                Json(json!({"success":false,"msg":"今天已签到！","data":{"points":"14.5"}}))
            }));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = Url::parse(&format!("http://{}/", listener.local_addr().unwrap())).unwrap();
        let serving = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
        let dir = tempfile::tempdir().unwrap();
        let mut client = Community::new(dir.path().into()).unwrap();
        client.base = base;

        let sign_in = |username| {
            client.dispatch(
                "community.login",
                json!({"username":username,"password":"test"}),
            )
        };
        assert_eq!(sign_in("rejected").await, Err("communityRejected"));
        let signed_in = sign_in("alpha").await.unwrap();
        assert_eq!(signed_in["username"], "ALPHA");
        let initial = client.profile().unwrap();
        assert_eq!(initial["uid"], 82);
        assert_eq!(initial["group"], "member");
        assert_eq!(initial["stats"]["points"], 11);
        assert!(initial["verified_at"].is_string());
        assert!(client
            .dispatch("community.refresh", json!({"account_id":"wrong"}))
            .await
            .is_err());
        let refreshed = client
            .dispatch("community.refresh", Value::Null)
            .await
            .unwrap();
        assert_eq!(refreshed["account_id"], signed_in["account_id"]);
        assert_eq!(
            client.profile().unwrap()["stats"],
            json!({"checked_today":false,"continuous_days":2,"total_days":7,"points":13})
        );
        client
            .dispatch("community.checkin", Value::Null)
            .await
            .unwrap();
        assert_eq!(
            client.profile().unwrap()["stats"],
            json!({"checked_today":true,"continuous_days":2,"total_days":7,"points":14.5})
        );
        assert_eq!(
            client
                .dispatch("community.refresh", Value::Null)
                .await
                .unwrap()["expired"],
            true
        );
        assert!(client
            .read_accounts()
            .unwrap()
            .active()
            .unwrap()
            .cookies
            .is_empty());
        serving.abort();
    }

    #[tokio::test]
    async fn sign_in_persists_only_a_protected_session_and_refresh_expires_it() {
        let router = Router::new()
            .route(
                "/api/auth.asp",
                post(|Form(fields): Form<BTreeMap<String, String>>| async move {
                    assert_eq!(fields.get("a").map(String::as_str), Some("login"));
                    assert_eq!(
                        fields.get("password").map(String::as_str),
                        Some("synthetic input")
                    );
                    if fields.get("username").map(String::as_str) == Some("rejected") {
                        return ([(header::SET_COOKIE, "")], Json(json!({"success":false})));
                    }
                    (
                        [(
                            header::SET_COOKIE,
                            "session=synthetic-value; HttpOnly; Path=/",
                        )],
                        Json(json!({"success":true,"data":{"agent_api_key":"ignored-field"}})),
                    )
                }),
            )
            .route(
                "/api/user.asp",
                get(|headers: header::HeaderMap| async move {
                    assert_eq!(headers[header::COOKIE], "session=synthetic-value");
                    Json(json!({"success":false,"message":"请先登录","data":null}))
                }),
            );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = Url::parse(&format!("http://{}/", listener.local_addr().unwrap())).unwrap();
        let serving = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });

        let dir = tempfile::tempdir().unwrap();
        let mut client = Community::new(dir.path().into()).unwrap();
        client.base = base.clone();
        let rejected = client
            .dispatch(
                "community.login",
                json!({"username":"rejected","password":"synthetic input"}),
            )
            .await;
        assert_eq!(rejected, Err("communityRejected"));
        let input = json!({"username":"fictional-account","password":"synthetic input"});
        let signed_in = client
            .dispatch("community.login", input.clone())
            .await
            .unwrap();
        assert_eq!(signed_in["connected"], true);
        assert_eq!(signed_in["username"], "fictional-account");
        let encrypted = fs::read(&client.file).unwrap();
        assert!(!encrypted
            .windows(15)
            .any(|chunk| chunk == b"synthetic-value"));
        assert!(!encrypted
            .windows(15)
            .any(|chunk| chunk == b"synthetic input"));
        assert!(!encrypted.windows(13).any(|chunk| chunk == b"ignored-field"));

        let mut resumed = Community::new(dir.path().into()).unwrap();
        resumed.base = base;
        assert_eq!(
            resumed
                .dispatch("community.status", Value::Null)
                .await
                .unwrap(),
            signed_in
        );
        let expired = resumed
            .dispatch("community.refresh", Value::Null)
            .await
            .unwrap();
        assert_eq!(expired["connected"], false);
        assert_eq!(expired["expired"], true);
        assert_eq!(expired["account_id"], signed_in["account_id"]);
        assert!(resumed
            .read_accounts()
            .unwrap()
            .active()
            .unwrap()
            .cookies
            .is_empty());

        resumed.dispatch("community.login", input).await.unwrap();
        assert_eq!(
            resumed
                .dispatch("community.logout", Value::Null)
                .await
                .unwrap(),
            json!({"connected":false,"has_accounts":false})
        );
        assert!(!resumed.file.exists());
        serving.abort();
    }
}
