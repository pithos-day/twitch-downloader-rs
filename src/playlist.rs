//! HLS のプレイリスト (m3u8) から、ダウンロードするセグメントを選ぶ。

use crate::error::{Error, Result};
use crate::vod::ClipRange;

/// プレイリスト中のセグメント 1 つ。
#[derive(Debug, Clone, PartialEq)]
pub struct Segment {
    /// プレイリストからの相対パス (`123.ts` など)
    pub uri: String,
    /// VOD の先頭から数えた、このセグメントの開始位置 (秒)
    pub start: f64,
    pub duration: f64,
}

/// `range` と重なるセグメントを、プレイリストの順に返す。
///
/// セグメントの境界は `range` と一致しないので、最初のセグメントは `range.start` より前から始まることがある。
pub fn select_segments(m3u8: &str, range: ClipRange) -> Result<Vec<Segment>> {
    let (range_start, range_end) = (range.start as f64, range.end as f64);
    let mut lines = m3u8.lines();
    let mut position = 0.0;
    let mut segments = Vec::new();

    while let Some(line) = lines.next() {
        let Some(info) = line.strip_prefix("#EXTINF:") else {
            continue;
        };
        let duration_text = info.split(',').next().unwrap_or(info).trim();
        let duration: f64 = duration_text
            .parse()
            .map_err(|_| Error::InvalidPlaylist(format!("invalid #EXTINF duration: {line:?}")))?;
        let uri = lines
            .find(|line| !line.trim().is_empty() && !line.starts_with('#'))
            .ok_or_else(|| Error::InvalidPlaylist("#EXTINF without a segment URI".to_string()))?;

        let (start, end) = (position, position + duration);
        position = end;
        if end <= range_start {
            continue;
        }
        if range_end <= start {
            break;
        }
        segments.push(Segment {
            uri: uri.trim().to_string(),
            start,
            duration,
        });
    }
    Ok(segments)
}

/// セグメントの取得を試す URI を、試す順に返す。
///
/// 著作権で音声が消された区間は `123-unmuted.ts` と書かれているが、実際には `123.ts` や `123-muted.ts` で
/// 置かれていることがある。
pub fn segment_candidates(uri: &str) -> Vec<String> {
    if !uri.contains("unmuted") {
        return vec![uri.to_string()];
    }
    vec![
        uri.to_string(),
        uri.replace("-unmuted", ""),
        uri.replace("unmuted", "muted"),
    ]
}

/// サムネイルの URL から、元画質のプレイリストの URL を組み立てる。
///
/// サムネイルは `.../cf_vods/<サーバー>/<ディレクトリ>/thumb/...` に置かれていて、同じサーバーの
/// `<ディレクトリ>/chunked/index-dvr.m3u8` が元画質のプレイリストになっている。
/// URL がこの形でなければ `None`。
pub fn m3u8_url_from_thumbnail(thumbnail_url: &str) -> Option<String> {
    let after = thumbnail_url.split_once("cf_vods/")?.1;
    let mut parts = after.split('/');
    let server = parts.next().filter(|part| !part.is_empty())?;
    let directory = parts.next().filter(|part| !part.is_empty())?;
    // ディレクトリの後ろにパスが続いていること ("cf_vods/a/b/" の形) を確かめる。
    parts.next()?;
    Some(format!(
        "https://{server}.cloudfront.net/{directory}/chunked/index-dvr.m3u8"
    ))
}

/// マスタープレイリストから、指定した画質 (`chunked` が元画質) のプレイリストの URL を探す。
pub fn variant_url<'a>(master_m3u8: &'a str, quality: &str) -> Result<&'a str> {
    master_m3u8
        .lines()
        .map(str::trim)
        .find(|line| line.starts_with("http") && line.contains(quality))
        .ok_or_else(|| Error::InvalidPlaylist(format!("no variant for quality {quality:?}")))
}

/// プレイリストの URL から、セグメントの URL の前に付ける部分 (最後の `/` まで) を取り出す。
pub fn base_url(m3u8_url: &str) -> &str {
    let path_end = m3u8_url.find('?').unwrap_or(m3u8_url.len());
    match m3u8_url[..path_end].rfind('/') {
        Some(slash) => &m3u8_url[..=slash],
        None => "",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PLAYLIST: &str = "#EXTM3U\n#EXT-X-VERSION:3\n#EXT-X-TARGETDURATION:10\n\
        #EXTINF:10.000,\n0.ts\n#EXTINF:10.000,\n1.ts\n#EXTINF:10.000,\n2-unmuted.ts\n#EXTINF:4.500,\n3.ts\n#EXT-X-ENDLIST\n";

    fn uris(start: u32, end: u32) -> Vec<String> {
        select_segments(PLAYLIST, ClipRange { start, end })
            .unwrap()
            .into_iter()
            .map(|s| s.uri)
            .collect()
    }

    #[test]
    fn segments_overlapping_the_range_are_selected() {
        assert_eq!(uris(0, 10), ["0.ts"]);
        assert_eq!(uris(5, 15), ["0.ts", "1.ts"]);
        assert_eq!(uris(10, 20), ["1.ts"]);
        assert_eq!(uris(19, 21), ["1.ts", "2-unmuted.ts"]);
        assert_eq!(uris(30, 40), ["3.ts"]);
        assert_eq!(uris(0, 100), ["0.ts", "1.ts", "2-unmuted.ts", "3.ts"]);
        assert!(uris(40, 50).is_empty());
    }

    #[test]
    fn segment_start_is_its_position_in_the_vod() {
        let segments = select_segments(PLAYLIST, ClipRange { start: 15, end: 32 }).unwrap();
        let starts: Vec<f64> = segments.iter().map(|s| s.start).collect();
        assert_eq!(starts, [10.0, 20.0, 30.0]);
        assert_eq!(segments[2].duration, 4.5);
    }

    #[test]
    fn crlf_line_endings_are_accepted() {
        let playlist = PLAYLIST.replace('\n', "\r\n");
        let segments = select_segments(&playlist, ClipRange { start: 0, end: 10 }).unwrap();
        assert_eq!(segments[0].uri, "0.ts");
    }

    #[test]
    fn malformed_playlists_are_errors() {
        let range = ClipRange { start: 0, end: 10 };
        assert!(select_segments("#EXTINF:abc,\n0.ts\n", range).is_err());
        assert!(select_segments("#EXTINF:10.0,\n", range).is_err());
    }

    #[test]
    fn unmuted_segments_fall_back_to_other_names() {
        assert_eq!(segment_candidates("12.ts"), ["12.ts"]);
        assert_eq!(
            segment_candidates("12-unmuted.ts"),
            ["12-unmuted.ts", "12.ts", "12-muted.ts"]
        );
    }

    #[test]
    fn playlist_url_is_built_from_the_thumbnail_url() {
        let thumbnail = "https://static-cdn.jtvnw.net/cf_vods/d1m7jfoe9zdc1j/abc123_user_456_789/thumb/thumb0-%{width}x%{height}.jpg";
        assert_eq!(
            m3u8_url_from_thumbnail(thumbnail).as_deref(),
            Some(
                "https://d1m7jfoe9zdc1j.cloudfront.net/abc123_user_456_789/chunked/index-dvr.m3u8"
            )
        );
        assert_eq!(
            m3u8_url_from_thumbnail(
                "https://vod-secure.twitch.tv/_404/404_processing_%{width}x%{height}.png"
            ),
            None
        );
        assert_eq!(m3u8_url_from_thumbnail(""), None);
    }

    #[test]
    fn variant_is_found_by_quality_name() {
        let master = "#EXTM3U\n#EXT-X-STREAM-INF:BANDWIDTH=1\nhttps://example.com/x/720p60/index-dvr.m3u8\n\
            #EXT-X-STREAM-INF:BANDWIDTH=2\nhttps://example.com/x/chunked/index-dvr.m3u8\n";
        assert_eq!(
            variant_url(master, "chunked").unwrap(),
            "https://example.com/x/chunked/index-dvr.m3u8"
        );
        assert!(variant_url(master, "1080p").is_err());
    }

    #[test]
    fn base_url_ends_at_the_last_slash_of_the_path() {
        assert_eq!(
            base_url("https://a.example/x/chunked/index-dvr.m3u8"),
            "https://a.example/x/chunked/"
        );
        assert_eq!(
            base_url("https://a.example/x/index.m3u8?token=a/b"),
            "https://a.example/x/"
        );
    }
}
