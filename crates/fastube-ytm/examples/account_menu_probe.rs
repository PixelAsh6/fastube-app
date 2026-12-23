//! Live probe: the account switcher menu (name + avatar for the title bar).
//! Run: cargo run -p fastube-ytm --example account_menu_probe

use std::path::PathBuf;

use fastube_ytm::{BrowserAuth, WebClient, account_info};

#[tokio::main]
async fn main() -> fastube_ytm::Result<()> {
    let appdata = std::env::var("APPDATA").unwrap_or_default();
    let auth = BrowserAuth::from_file("cookies.json")
        .or_else(|_| BrowserAuth::from_file(PathBuf::from(&appdata).join("fastube/cookies.json")))
        .map_err(|_| fastube_ytm::Error::Protocol("no cookies.json found".into()))?;
    let mut web = WebClient::new_bootstrapped().await?;
    web.set_auth(auth);

    let info = account_info(&web).await?;
    println!("parsed: name={} thumb={:?}", info.name, info.thumb);
    if info.name == "Account" || info.thumb.is_none() {
        let raw = web
            .post(
                "browse",
                serde_json::json!({ "browseId": "UCEnyVeOhF5eLO2zzLbmQ17Q" }),
            )
            .await?;
        println!(
            "header keys: {:?}",
            raw["header"]
                .as_object()
                .map(|o| o.keys().collect::<Vec<_>>())
        );
        let hr = &raw["header"]["musicVisualHeaderRenderer"];
        println!(
            "visual header keys: {:?}",
            hr.as_object().map(|o| o.keys().collect::<Vec<_>>())
        );
        println!("title: {}", hr["title"]);
        println!(
            "thumbnail: {}",
            serde_json::to_string(&hr["thumbnail"]).unwrap_or_default()
        );
    }

    let info = account_info(&web).await?;
    println!("parsed: name={} thumb={:?}", info.name, info.thumb);
    Ok(())
}
