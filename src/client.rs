//! Twitch の API を呼ぶクライアント。

use std::collections::HashSet;
use std::io::Write;
use std::thread;
use std::time::Duration;

use serde_json::{Value, json};

use crate::comment::{Comment, Page};
use crate::emote::{Emote, EmoteFormat};
use crate::error::{Error, Result};
use crate::playlist::{self, Segment};
use crate::vod::{ClipRange, Vod, vod_id};

const HELIX_VIDEOS_URL: &str = "https://api.twitch.tv/helix/videos";
const OAUTH_TOKEN_URL: &str = "https://id.twitch.tv/oauth2/token";
const GQL_URL: &str = "https://gql.twitch.tv/gql";
const USHER_VOD_URL: &str = "https://usher.ttvnw.net/vod/v2/";
const EMOTE_CDN_URL: &str = "https://static-cdn.jtvnw.net/emoticons/v2/";

// GQL は公式の API ではないので、Twitch のウェブサイト自身が使っているクライアント ID と
// クエリのハッシュを使う。Twitch 側の変更で使えなくなることがある。
const GQL_CLIENT_ID_PLAYBACK: &str = "kimne78kx3ncx6brgo4mv6wki5h1ko";
const GQL_CLIENT_ID_COMMENTS: &str = "kd1unb4b3q4t58fwlpcbzcbnm76a8fp";
const PLAYBACK_QUERY_HASH: &str =
    "ed230aa1e33e07eebb8928504583da78a5173989fadfb1ac94be06a04f3cdbe9";
const COMMENTS_QUERY_HASH: &str =
    "b70a3591ff0f4e0313d126c6a1502d79a1c02baebb288227c582044aa76adf6a";

/// 元画質を表す、プレイリスト上の画質名。
const SOURCE_QUALITY: &str = "chunked";

/// コメントは区間の終わりからこの秒数だけ先まで取得する (twitch-downloader4j と同じ)。
const COMMENT_END_MARGIN_SECONDS: u32 = 10;

/// 本文を一度にメモリへ読む上限。セグメントは元画質でも数十 MB に収まる。
const MAX_BODY_BYTES: u64 = 1 << 30;

const MAX_ATTEMPTS: u32 = 3;

/// Twitch の API を呼ぶクライアント。呼び出しはすべてブロッキング。
pub struct Client {
    agent: ureq::Agent,
    client_id: String,
    access_token: String,
}

/// VOD の元画質のプレイリスト。
#[derive(Debug, Clone)]
pub struct Playlist {
    /// プレイリスト (m3u8) の URL
    pub url: String,
    /// プレイリストの中身
    pub body: String,
}

impl Playlist {
    /// `range` と重なるセグメント。
    pub fn segments(&self, range: ClipRange) -> Result<Vec<Segment>> {
        playlist::select_segments(&self.body, range)
    }
}

/// [`Client::download_video`] の結果。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct VideoDownload {
    /// ダウンロードした映像の先頭が、VOD の先頭から何秒の位置にあたるか。
    ///
    /// セグメント単位でしかダウンロードできないので、ふつうは指定した区間の開始位置より少し前になる。
    /// コメントの位置 ([`Comment::content_offset_seconds`]) と映像を合わせるときはこの値を使う。
    pub start: f64,
    /// ダウンロードした映像の長さ (秒)
    pub duration: f64,
    pub segments: usize,
    pub bytes: u64,
}

impl Client {
    /// アプリケーションのクライアント ID とシークレットでアクセストークンを取得して、クライアントを作る。
    ///
    /// ID とシークレットは <https://dev.twitch.tv/console/apps> でアプリケーションを登録すると得られる。
    pub fn new(client_id: impl Into<String>, client_secret: &str) -> Result<Self> {
        let client_id = client_id.into();
        let agent = new_agent();
        // シークレットが URL (とログ) に残らないよう、クエリではなくフォームの本文で送る。
        let form = [
            ("client_id", client_id.as_str()),
            ("client_secret", client_secret),
            ("grant_type", "client_credentials"),
        ];
        let response = with_retry(OAUTH_TOKEN_URL, || {
            agent.post(OAUTH_TOKEN_URL).send_form(form)
        })?;
        let body = read_json(OAUTH_TOKEN_URL, response)?;
        let access_token = body
            .get("access_token")
            .and_then(Value::as_str)
            .ok_or_else(|| Error::unexpected("oauth2/token", "missing \"access_token\""))?
            .to_string();
        Ok(Self {
            agent,
            client_id,
            access_token,
        })
    }

    /// 取得済みのアクセストークンでクライアントを作る。
    pub fn with_access_token(
        client_id: impl Into<String>,
        access_token: impl Into<String>,
    ) -> Self {
        Self {
            agent: new_agent(),
            client_id: client_id.into(),
            access_token: access_token.into(),
        }
    }

    /// VOD の情報を取得する。`url_or_id` は `https://www.twitch.tv/videos/123` のような URL か、ID。
    pub fn vod(&self, url_or_id: &str) -> Result<Vod> {
        let id = vod_id(url_or_id)?;
        let response = with_retry(HELIX_VIDEOS_URL, || {
            self.agent
                .get(HELIX_VIDEOS_URL)
                .query("id", id)
                .header("Client-Id", &self.client_id)
                .header("Authorization", format!("Bearer {}", self.access_token))
                .call()
        })?;
        Vod::from_helix_response(&read_json(HELIX_VIDEOS_URL, response)?)
    }

    /// VOD の元画質のプレイリストを取得する。
    ///
    /// まずサムネイルの URL から組み立てた URL を試し、それで取得できなければ、再生用のトークンを取得して
    /// Twitch の配信サーバーに問い合わせる。
    pub fn playlist(&self, vod: &Vod) -> Result<Playlist> {
        if let Some(url) = playlist::m3u8_url_from_thumbnail(&vod.thumbnail_url) {
            match self.get_text(&url) {
                Ok(body) => return Ok(Playlist { url, body }),
                Err(Error::Http { source, .. })
                    if matches!(*source, ureq::Error::StatusCode(_)) => {}
                Err(error) => return Err(error),
            }
        }
        self.playlist_from_usher(&vod.id)
    }

    /// 再生用のトークンを取得し、配信サーバーが返すマスタープレイリストから元画質のプレイリストを取得する。
    pub fn playlist_from_usher(&self, vod_id: &str) -> Result<Playlist> {
        let request = json!([{
            "operationName": "PlaybackAccessToken",
            "variables": { "isLive": false, "isVod": true, "login": "", "vodID": vod_id, "platform": "web", "playerType": "site" },
            "extensions": { "persistedQuery": { "version": 1, "sha256Hash": PLAYBACK_QUERY_HASH } },
        }]);
        let response = self.gql(GQL_CLIENT_ID_PLAYBACK, &request)?;
        const ENDPOINT: &str = "gql PlaybackAccessToken";
        let response = response.get(0).unwrap_or(&response);
        if let Some(errors) = response.get("errors").filter(|errors| !errors.is_null()) {
            return Err(Error::unexpected(ENDPOINT, format!("GQL errors: {errors}")));
        }
        let token = response
            .get("data")
            .and_then(|data| data.get("videoPlaybackAccessToken"))
            .filter(|token| !token.is_null())
            .ok_or_else(|| {
                Error::unexpected(
                    ENDPOINT,
                    "no playback token (the VOD may be deleted or subscriber-only)",
                )
            })?;
        let field = |name: &str| {
            token
                .get(name)
                .and_then(Value::as_str)
                .ok_or_else(|| Error::unexpected(ENDPOINT, format!("missing {name:?}")))
        };
        let (signature, value) = (field("signature")?, field("value")?);

        let master_url = format!("{USHER_VOD_URL}{vod_id}.m3u8");
        let response = with_retry(&master_url, || {
            self.agent
                .get(&master_url)
                .query("supported_codecs", "av1,h264")
                .query("transcode_mode", "cbr_v1")
                .query("sig", signature)
                .query("token", value)
                .query("allow_source", "true")
                .call()
        })?;
        let master = read_text(&master_url, response)?;
        let url = playlist::variant_url(&master, SOURCE_QUALITY)?.to_string();
        let body = self.get_text(&url)?;
        Ok(Playlist { url, body })
    }

    /// `range` の映像 (MPEG-TS) をダウンロードして `output` に書く。
    ///
    /// セグメントを 1 つ書くたびに `on_progress(書き終えた数, 全体の数)` を呼ぶ。
    pub fn download_video(
        &self,
        playlist: &Playlist,
        range: ClipRange,
        mut output: impl Write,
        mut on_progress: impl FnMut(usize, usize),
    ) -> Result<VideoDownload> {
        let segments = playlist.segments(range)?;
        let first = segments.first().ok_or_else(|| {
            Error::InvalidPlaylist(format!("no segments in {}..{} s", range.start, range.end))
        })?;
        let mut result = VideoDownload {
            start: first.start,
            duration: 0.0,
            segments: segments.len(),
            bytes: 0,
        };

        let base_url = playlist::base_url(&playlist.url);
        for (index, segment) in segments.iter().enumerate() {
            let data = self.download_segment(base_url, &segment.uri)?;
            output.write_all(&data)?;
            result.duration += segment.duration;
            result.bytes += data.len() as u64;
            on_progress(index + 1, segments.len());
        }
        output.flush()?;
        Ok(result)
    }

    fn download_segment(&self, base_url: &str, uri: &str) -> Result<Vec<u8>> {
        let mut last_error = None;
        for candidate in playlist::segment_candidates(uri) {
            match self.get_bytes(&format!("{base_url}{candidate}")) {
                Ok(data) => return Ok(data),
                // 別の名前で置かれているかもしれないので、次の候補を試す。
                Err(Error::Http { url, source })
                    if matches!(*source, ureq::Error::StatusCode(403 | 404)) =>
                {
                    last_error = Some(Error::Http { url, source });
                }
                Err(error) => return Err(error),
            }
        }
        Err(last_error.expect("segment_candidates returns at least one candidate"))
    }

    /// `range` のコメントを、投稿された順に取得する。
    ///
    /// ページ単位で取得するので、`range` の少し前後のコメントも含まれる。
    /// 1 ページ取得するたびに、そのページの最後のコメントの位置 (秒) を `on_progress` に渡す。
    pub fn comments(
        &self,
        vod_id: &str,
        range: ClipRange,
        mut on_progress: impl FnMut(u32),
    ) -> Result<Vec<Comment>> {
        let mut comments = Vec::new();
        let mut seen = HashSet::new();
        let mut variables = json!({ "videoID": vod_id, "contentOffsetSeconds": range.start });

        loop {
            let request = json!([{
                "operationName": "VideoCommentsByOffsetOrCursor",
                "variables": variables,
                "extensions": { "persistedQuery": { "version": 1, "sha256Hash": COMMENTS_QUERY_HASH } },
            }]);
            let page = Page::from_gql_response(&self.gql(GQL_CLIENT_ID_COMMENTS, &request)?)?;
            for comment in page.comments {
                // ページの境界で同じコメントが重ねて返ってくることがある。
                if seen.insert(comment.id.clone()) {
                    comments.push(comment);
                }
            }
            let (Some(last_offset), Some(cursor)) = (page.last_offset, page.next_cursor) else {
                break;
            };
            on_progress(last_offset);
            if last_offset > range.end.saturating_add(COMMENT_END_MARGIN_SECONDS) {
                break;
            }
            variables = json!({ "videoID": vod_id, "cursor": cursor });
        }
        Ok(comments)
    }

    /// エモートの画像 (暗い背景用、2 倍の大きさ) をダウンロードする。アニメーションするものは GIF になる。
    pub fn emote(&self, id: &str) -> Result<Emote> {
        let data = self.get_bytes(&format!("{EMOTE_CDN_URL}{id}/default/dark/2.0"))?;
        Ok(Emote {
            id: id.to_string(),
            format: EmoteFormat::detect(&data),
            data,
        })
    }

    fn gql(&self, client_id: &str, request: &Value) -> Result<Value> {
        let body = request.to_string();
        let response = with_retry(GQL_URL, || {
            self.agent
                .post(GQL_URL)
                .header("Client-Id", client_id)
                .header("Content-Type", "application/json")
                .send(&body)
        })?;
        read_json(GQL_URL, response)
    }

    fn get_text(&self, url: &str) -> Result<String> {
        read_text(url, with_retry(url, || self.agent.get(url).call())?)
    }

    fn get_bytes(&self, url: &str) -> Result<Vec<u8>> {
        with_retry(url, || {
            self.agent
                .get(url)
                .call()?
                .body_mut()
                .with_config()
                .limit(MAX_BODY_BYTES)
                .read_to_vec()
        })
    }
}

fn new_agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(15)))
        .timeout_recv_response(Some(Duration::from_secs(30)))
        .timeout_recv_body(Some(Duration::from_secs(120)))
        .build()
        .new_agent()
}

/// 通信の失敗とサーバー側のエラー (5xx、429) のときだけ、少し待ってやり直す。
fn with_retry<T>(
    url: &str,
    mut request: impl FnMut() -> std::result::Result<T, ureq::Error>,
) -> Result<T> {
    let mut attempt = 1;
    loop {
        match request() {
            Ok(value) => return Ok(value),
            Err(error) => {
                let retryable = match &error {
                    ureq::Error::StatusCode(status) => *status == 429 || *status >= 500,
                    _ => true,
                };
                if !retryable || attempt == MAX_ATTEMPTS {
                    return Err(http_error(url, error));
                }
                thread::sleep(Duration::from_millis(500 * u64::from(attempt)));
                attempt += 1;
            }
        }
    }
}

fn read_text(url: &str, mut response: ureq::http::Response<ureq::Body>) -> Result<String> {
    response
        .body_mut()
        .with_config()
        .limit(MAX_BODY_BYTES)
        .read_to_string()
        .map_err(|error| http_error(url, error))
}

fn read_json(url: &str, response: ureq::http::Response<ureq::Body>) -> Result<Value> {
    let text = read_text(url, response)?;
    serde_json::from_str(&text).map_err(|error| Error::Http {
        url: without_query(url).to_string(),
        source: Box::new(ureq::Error::Io(error.into())),
    })
}

fn http_error(url: &str, error: ureq::Error) -> Error {
    Error::Http {
        url: without_query(url).to_string(),
        source: Box::new(error),
    }
}

/// 再生用のトークンなどがエラーメッセージに出ないよう、URL からクエリを落とす。
fn without_query(url: &str) -> &str {
    url.split_once('?').map_or(url, |(path, _)| path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn query_is_dropped_from_urls_in_errors() {
        assert_eq!(
            without_query("https://a.example/x.m3u8?sig=1&token=2"),
            "https://a.example/x.m3u8"
        );
        assert_eq!(
            without_query("https://a.example/x.m3u8"),
            "https://a.example/x.m3u8"
        );
    }
}
