//! 実際に Twitch へアクセスするテスト。ふだんは実行されない。
//!
//! ```sh
//! TWITCH_CLIENT_ID=... TWITCH_CLIENT_SECRET=... TWITCH_TEST_VOD=https://www.twitch.tv/videos/... \
//!     cargo test --test network -- --ignored
//! ```

use twitch_downloader::{Client, ClipRange};

fn env(name: &str) -> String {
    std::env::var(name).unwrap_or_else(|_| panic!("{name} is not set"))
}

fn client() -> Client {
    Client::new(env("TWITCH_CLIENT_ID"), &env("TWITCH_CLIENT_SECRET")).unwrap()
}

/// サムネイルから組み立てた URL と、配信サーバーに問い合わせて得た URL は、同じプレイリストを指す。
#[test]
#[ignore = "accesses Twitch"]
fn both_ways_of_finding_the_playlist_agree() {
    let client = client();
    let vod = client.vod(&env("TWITCH_TEST_VOD")).unwrap();

    let from_thumbnail = client.playlist(&vod).unwrap();
    let from_usher = client.playlist_from_usher(&vod.id).unwrap();

    let range = ClipRange::with_duration(0, 30);
    assert_eq!(
        from_thumbnail.segments(range).unwrap(),
        from_usher.segments(range).unwrap()
    );
    assert!(!from_usher.segments(range).unwrap().is_empty());
}

#[test]
#[ignore = "accesses Twitch"]
fn video_starts_at_a_segment_boundary_before_the_range() {
    let client = client();
    let vod = client.vod(&env("TWITCH_TEST_VOD")).unwrap();
    let playlist = client.playlist(&vod).unwrap();

    let range = ClipRange::with_duration(15, 5);
    let mut data = Vec::new();
    let video = client
        .download_video(&playlist, range, &mut data, |_, _| {})
        .unwrap();

    assert!(
        video.start <= 15.0 && 20.0 <= video.start + video.duration,
        "{video:?}"
    );
    assert_eq!(video.bytes, data.len() as u64);
    // MPEG-TS のパケットは 188 バイトで、同期バイト 0x47 から始まる。
    assert_eq!(data[0], 0x47);
    assert_eq!(data.len() % 188, 0);
}

#[test]
#[ignore = "accesses Twitch"]
fn deleted_vod_is_an_error() {
    assert!(client().vod("1").is_err());
}
