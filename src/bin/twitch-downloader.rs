//! VOD の一部分の映像・コメント・エモートを、ディレクトリにダウンロードする。

use std::collections::BTreeSet;
use std::error::Error;
use std::fs::{self, File};
use std::io::{BufWriter, Write};
use std::path::PathBuf;

use clap::Parser;
use twitch_downloader::{Client, ClipRange, comment, vod::parse_duration};

/// Twitch の VOD の一部分をダウンロードする
///
/// 出力先のディレクトリに dvr.ts (映像)、comments.json (コメント)、emotes/ (エモートの画像) を書く。
#[derive(Parser)]
#[command(version)]
struct Args {
    /// VOD の URL (https://www.twitch.tv/videos/123456789) または ID
    vod: String,

    /// 開始位置。秒 (3600) か 1h2m3s の形
    #[arg(long, default_value = "0", value_parser = parse_time)]
    start: u32,

    /// 終了位置。省略すると VOD の最後まで
    #[arg(long, value_parser = parse_time, conflicts_with = "duration")]
    end: Option<u32>,

    /// 開始位置からの長さ
    #[arg(long, value_parser = parse_time)]
    duration: Option<u32>,

    /// 出力先のディレクトリ
    #[arg(long, short, default_value = ".")]
    output: PathBuf,

    /// Twitch に登録したアプリケーションのクライアント ID
    #[arg(long, env = "TWITCH_CLIENT_ID", hide_env_values = true)]
    client_id: String,

    /// Twitch に登録したアプリケーションのクライアントシークレット
    #[arg(long, env = "TWITCH_CLIENT_SECRET", hide_env_values = true)]
    client_secret: String,

    /// 映像をダウンロードしない
    #[arg(long)]
    no_video: bool,

    /// コメントとエモートをダウンロードしない
    #[arg(long)]
    no_comments: bool,

    /// エモートをダウンロードしない
    #[arg(long)]
    no_emotes: bool,
}

fn parse_time(text: &str) -> Result<u32, String> {
    text.parse()
        .or_else(|_| parse_duration(text))
        .map_err(|_| format!("秒 (3600) か 1h2m3s の形で指定してください: {text:?}"))
}

fn main() -> Result<(), Box<dyn Error>> {
    let args = Args::parse();

    let client = Client::new(&args.client_id, &args.client_secret)?;
    let vod = client.vod(&args.vod)?;
    eprintln!(
        "{} ({}, {} 秒)",
        vod.title, vod.user.display_name, vod.duration
    );

    let end = match (args.end, args.duration) {
        (Some(end), _) => end,
        (None, Some(duration)) => args.start.saturating_add(duration),
        (None, None) => vod.duration,
    };
    let range = ClipRange {
        start: args.start,
        end,
    };
    range.validate(&vod)?;

    fs::create_dir_all(&args.output)?;

    if !args.no_video {
        let playlist = client.playlist(&vod)?;
        let path = args.output.join("dvr.ts");
        let video = client.download_video(
            &playlist,
            range,
            BufWriter::new(File::create(&path)?),
            |done, total| {
                eprint!("\r映像: {done}/{total} セグメント");
            },
        )?;
        eprintln!();
        eprintln!(
            "{}: VOD の {} 秒から {:.3} 秒間、{} バイト",
            path.display(),
            video.start,
            video.duration,
            video.bytes
        );
        // 映像は区間の開始位置より前から始まる。コメントと合わせるための値を標準出力に出す。
        println!("video_start={}", video.start);
    }

    if !args.no_comments {
        let comments = client.comments(&vod.id, range, |offset| {
            eprint!("\rコメント: {offset} 秒まで")
        })?;
        eprintln!();
        let path = args.output.join("comments.json");
        let mut writer = BufWriter::new(File::create(&path)?);
        comment::write_json(&mut writer, &comments)?;
        writer.flush()?;
        eprintln!("{}: {} 件", path.display(), comments.len());

        if !args.no_emotes {
            let ids: BTreeSet<&str> = comments
                .iter()
                .flat_map(|comment| comment.emote_ids())
                .collect();
            let directory = args.output.join("emotes");
            fs::create_dir_all(&directory)?;
            let mut failed = 0;
            for (index, id) in ids.iter().enumerate() {
                // 削除されたエモートなどで 1 つ取れなくても、残りは続ける。
                match client.emote(id) {
                    Ok(emote) => fs::write(directory.join(emote.file_name()), &emote.data)?,
                    Err(error) => {
                        failed += 1;
                        eprintln!("\rエモート {id} を取得できませんでした: {error}");
                    }
                }
                eprint!("\rエモート: {}/{}", index + 1, ids.len());
            }
            if failed > 0 {
                eprintln!("\nエモート {failed} 個を取得できませんでした");
            }
            eprintln!();
        }
    }
    Ok(())
}
