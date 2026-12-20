//! チャットのコメントと、その JSON 表現。

use std::io::Write;

use chrono::{DateTime, SecondsFormat, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::error::{Error, Result};
use crate::vod::User;

/// チャットのコメント 1 件。
///
/// JSON にすると twitch-downloader4j と同じ形になる:
///
/// ```json
/// {
///   "id": "...",
///   "user": { "id": "1", "name": "login", "displayName": "Name" },
///   "userColor": "#1e90ff",
///   "fragments": [{ "text": "hi ", "type": "text" }, { "text": "Kappa", "type": "emote", "emoteId": "25" }],
///   "contentOffsetSeconds": 3590,
///   "timeStamp": "2026-12-17T08:55:43.824Z"
/// }
/// ```
///
/// 投稿者が分からないコメント (退会済みなど) は `"user": { "id": "null" }`、名前の色を設定していない
/// 投稿者のコメントは `userColor` なしになる。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(into = "WireComment", try_from = "WireComment")]
pub struct Comment {
    pub id: String,
    /// 投稿者。退会済みなどで分からなければ `None`。
    pub user: Option<User>,
    /// 投稿者の名前の色 (`#rrggbb`、小文字)。設定していなければ `None`。
    pub user_color: Option<String>,
    pub fragments: Vec<Fragment>,
    /// VOD の先頭からの位置 (秒)
    pub content_offset_seconds: u32,
    /// 投稿された時刻
    pub created_at: DateTime<Utc>,
}

/// コメントの本文を、文字の部分とエモートの部分に分けたもの。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum Fragment {
    Text {
        text: String,
    },
    Emote {
        /// エモートの名前 (`Kappa` など)
        text: String,
        #[serde(rename = "emoteId")]
        emote_id: String,
    },
}

impl Fragment {
    pub fn text(&self) -> &str {
        match self {
            Self::Text { text } | Self::Emote { text, .. } => text,
        }
    }
}

impl Comment {
    /// エモートの名前も含めた本文。
    pub fn text(&self) -> String {
        self.fragments.iter().map(Fragment::text).collect()
    }

    /// 本文に含まれるエモートの ID。同じものが複数回出ることがある。
    pub fn emote_ids(&self) -> impl Iterator<Item = &str> {
        self.fragments.iter().filter_map(|fragment| match fragment {
            Fragment::Emote { emote_id, .. } => Some(emote_id.as_str()),
            Fragment::Text { .. } => None,
        })
    }
}

/// コメントの一覧を JSON の配列として書き出す。
pub fn write_json(writer: impl Write, comments: &[Comment]) -> Result<()> {
    serde_json::to_writer_pretty(writer, comments).map_err(|error| Error::Io(error.into()))
}

/// [`write_json`] で書き出した JSON (twitch-downloader4j の出力も同じ形) を読む。
pub fn read_json(reader: impl std::io::Read) -> Result<Vec<Comment>> {
    serde_json::from_reader(reader).map_err(|error| Error::Io(error.into()))
}

#[derive(Serialize, Deserialize)]
struct WireComment {
    id: String,
    user: WireUser,
    #[serde(rename = "userColor", default, skip_serializing_if = "Option::is_none")]
    user_color: Option<String>,
    fragments: Vec<Fragment>,
    #[serde(rename = "contentOffsetSeconds")]
    content_offset_seconds: u32,
    #[serde(rename = "timeStamp")]
    time_stamp: String,
}

#[derive(Serialize, Deserialize)]
struct WireUser {
    id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    name: Option<String>,
    #[serde(
        rename = "displayName",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    display_name: Option<String>,
}

/// 投稿者が分からないことを表す `user.id` の値 (twitch-downloader4j に合わせている)。
const UNKNOWN_USER_ID: &str = "null";

impl From<Comment> for WireComment {
    fn from(comment: Comment) -> Self {
        let user = match comment.user {
            Some(user) => WireUser {
                id: user.id,
                name: Some(user.name),
                display_name: Some(user.display_name),
            },
            None => WireUser {
                id: UNKNOWN_USER_ID.to_string(),
                name: None,
                display_name: None,
            },
        };
        Self {
            id: comment.id,
            user,
            user_color: comment.user_color,
            fragments: comment.fragments,
            content_offset_seconds: comment.content_offset_seconds,
            // Java の Instant.toString() と同じく、小数部は 0 / 3 / 6 / 9 桁のうち必要な桁数で出す。
            time_stamp: comment
                .created_at
                .to_rfc3339_opts(SecondsFormat::AutoSi, true),
        }
    }
}

impl TryFrom<WireComment> for Comment {
    type Error = String;

    fn try_from(wire: WireComment) -> std::result::Result<Self, String> {
        let user = match (wire.user.name, wire.user.display_name) {
            (Some(name), Some(display_name)) => Some(User {
                id: wire.user.id,
                name,
                display_name,
            }),
            _ => None,
        };
        let created_at = DateTime::parse_from_rfc3339(&wire.time_stamp)
            .map_err(|error| format!("invalid timeStamp {:?}: {error}", wire.time_stamp))?
            .with_timezone(&Utc);
        Ok(Self {
            id: wire.id,
            user,
            user_color: wire.user_color,
            fragments: wire.fragments,
            content_offset_seconds: wire.content_offset_seconds,
            created_at,
        })
    }
}

/// GQL の `VideoCommentsByOffsetOrCursor` が返す 1 ページ分のコメント。
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Page {
    pub comments: Vec<Comment>,
    /// 最後のコメントの位置 (秒)。コメントが無ければ `None`。
    pub last_offset: Option<u32>,
    /// 次のページのカーソル。次のページが無ければ `None`。
    pub next_cursor: Option<String>,
}

const ENDPOINT: &str = "gql VideoCommentsByOffsetOrCursor";

impl Page {
    /// GQL のレスポンス (リクエストを配列で送るので、配列で返ってくる) から作る。
    pub(crate) fn from_gql_response(response: &Value) -> Result<Self> {
        let response = response.get(0).unwrap_or(response);
        if let Some(errors) = response.get("errors").filter(|errors| !errors.is_null()) {
            return Err(Error::unexpected(ENDPOINT, format!("GQL errors: {errors}")));
        }
        let video = response
            .get("data")
            .and_then(|data| data.get("video"))
            .filter(|video| !video.is_null())
            .ok_or_else(|| {
                Error::unexpected(ENDPOINT, "no video (the VOD may be deleted or private)")
            })?;
        let comments = video
            .get("comments")
            .filter(|comments| !comments.is_null())
            .ok_or_else(|| {
                Error::unexpected(
                    ENDPOINT,
                    "no comments (chat replay may be unavailable for this VOD)",
                )
            })?;
        let edges = comments
            .get("edges")
            .and_then(Value::as_array)
            .ok_or_else(|| Error::unexpected(ENDPOINT, "missing \"edges\""))?;

        let parsed = edges
            .iter()
            .map(parse_comment)
            .collect::<Result<Vec<_>>>()?;
        let has_next_page = comments
            .get("pageInfo")
            .and_then(|info| info.get("hasNextPage"))
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let next_cursor = match edges.last() {
            Some(last) if has_next_page => last
                .get("cursor")
                .and_then(Value::as_str)
                .map(str::to_string),
            _ => None,
        };
        Ok(Self {
            last_offset: parsed.last().map(|comment| comment.content_offset_seconds),
            comments: parsed,
            next_cursor,
        })
    }
}

fn parse_comment(edge: &Value) -> Result<Comment> {
    let missing =
        |field: &str| Error::unexpected(ENDPOINT, format!("missing field {field:?} in a comment"));
    let string = |value: &Value, field: &str| -> Result<String> {
        value
            .get(field)
            .and_then(Value::as_str)
            .map(str::to_string)
            .ok_or_else(|| missing(field))
    };

    let node = edge.get("node").ok_or_else(|| missing("node"))?;
    let message = node.get("message").ok_or_else(|| missing("message"))?;

    let user = match node
        .get("commenter")
        .filter(|commenter| !commenter.is_null())
    {
        Some(commenter) => Some(User {
            id: string(commenter, "id")?,
            name: string(commenter, "login")?,
            display_name: string(commenter, "displayName")?,
        }),
        None => None,
    };

    let fragments = message
        .get("fragments")
        .and_then(Value::as_array)
        .ok_or_else(|| missing("fragments"))?
        .iter()
        .map(|fragment| {
            let text = string(fragment, "text")?;
            Ok(
                match fragment.get("emote").filter(|emote| !emote.is_null()) {
                    Some(emote) => Fragment::Emote {
                        text,
                        emote_id: string(emote, "emoteID")?,
                    },
                    None => Fragment::Text { text },
                },
            )
        })
        .collect::<Result<Vec<_>>>()?;

    let created_at = string(node, "createdAt")?;
    let created_at = DateTime::parse_from_rfc3339(&created_at)
        .map_err(|error| {
            Error::unexpected(
                ENDPOINT,
                format!("invalid createdAt {created_at:?}: {error}"),
            )
        })?
        .with_timezone(&Utc);
    let content_offset_seconds = node
        .get("contentOffsetSeconds")
        .and_then(Value::as_u64)
        .and_then(|seconds| u32::try_from(seconds).ok())
        .ok_or_else(|| missing("contentOffsetSeconds"))?;

    Ok(Comment {
        id: string(node, "id")?,
        user,
        user_color: message
            .get("userColor")
            .and_then(Value::as_str)
            .map(str::to_ascii_lowercase),
        fragments,
        content_offset_seconds,
        created_at,
    })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn edge(id: &str, offset: u32) -> Value {
        json!({
            "cursor": format!("cursor-{id}"),
            "node": {
                "id": id,
                "commenter": { "id": "1", "login": "login", "displayName": "Name" },
                "contentOffsetSeconds": offset,
                "createdAt": "2026-12-17T08:55:43.824Z",
                "message": {
                    "userColor": "#1E90FF",
                    "fragments": [
                        { "text": "hi ", "emote": null },
                        { "text": "Kappa", "emote": { "emoteID": "25" } },
                    ],
                },
            },
        })
    }

    fn response(edges: Vec<Value>, has_next_page: bool) -> Value {
        json!([{ "data": { "video": { "comments": { "edges": edges, "pageInfo": { "hasNextPage": has_next_page } } } } }])
    }

    #[test]
    fn page_is_parsed() {
        let page =
            Page::from_gql_response(&response(vec![edge("a", 10), edge("b", 12)], true)).unwrap();
        assert_eq!(page.comments.len(), 2);
        assert_eq!(page.last_offset, Some(12));
        assert_eq!(page.next_cursor.as_deref(), Some("cursor-b"));

        let comment = &page.comments[0];
        assert_eq!(comment.id, "a");
        assert_eq!(comment.user_color.as_deref(), Some("#1e90ff"));
        assert_eq!(comment.text(), "hi Kappa");
        assert_eq!(comment.emote_ids().collect::<Vec<_>>(), ["25"]);
        assert_eq!(comment.user.as_ref().unwrap().name, "login");
    }

    #[test]
    fn last_page_has_no_cursor() {
        let page = Page::from_gql_response(&response(vec![edge("a", 10)], false)).unwrap();
        assert_eq!(page.next_cursor, None);

        let empty = Page::from_gql_response(&response(vec![], false)).unwrap();
        assert_eq!(
            empty,
            Page {
                comments: vec![],
                last_offset: None,
                next_cursor: None
            }
        );
    }

    #[test]
    fn missing_commenter_and_color_are_none() {
        let mut edge = edge("a", 10);
        edge["node"]["commenter"] = Value::Null;
        edge["node"]["message"]["userColor"] = Value::Null;
        let page = Page::from_gql_response(&response(vec![edge], false)).unwrap();
        assert_eq!(page.comments[0].user, None);
        assert_eq!(page.comments[0].user_color, None);
    }

    #[test]
    fn gql_errors_and_missing_video_are_errors_not_panics() {
        let errors = json!([{ "errors": [{ "message": "PersistedQueryNotFound" }] }]);
        let error = Page::from_gql_response(&errors).unwrap_err();
        assert!(
            error.to_string().contains("PersistedQueryNotFound"),
            "{error}"
        );

        for response in [
            json!([{ "data": { "video": null } }]),
            json!([{ "data": { "video": { "comments": null } } }]),
            json!({}),
        ] {
            assert!(Page::from_gql_response(&response).is_err());
        }
    }

    #[test]
    fn json_has_the_same_shape_as_twitch_downloader4j() {
        let page = Page::from_gql_response(&response(vec![edge("a", 10)], false)).unwrap();
        assert_eq!(
            serde_json::to_value(&page.comments[0]).unwrap(),
            json!({
                "id": "a",
                "user": { "id": "1", "name": "login", "displayName": "Name" },
                "userColor": "#1e90ff",
                "fragments": [{ "text": "hi ", "type": "text" }, { "text": "Kappa", "type": "emote", "emoteId": "25" }],
                "contentOffsetSeconds": 10,
                "timeStamp": "2026-12-17T08:55:43.824Z",
            })
        );
    }

    #[test]
    fn unknown_user_and_missing_color_follow_twitch_downloader4j() {
        let mut edge = edge("a", 10);
        edge["node"]["commenter"] = Value::Null;
        edge["node"]["message"]["userColor"] = Value::Null;
        edge["node"]["createdAt"] = json!("2026-12-17T08:55:43Z");
        let page = Page::from_gql_response(&response(vec![edge], false)).unwrap();
        let value = serde_json::to_value(&page.comments[0]).unwrap();
        assert_eq!(value["user"], json!({ "id": "null" }));
        assert!(value.get("userColor").is_none());
        assert_eq!(value["timeStamp"], "2026-12-17T08:55:43Z");
    }

    #[test]
    fn json_round_trips() {
        let mut anonymous = edge("b", 11);
        anonymous["node"]["commenter"] = Value::Null;
        let page =
            Page::from_gql_response(&response(vec![edge("a", 10), anonymous], false)).unwrap();

        let mut buffer = Vec::new();
        write_json(&mut buffer, &page.comments).unwrap();
        assert_eq!(read_json(buffer.as_slice()).unwrap(), page.comments);
    }
}
