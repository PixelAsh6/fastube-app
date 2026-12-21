//! Live probe: home feed, then an album page, then the next queue.
use fastube_ytm::{WebClient, album, home, next};

#[tokio::main]
async fn main() -> fastube_ytm::Result<()> {
    let client = WebClient::new_bootstrapped().await?;
    let shelves = home(&client).await?;
    println!("home shelves: {}", shelves.len());
    for s in shelves.iter().take(6) {
        println!(
            "  [{}] {} ({} items)",
            s.browse_id.as_deref().unwrap_or("-"),
            s.title,
            s.items.len()
        );
    }
    let album_id = shelves
        .iter()
        .flat_map(|s| s.items.iter())
        .find(|c| {
            c.browse_id
                .as_deref()
                .is_some_and(|b| b.starts_with("MPREb"))
        })
        .and_then(|c| c.browse_id.clone())
        .unwrap_or_else(|| "MPREb_DJmJ8rl9ynG".to_string()); // recorded fallback
    let a = album(&client, &album_id).await?;
    println!(
        "album: {} - {} ({:?}) tracks={}",
        a.title,
        a.artist,
        a.year,
        a.tracks.len()
    );
    if let Some(t) = a.tracks.first() {
        println!("  first track: {} vid={:?}", t.title, t.video_id);
    }
    if let Some(vid) = a.tracks.first().and_then(|t| t.video_id.clone()) {
        let q = next(&client, &vid, None).await?;
        println!(
            "queue for {}: {} items, selected: {:?}",
            vid,
            q.len(),
            q.iter().find(|i| i.selected).map(|i| &i.title)
        );
    }
    Ok(())
}
