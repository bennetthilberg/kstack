use cookie_store::{CookieStore, RawCookie};
use serde_json::{Value, json};
use std::{
    fs::{self, OpenOptions},
    io,
    os::unix::fs::{DirBuilderExt, OpenOptionsExt},
    path::Path,
    sync::Arc,
    thread,
    time::{Duration, Instant},
};
use url::Url;

pub const BASE: &str = "https://substack.com/api/v1";
const USER_AGENT: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/130.0 Safari/537.36";

pub struct Client {
    agent: ureq::Agent,
    cookies: CookieStore,
    last_request: Option<Instant>,
    retry_delays: &'static [u64],
}

impl Default for Client {
    fn default() -> Self {
        Self::new()
    }
}

impl Client {
    pub fn load_session(&mut self) -> io::Result<bool> {
        let path = Path::new("/var/local/kstack/cookies.json");
        let file = match fs::File::open(path) {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                self.cookies = CookieStore::default();
                return Ok(false);
            }
            Err(error) => return Err(error),
        };
        self.cookies =
            cookie_store::serde::json::load(io::BufReader::new(file)).map_err(io::Error::other)?;
        Ok(true)
    }

    pub fn import_cookie(&mut self, value: &str) -> Result<(), String> {
        if value.is_empty()
            || value.len() > 8192
            || value
                .bytes()
                .any(|byte| !byte.is_ascii_graphic() || matches!(byte, b';' | b',' | b'"'))
        {
            return Err("The session cookie has an invalid format.".into());
        }
        let origin = Url::parse(BASE).expect("Substack URL");
        let cookie = RawCookie::parse(format!(
            "substack.sid={value}; Path=/; Secure; HttpOnly; Domain=substack.com"
        ))
        .map_err(|_| "The session cookie could not be read.")?;
        self.cookies
            .insert_raw(&cookie, &origin)
            .map_err(|_| "The session cookie could not be used.")?;
        Ok(())
    }

    pub fn logged_in(&mut self) -> Result<bool, String> {
        self.request("am_i_logged_in", None)
            .map(|value| value.get("loggedIn").and_then(Value::as_bool) == Some(true))
    }

    pub fn request_code(&mut self, email: &str) -> Result<(), String> {
        let response = self.request("email-login", Some(&json!({
            "email": email, "redirect": "/", "for_pub": "", "can_create_user": false, "captcha_response": null,
        })))?;
        if response.get("mfa_required").and_then(Value::as_bool) == Some(true) {
            return Err("Substack requires another sign-in step.".into());
        }
        if response.get("type").and_then(Value::as_str) == Some("login_guard_challenge") {
            return Err("Substack asked you to confirm this sign-in by email.".into());
        }
        if response
            .get("verification_code")
            .and_then(Value::as_str)
            .is_none()
        {
            return Err("Substack did not offer a code. Use laptop sign-in.".into());
        }
        Ok(())
    }

    pub fn complete_code(&mut self, email: &str, code: &str) -> Result<(), String> {
        self.request("email-otp-login/complete", Some(&json!({
            "code": code, "email": email, "redirect": "/", "for_pub": "", "island_magic_signin": false,
        })))?;
        if !self.logged_in()? {
            return Err("Substack did not confirm the session.".into());
        }
        self.save_session()
            .map_err(|_| "The Kindle could not store the Substack session.".into())
    }

    pub fn new() -> Self {
        Self::with_limits(Duration::from_secs(20), &[2, 4, 8, 16, 0])
    }

    pub fn for_search() -> Self {
        Self::with_limits(Duration::from_secs(8), &[0])
    }

    pub fn for_detail() -> Self {
        Self::with_limits(Duration::from_secs(12), &[0])
    }

    fn with_limits(timeout: Duration, retry_delays: &'static [u64]) -> Self {
        let tls = ureq::tls::TlsConfig::builder()
            .unversioned_rustls_crypto_provider(Arc::new(rustls_rustcrypto::provider()))
            .build();
        let agent = ureq::Agent::config_builder()
            .tls_config(tls)
            .http_status_as_error(false)
            .max_redirects(0)
            .timeout_global(Some(timeout))
            .build()
            .into();
        Self {
            agent,
            cookies: CookieStore::default(),
            last_request: None,
            retry_delays,
        }
    }

    pub fn image(&mut self, url: &str) -> Result<Vec<u8>, String> {
        let url = Url::parse(url).map_err(|_| "Invalid image URL.")?;
        if url.scheme() != "https"
            || !matches!(url.host(), Some(url::Host::Domain(host)) if host.contains('.') && !host.ends_with(".local"))
            || !url.username().is_empty()
            || url.password().is_some()
        {
            return Err("The image needs a public HTTPS address.".into());
        }
        self.throttle();
        let mut response = self
            .agent
            .get(url.as_str())
            .header("User-Agent", USER_AGENT)
            .call()
            .map_err(|_| "The image request failed.")?;
        if !response.status().is_success() {
            return Err("The image request failed.".into());
        }
        response
            .body_mut()
            .with_config()
            .limit(12 * 1024 * 1024)
            .read_to_vec()
            .map_err(|_| "The image could not be read.".into())
    }

    /// A GET to the owner's own server, signed with its token. It never
    /// carries the Substack cookies, which belong to Substack alone.
    pub fn bearer_json(&mut self, endpoint: &str, token: &str) -> Result<Value, String> {
        let url = Url::parse(endpoint).map_err(|_| "Invalid feed address.")?;
        if url.scheme() != "https"
            || !matches!(url.host(), Some(url::Host::Domain(host)) if host.contains('.') && !host.ends_with(".local"))
            || !url.username().is_empty()
            || url.password().is_some()
        {
            return Err("The feed needs a public HTTPS address.".into());
        }
        self.throttle();
        let mut response = self
            .agent
            .get(url.as_str())
            .header("User-Agent", "kstack")
            .header("Accept", "application/json")
            .header("Authorization", format!("Bearer {token}"))
            .call()
            .map_err(|_| "The feed request failed.")?;
        let status = response.status().as_u16();
        if !(200..300).contains(&status) {
            return Err(format!("The feed answered HTTP {status}."));
        }
        response
            .body_mut()
            .with_config()
            .limit(8 * 1024 * 1024)
            .read_json()
            .map_err(|_| "The feed sent invalid JSON.".into())
    }

    fn throttle(&mut self) {
        if let Some(last) = self.last_request {
            thread::sleep(Duration::from_millis(250).saturating_sub(last.elapsed()));
        }
        self.last_request = Some(Instant::now());
    }

    pub fn request(&mut self, route: &str, payload: Option<&Value>) -> Result<Value, String> {
        self.mutate(
            if payload.is_some() { "POST" } else { "GET" },
            route,
            payload,
        )
    }

    pub fn mutate(
        &mut self,
        method: &str,
        route: &str,
        payload: Option<&Value>,
    ) -> Result<Value, String> {
        let url = Url::parse(&format!("{BASE}/{route}")).map_err(|_| "Invalid Substack URL.")?;
        self.json(method, url, payload, true)
    }

    pub fn public_json(&mut self, endpoint: &str) -> Result<Value, String> {
        self.public_request(endpoint, true)
    }

    pub fn public_preview(&mut self, endpoint: &str) -> Result<Value, String> {
        self.public_request(endpoint, false)
    }

    fn public_request(&mut self, endpoint: &str, signed_in: bool) -> Result<Value, String> {
        let url = Url::parse(endpoint).map_err(|_| "Invalid publication URL.")?;
        if url.scheme() != "https"
            || !matches!(url.host(), Some(url::Host::Domain(host)) if host.contains('.') && !host.ends_with(".local"))
            || !url.username().is_empty()
            || url.password().is_some()
        {
            return Err("The publication needs a public HTTPS address.".into());
        }
        self.json("GET", url, None, signed_in)
    }

    fn json(
        &mut self,
        method: &str,
        url: Url,
        payload: Option<&Value>,
        signed_in: bool,
    ) -> Result<Value, String> {
        for &retry_delay in self.retry_delays {
            self.throttle();
            let mut request = ureq::http::Request::builder()
                .uri(url.as_str())
                .method(method)
                .header("User-Agent", USER_AGENT)
                .header("Accept", "application/json");
            if signed_in {
                let cookie = self
                    .cookies
                    .get_request_values(&url)
                    .map(|(name, value)| format!("{name}={value}"))
                    .collect::<Vec<_>>()
                    .join("; ");
                if !cookie.is_empty() {
                    request = request.header("Cookie", cookie);
                }
            }
            let body = if let Some(payload) = payload {
                request = request.header("Content-Type", "application/json");
                serde_json::to_vec(payload).map_err(|_| "Could not encode the request.")?
            } else {
                Vec::new()
            };
            let request = request
                .body(body)
                .map_err(|_| "Could not build the request.")?;
            let mut response = self
                .agent
                .run(request)
                .map_err(|_| "Substack request failed.")?;
            if signed_in {
                let received = response
                    .headers()
                    .get_all("set-cookie")
                    .iter()
                    .filter_map(|value| value.to_str().ok())
                    .filter_map(|value| RawCookie::parse(value.to_owned()).ok());
                self.cookies.store_response_cookies(received, &url);
            }
            let status = response.status().as_u16();
            if status == 429 && retry_delay > 0 {
                drop(response);
                thread::sleep(Duration::from_secs(retry_delay));
                continue;
            }
            let is_json = response
                .headers()
                .get("content-type")
                .and_then(|x| x.to_str().ok())
                .is_some_and(|x| x.contains("json"));
            if !is_json {
                return Err(format!("HTTP {status}, response was not JSON"));
            }
            let body: Value = response
                .body_mut()
                .with_config()
                .limit(3 * 1024 * 1024)
                .read_json()
                .map_err(|_| format!("HTTP {status}, invalid JSON"))?;
            if !(200..300).contains(&status) {
                return Err(format!("HTTP {status} ({})", error_kind(&body)));
            }
            return Ok(body);
        }
        unreachable!()
    }

    pub fn save_session(&self) -> Result<(), Box<dyn std::error::Error>> {
        let private = Path::new("/var/local/kstack");
        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(private)?;
        let temporary = private.join("cookies.json.tmp");
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&temporary)?;
        let result = (|| {
            let cookies: Vec<_> = self.cookies.iter_unexpired().collect();
            serde_json::to_writer(&mut file, &cookies)?;
            file.sync_all()?;
            fs::rename(&temporary, private.join("cookies.json"))?;
            Ok(())
        })();
        if result.is_err() {
            let _ = fs::remove_file(&temporary);
        }
        result
    }
}

fn error_kind(body: &Value) -> &'static str {
    if body.get("type").and_then(Value::as_str) == Some("login_guard_challenge") {
        "login_guard_challenge"
    } else if body.as_object().is_some_and(|fields| {
        fields
            .values()
            .filter_map(Value::as_str)
            .any(|text| text.to_ascii_lowercase().contains("captcha"))
    }) {
        "captcha required"
    } else {
        "Substack rejected the request"
    }
}
