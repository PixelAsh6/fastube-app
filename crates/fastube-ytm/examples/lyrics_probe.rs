//! Live probe: LRCLIB lyrics for a known track. Run:
//! cargo run -p fastube-ytm --example lyrics_probe

use fastube_ytm::{WebClient, fetch_lyrics};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let web = WebClient::new_bootstrapped().await?;

    // raw http first: is the endpoint reachable at all?
    let raw = web
        .http()
        .get(
            "https://lrclib.net/api/get?artist_name=Rick+Astley&track_name=Never+Gonna+Give+You+Up",
        )
        .header("User-Agent", "fastube/0.1 (probe)")
        .send()
        .await?;
    println!("raw status: {}", raw.status());
    let body = raw.text().await?;
    println!(
        "raw body head: {}",
        body.chars().take(300).collect::<String>()
    );

    let l = fetch_lyrics(&web, "Rick Astley", "Never Gonna Give You Up").await?;
    match &l {
        Some(l) => {
            println!(
                "parsed: synced={} lines, plain={}",
                l.synced.as_ref().map(|s| s.len()).unwrap_or(0),
                l.plain.as_ref().map(|p| p.lines().count()).unwrap_or(0)
            );
            if let Some(s) = &l.synced {
                for (t, line) in s.iter().take(3) {
                    println!("  [{t:.2}] {line}");
                }
            }
        }
        None => println!("parsed: None"),
    }

    // a romanian track from the user's mixes
    let l2 = fetch_lyrics(&web, "Oscar", "Droguri Sau Vise II").await?;
    println!("oscar track: {}", l2.is_some());
    Ok(())
}
