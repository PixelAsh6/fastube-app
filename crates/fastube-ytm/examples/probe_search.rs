//! Live probe for search parsing.
use fastube_ytm::{WebClient, search};

#[tokio::main]
async fn main() -> fastube_ytm::Result<()> {
    let client = WebClient::new_bootstrapped().await?;
    let q = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "streetlights faure flux".into());
    let r = search(&client, &q).await?;
    println!("top: {:?}", r.top.as_ref().map(|c| &c.title));
    println!("songs: {}", r.songs.len());
    for c in r.songs.iter().take(3) {
        println!(
            "  song: {} | {} | vid={:?} album={:?}",
            c.title, c.subtitle, c.video_id, c.browse_id
        );
    }
    println!(
        "videos: {} albums: {} artists: {} playlists: {}",
        r.videos.len(),
        r.albums.len(),
        r.artists.len(),
        r.playlists.len()
    );
    let s = fastube_ytm::suggestions(&client, "street").await?;
    println!("suggestions: {}", s.len());
    for x in s.iter().take(3) {
        println!("  {}", x.text);
    }
    Ok(())
}
