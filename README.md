# twitch-downloader-rs

Twitch の VOD の映像・コメント・エモートをダウンロードする Rust のライブラリと、小さなコマンドラインツール。
[twitch-downloader4j](https://github.com/pithos-day/twitch-downloader4j) の移植。

## ライブラリとして使う

crates.io には公開していないので、Git リポジトリを直接指定する。

```toml
[dependencies]
twitch-downloader = { git = "https://github.com/pithos-day/twitch-downloader-rs" }
```

```rust
use twitch_downloader::{Client, ClipRange};

fn main() -> twitch_downloader::Result<()> {
    let client = Client::new("client id", "client secret")?;
    let vod = client.vod("https://www.twitch.tv/videos/123456789")?;

    // 1:00:00 から 2 分間
    let range = ClipRange::with_duration(3600, 120);
    range.validate(&vod)?;

    let playlist = client.playlist(&vod)?;
    let video = client.download_video(&playlist, range, std::fs::File::create("dvr.ts")?, |_, _| {})?;
    println!("映像は VOD の {} 秒の位置から始まる", video.start);

    let comments = client.comments(&vod.id, range, |_| {})?;
    twitch_downloader::comment::write_json(std::fs::File::create("comments.json")?, &comments)?;
    Ok(())
}
```

クライアント ID とシークレットは [Twitch Developer Console](https://dev.twitch.tv/console/apps) でアプリケーションを登録して取得する。

映像はセグメント単位でしかダウンロードできないので、指定した区間より少し前から始まる。
コメントの位置 (`content_offset_seconds`) と映像を合わせるときは、`download_video` が返す `start` を使う。

## コマンドラインツール

```sh
cargo install --git https://github.com/pithos-day/twitch-downloader-rs --features cli

export TWITCH_CLIENT_ID=...
export TWITCH_CLIENT_SECRET=...
twitch-downloader https://www.twitch.tv/videos/123456789 --start 1h --duration 2m -o out
```

`out/` に `dvr.ts` (映像)、`comments.json` (コメント)、`emotes/` (エモートの画像) を書く。
`comments.json` の形式は twitch-downloader4j と同じ。

## テスト

```sh
cargo test
# 実際に Twitch へアクセスするテスト
TWITCH_CLIENT_ID=... TWITCH_CLIENT_SECRET=... TWITCH_TEST_VOD=https://www.twitch.tv/videos/... \
    cargo test --test network -- --ignored
```

## ライセンス

[MIT](LICENSE)
