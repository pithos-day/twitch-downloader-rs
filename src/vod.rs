//! VOD の情報と、ダウンロードする区間。

use chrono::{DateTime, Utc};
use serde_json::Value;

use crate::error::{Error, Result};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct User {
    pub id: String,
    /// ログイン名 (URL に使われる英数字の名前)
    pub name: String,
    pub display_name: String,
}

/// Helix API の `videos` が返す VOD の情報。
#[derive(Debug, Clone)]
pub struct Vod {
    pub id: String,
    pub stream_id: Option<String>,
    pub user: User,
    pub title: String,
    pub description: String,
    pub created_at: DateTime<Utc>,
    pub published_at: DateTime<Utc>,
    pub url: String,
    pub thumbnail_url: String,
    pub viewable: String,
    pub view_count: u64,
    pub language: String,
    /// `archive` / `highlight` / `upload`
    pub kind: String,
    /// 長さ (秒)
    pub duration: u32,
}

impl Vod {
    /// Helix API の `GET /videos?id=...` のレスポンスから作る。
    pub(crate) fn from_helix_response(response: &Value) -> Result<Self> {
        const ENDPOINT: &str = "helix/videos";
        let data = response
            .get("data")
            .and_then(|data| data.get(0))
            .ok_or_else(|| {
                Error::unexpected(ENDPOINT, "no VOD data (the VOD may be deleted or private)")
            })?;

        let string = |key: &str| -> Result<String> {
            data.get(key)
                .and_then(Value::as_str)
                .map(str::to_string)
                .ok_or_else(|| Error::unexpected(ENDPOINT, format!("missing field {key:?}")))
        };
        let time = |key: &str| -> Result<DateTime<Utc>> {
            let text = string(key)?;
            DateTime::parse_from_rfc3339(&text)
                .map(|time| time.with_timezone(&Utc))
                .map_err(|error| {
                    Error::unexpected(ENDPOINT, format!("invalid {key:?} {text:?}: {error}"))
                })
        };

        Ok(Self {
            id: string("id")?,
            stream_id: data
                .get("stream_id")
                .and_then(Value::as_str)
                .map(str::to_string),
            user: User {
                id: string("user_id")?,
                name: string("user_login")?,
                display_name: string("user_name")?,
            },
            title: string("title")?,
            description: string("description")?,
            created_at: time("created_at")?,
            published_at: time("published_at")?,
            url: string("url")?,
            thumbnail_url: string("thumbnail_url")?,
            viewable: string("viewable")?,
            view_count: data.get("view_count").and_then(Value::as_u64).unwrap_or(0),
            language: string("language")?,
            kind: string("type")?,
            duration: parse_duration(&string("duration")?)?,
        })
    }
}

/// ダウンロードする区間。VOD の先頭からの秒で表す。`end` は含まない。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClipRange {
    pub start: u32,
    pub end: u32,
}

impl ClipRange {
    pub fn with_duration(start: u32, duration: u32) -> Self {
        Self {
            start,
            end: start + duration,
        }
    }

    /// 区間が空でなく、VOD の長さに収まっていることを確かめる。
    pub fn validate(&self, vod: &Vod) -> Result<()> {
        if self.start < self.end && self.end <= vod.duration {
            Ok(())
        } else {
            Err(Error::InvalidClipRange {
                start: self.start,
                end: self.end,
                vod_duration: vod.duration,
            })
        }
    }
}

/// VOD の URL (`https://www.twitch.tv/videos/123`) または ID だけの文字列から、ID を取り出す。
pub fn vod_id(url_or_id: &str) -> Result<&str> {
    let invalid = || Error::InvalidVodUrl(url_or_id.to_string());
    let is_id = |text: &str| !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit());

    if is_id(url_or_id) {
        return Ok(url_or_id);
    }
    let after = url_or_id.split_once("/videos/").ok_or_else(invalid)?.1;
    let end = after
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(after.len());
    let id = &after[..end];
    if is_id(id) { Ok(id) } else { Err(invalid()) }
}

/// Helix API の長さの表記 (`1h2m3s`、`45s` など) を秒にする。
pub fn parse_duration(text: &str) -> Result<u32> {
    let invalid = || Error::InvalidDuration(text.to_string());
    let mut rest = text;
    let mut total = 0u32;
    let mut matched = false;
    for (unit, seconds) in [('h', 3600), ('m', 60), ('s', 1)] {
        if let Some(position) = rest.find(unit) {
            let value: u32 = rest[..position].parse().map_err(|_| invalid())?;
            total = value
                .checked_mul(seconds)
                .and_then(|v| total.checked_add(v))
                .ok_or_else(invalid)?;
            rest = &rest[position + 1..];
            matched = true;
        }
    }
    if matched && rest.is_empty() {
        Ok(total)
    } else {
        Err(invalid())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn duration_accepts_any_subset_of_hours_minutes_seconds() {
        assert_eq!(
            parse_duration("12h12m53s").unwrap(),
            12 * 3600 + 12 * 60 + 53
        );
        assert_eq!(parse_duration("3m5s").unwrap(), 185);
        assert_eq!(parse_duration("45s").unwrap(), 45);
        assert_eq!(parse_duration("2h").unwrap(), 7200);
        assert_eq!(parse_duration("1h30s").unwrap(), 3630);
    }

    #[test]
    fn duration_rejects_malformed_text() {
        for text in ["", "12", "5m3h", "1h2x", "s", "-1s", "1.5s"] {
            assert!(parse_duration(text).is_err(), "{text:?} should be rejected");
        }
    }

    #[test]
    fn vod_id_is_taken_from_a_url_or_a_bare_id() {
        assert_eq!(
            vod_id("https://www.twitch.tv/videos/2961078449").unwrap(),
            "2961078449"
        );
        assert_eq!(
            vod_id("https://www.twitch.tv/videos/2961078449?t=1h2m3s").unwrap(),
            "2961078449"
        );
        assert_eq!(vod_id("twitch.tv/videos/123/").unwrap(), "123");
        assert_eq!(vod_id("2961078449").unwrap(), "2961078449");
    }

    #[test]
    fn vod_id_rejects_other_urls() {
        for text in [
            "",
            "https://www.twitch.tv/fps_shaka",
            "https://www.twitch.tv/videos/",
            "abc",
        ] {
            assert!(vod_id(text).is_err(), "{text:?} should be rejected");
        }
    }

    fn vod(duration: u32) -> Vod {
        let response = serde_json::json!({"data": [{
            "id": "1", "stream_id": "2", "user_id": "3", "user_login": "login", "user_name": "Name",
            "title": "t", "description": "", "created_at": "2026-12-17T07:55:52Z",
            "published_at": "2026-12-17T07:55:52Z", "url": "https://www.twitch.tv/videos/1",
            "thumbnail_url": "", "viewable": "public", "view_count": 5, "language": "ja",
            "type": "archive", "duration": format!("{duration}s"),
        }]});
        Vod::from_helix_response(&response).unwrap()
    }

    #[test]
    fn helix_response_is_parsed() {
        let vod = vod(90);
        assert_eq!(
            vod.user,
            User {
                id: "3".into(),
                name: "login".into(),
                display_name: "Name".into()
            }
        );
        assert_eq!(vod.duration, 90);
        assert_eq!(vod.kind, "archive");
    }

    #[test]
    fn empty_helix_response_is_an_error() {
        let response = serde_json::json!({"data": []});
        assert!(matches!(
            Vod::from_helix_response(&response),
            Err(Error::UnexpectedResponse { .. })
        ));
    }

    #[test]
    fn clip_range_must_be_non_empty_and_inside_the_vod() {
        let vod = vod(100);
        assert!(ClipRange::with_duration(0, 100).validate(&vod).is_ok());
        assert!(ClipRange::with_duration(40, 10).validate(&vod).is_ok());
        assert!(ClipRange::with_duration(40, 0).validate(&vod).is_err());
        assert!(ClipRange::with_duration(95, 10).validate(&vod).is_err());
    }
}
