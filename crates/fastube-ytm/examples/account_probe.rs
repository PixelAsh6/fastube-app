//! Live probe: signed-in account features through the vendored client.
//! Every write is reversible (like then unlike, create then delete).
//! Run: cargo run -p fastube-ytm --example account_probe

use std::path::PathBuf;

use fastube_ytm::{BrowserAuth, Privacy, YTMusicClient};

#[tokio::main]
async fn main() -> fastube_ytm::Result<()> {
    let appdata = std::env::var("APPDATA").unwrap_or_default();
    let auth = BrowserAuth::from_file("cookies.json")
        .or_else(|_| BrowserAuth::from_file(PathBuf::from(appdata).join("fastube/cookies.json")))
        .map_err(|_| fastube_ytm::Error::Protocol("no cookies.json found".into()))?;
    let client = YTMusicClient::builder().with_browser_auth(auth).build()?;

    // read: library playlists
    let playlists = client.get_library_playlists(Some(5)).await?;
    println!(
        "library playlists: {} ({})",
        playlists.len(),
        playlists
            .iter()
            .map(|p| p.title.as_str())
            .collect::<Vec<_>>()
            .join(", ")
    );

    // read: liked songs playlist
    let liked = client.get_liked_songs(Some(3)).await?;
    println!(
        "liked songs: {} tracks (first: {})",
        liked.tracks.len(),
        liked
            .tracks
            .first()
            .and_then(|t| t.title.clone())
            .unwrap_or_else(|| "-".into())
    );

    // write+revert: like then unlike
    let video = "dQw4w9WgXcQ";
    client.like_song(video).await?;
    println!("rated LIKE");
    client.unlike_song(video).await?;
    println!("rating reverted to INDIFFERENT");

    // write+revert: create then delete a playlist
    let created = client
        .create_playlist(
            "fastube probe",
            Some("temporary, deleted by the probe"),
            Privacy::Private,
        )
        .await?;
    println!("created playlist id={}", created.playlist_id);
    client.delete_playlist(&created.playlist_id).await?;
    println!("deleted playlist");

    println!("account probe OK");
    Ok(())
}
