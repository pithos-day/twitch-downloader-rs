# twitch-downloader-rs

Twitch の VOD の映像・コメント・エモートをダウンロードする Rust のライブラリとコマンドラインツール。
[twitch-downloader4j](https://github.com/pithos-day/twitch-downloader4j) の移植で、`comments.json` の形式は同じ。

## インストール

必要なもの: Rust (edition 2024)、[Twitch Developer Console](https://dev.twitch.tv/console/apps) で登録したアプリケーションのクライアント ID とシークレット。

crates.io には公開していないので、ライブラリとして使うときは Git リポジトリを指定する。

```toml
[dependencies]
twitch-downloader = { git = "https://github.com/pithos-day/twitch-downloader-rs" }
```

コマンドラインツールを入れるとき:

```sh
cargo install --git https://github.com/pithos-day/twitch-downloader-rs --features cli
```

## 使い方

```sh
twitch-downloader [オプション] <VOD の URL または ID>
```

- 出力先に `dvr.ts` (映像)、`comments.json` (コメント)、`emotes/` (エモートの画像) を書く
- 位置と長さは秒 (`3600`) か `1h2m3s` の形で指定する
- 映像はセグメント単位で取得するので、`--start` より少し前から始まる。実際の開始位置を標準出力に `video_start=<秒>` で出す

- `--start`: 開始位置（既定 0）
- `--end`: 終了位置（既定 VOD の最後）。`--duration` と同時には指定できない
- `--duration`: 開始位置からの長さ
- `-o`, `--output`: 出力先のディレクトリ（既定 `.`）
- `--client-id`: クライアント ID（既定 環境変数 `TWITCH_CLIENT_ID`）
- `--client-secret`: クライアントシークレット（既定 環境変数 `TWITCH_CLIENT_SECRET`）
- `--no-video`: 映像をダウンロードしない
- `--no-comments`: コメントとエモートをダウンロードしない
- `--no-emotes`: エモートをダウンロードしない

例:

```sh
twitch-downloader https://www.twitch.tv/videos/123456789 -o out                           # VOD 全体
twitch-downloader https://www.twitch.tv/videos/123456789 --start 1h --duration 2m -o out  # 1:00:00 から 2 分間
twitch-downloader 123456789 --start 3600 --end 3720 --no-video -o out                     # コメントとエモートだけ
```

ライブラリとして使う例:

```rust
use twitch_downloader::{Client, ClipRange};

fn main() -> twitch_downloader::Result<()> {
    let client = Client::new("client id", "client secret")?;
    let vod = client.vod("https://www.twitch.tv/videos/123456789")?;
    let range = ClipRange::with_duration(3600, 120);
    let playlist = client.playlist(&vod)?;
    let video = client.download_video(&playlist, range, std::fs::File::create("dvr.ts")?, |_, _| {})?;
    println!("映像は VOD の {} 秒の位置から始まる", video.start);
    let comments = client.comments(&vod.id, range, |_| {})?;
    twitch_downloader::comment::write_json(std::fs::File::create("comments.json")?, &comments)?;
    Ok(())
}
```

## 開発

```sh
cargo test --all-features
# 実際に Twitch へアクセスするテスト (TWITCH_CLIENT_ID / TWITCH_CLIENT_SECRET / TWITCH_TEST_VOD が必要)
cargo test --test network -- --ignored
```

## ライセンス

MIT
