use cookie_store::{CookieStore, RawCookie};
use serde::Deserialize;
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

const BASE: &str = "https://substack.com/api/v1";
const USER_AGENT: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/130.0 Safari/537.36";

struct Client {
    agent: ureq::Agent,
    cookies: CookieStore,
    last_request: Option<Instant>,
}

impl Client {
    fn new() -> Self {
        let tls = ureq::tls::TlsConfig::builder()
            .unversioned_rustls_crypto_provider(Arc::new(rustls_rustcrypto::provider()))
            .build();
        let agent = ureq::Agent::config_builder()
            .tls_config(tls)
            .http_status_as_error(false)
            .max_redirects(0)
            .timeout_global(Some(Duration::from_secs(20)))
            .build()
            .into();
        Self {
            agent,
            cookies: CookieStore::default(),
            last_request: None,
        }
    }

    fn request(&mut self, route: &str, payload: Option<&Value>) -> Result<Value, String> {
        let url = Url::parse(&format!("{BASE}/{route}")).map_err(|_| "Invalid Substack URL.")?;
        for retry_delay in [2, 4, 8, 16, 0] {
            if let Some(last) = self.last_request {
                thread::sleep(Duration::from_millis(250).saturating_sub(last.elapsed()));
            }
            self.last_request = Some(Instant::now());
            let cookie = self
                .cookies
                .get_request_values(&url)
                .map(|(name, value)| format!("{name}={value}"))
                .collect::<Vec<_>>()
                .join("; ");
            let mut request = ureq::http::Request::builder()
                .uri(url.as_str())
                .method(if payload.is_some() { "POST" } else { "GET" })
                .header("User-Agent", USER_AGENT)
                .header("Accept", "application/json");
            if !cookie.is_empty() {
                request = request.header("Cookie", cookie);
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
            let mut response = self.agent.run(request).map_err(|error| {
                format!("{}: {error}", route.split('?').next().unwrap_or(route))
            })?;
            let received = response
                .headers()
                .get_all("set-cookie")
                .iter()
                .filter_map(|value| value.to_str().ok())
                .filter_map(|value| RawCookie::parse(value.to_owned()).ok());
            self.cookies.store_response_cookies(received, &url);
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

    fn save_session(&self) -> Result<(), Box<dyn std::error::Error>> {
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

fn input() -> io::Result<String> {
    let mut line = String::new();
    if io::stdin().read_line(&mut line)? == 0 {
        return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "input closed"));
    }
    Ok(line.trim().to_owned())
}

#[derive(Deserialize)]
struct InboxPost {
    title: Option<String>,
}

fn run() -> Result<(), Box<dyn std::error::Error>> {
    let mut client = Client::new();
    if std::env::args().any(|arg| arg == "--check-network") {
        client.request("am_i_logged_in", None)?;
        println!("Substack TLS and JSON work.");
        return Ok(());
    }

    eprintln!("Enter the Substack email on standard input.");
    let email = input()?;
    if !email.contains('@') {
        return Err("Enter a valid email address.".into());
    }
    let response = client.request("email-login", Some(&json!({
        "email": email, "redirect": "/", "for_pub": "", "can_create_user": false, "captcha_response": null,
    })))?;
    if response.get("mfa_required").and_then(Value::as_bool) == Some(true) {
        return Err("Substack requires a second authentication factor.".into());
    }
    if response.get("type").and_then(Value::as_str) == Some("login_guard_challenge") {
        return Err("Substack returned login_guard_challenge.".into());
    }
    match response.get("verification_code").and_then(Value::as_str) {
        Some("optional") => eprintln!("Substack offered a verification code."),
        _ => eprintln!("Substack accepted the request without the expected code indicator."),
    }
    eprintln!("Enter the six-digit code on standard input.");
    let code = input()?;
    if code.len() != 6 || !code.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err("Enter six digits.".into());
    }
    client.request("email-otp-login/complete", Some(&json!({
        "code": code, "email": email, "redirect": "/", "for_pub": "", "island_magic_signin": false,
    })))?;
    let session = client.request("am_i_logged_in", None)?;
    if session.get("loggedIn").and_then(Value::as_bool) != Some(true) {
        return Err("Substack did not confirm the session.".into());
    }
    client.save_session()?;
    println!("Substack confirmed the session. The cookie jar is on the Kindle.");
    let mut inbox = client.request("inbox/top?inboxType=inbox&surface=inbox_all&limit=20", None)?;
    let result = inbox.get_mut("result").filter(|value| value.is_object());
    let posts = if let Some(result) = result {
        result.get_mut("posts")
    } else {
        inbox.get_mut("posts")
    }
    .map(Value::take)
    .ok_or("The Inbox response did not include posts.")?;
    let posts: Vec<InboxPost> = match posts {
        Value::Array(_) => serde_json::from_value(posts)?,
        Value::Object(map) => map
            .into_values()
            .map(serde_json::from_value)
            .collect::<Result<_, _>>()?,
        _ => return Err("The Inbox response used an unknown format.".into()),
    };
    let mut count = 0;
    for title in posts.into_iter().filter_map(|post| post.title).take(3) {
        count += 1;
        println!("{}", title.replace(['\n', '\r'], " "));
    }
    println!("Inbox returned {count} sample titles.");
    Ok(())
}

fn main() -> std::process::ExitCode {
    if let Err(error) = run() {
        eprintln!("{error}");
        return std::process::ExitCode::FAILURE;
    }
    std::process::ExitCode::SUCCESS
}
