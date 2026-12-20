//! Twitch の VOD の映像・コメント・エモートをダウンロードする。
//!
//! ```no_run
//! use twitch_downloader::{Client, ClipRange};
//!
//! # fn main() -> twitch_downloader::Result<()> {
//! let client = Client::new("client id", "client secret")?;
//! let vod = client.vod("https://www.twitch.tv/videos/123456789")?;
//!
//! // 1:00:00 から 2 分間
//! let range = ClipRange::with_duration(3600, 120);
//! range.validate(&vod)?;
//!
//! let playlist = client.playlist(&vod)?;
//! let video = client.download_video(&playlist, range, std::fs::File::create("dvr.ts")?, |_, _| {})?;
//! println!("映像は VOD の {} 秒の位置から始まる", video.start);
//!
//! let comments = client.comments(&vod.id, range, |_| {})?;
//! twitch_downloader::comment::write_json(std::fs::File::create("comments.json")?, &comments)?;
//! # Ok(())
//! # }
//! ```

mod client;
pub mod comment;
pub mod emote;
mod error;
pub mod playlist;
pub mod vod;

pub use client::{Client, Playlist, VideoDownload};
pub use comment::{Comment, Fragment};
pub use emote::{Emote, EmoteFormat};
pub use error::{Error, Result};
pub use playlist::Segment;
pub use vod::{ClipRange, User, Vod};
