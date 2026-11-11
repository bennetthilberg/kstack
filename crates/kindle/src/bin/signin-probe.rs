use kstack_kindle::api::Client;
use serde::Deserialize;
use serde_json::{Value, json};
use std::io;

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

    if std::env::args().any(|arg| arg == "--check-public") {
        use kstack_core::{content::Article, feed::Feed, model::Tab};
        let response =
            client.request("inbox/top?inboxType=inbox&surface=inbox_all&limit=20", None)?;
        let feed = Feed::parse(&response, Tab::Inbox, true)?;
        let first = feed
            .items
            .first()
            .ok_or("The public Inbox did not contain a post.")?;
        let post = client.request(&format!("posts/by-id/{}", first.id), None)?;
        let article =
            Article::from_response(&post).ok_or("The post response did not contain an article.")?;
        println!(
            "Parsed {} public Inbox rows and {} article blocks.",
            feed.items.len(),
            article.blocks.len()
        );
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
