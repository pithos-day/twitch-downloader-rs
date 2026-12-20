//! エモートの画像。

/// エモートの画像の形式。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EmoteFormat {
    Png,
    /// アニメーションするエモート
    Gif,
}

impl EmoteFormat {
    /// ファイルの先頭の数バイトから形式を判定する。
    pub fn detect(data: &[u8]) -> Self {
        if data.starts_with(b"GIF8") {
            Self::Gif
        } else {
            Self::Png
        }
    }

    pub fn extension(self) -> &'static str {
        match self {
            Self::Png => "png",
            Self::Gif => "gif",
        }
    }
}

/// ダウンロードしたエモート。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Emote {
    pub id: String,
    pub format: EmoteFormat,
    /// 画像ファイルの中身
    pub data: Vec<u8>,
}

impl Emote {
    /// 保存するときのファイル名 (`<id>.png` または `<id>.gif`)。
    pub fn file_name(&self) -> String {
        format!("{}.{}", self.id, self.format.extension())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn format_is_detected_from_the_magic_bytes() {
        assert_eq!(EmoteFormat::detect(b"GIF89a..."), EmoteFormat::Gif);
        assert_eq!(EmoteFormat::detect(b"\x89PNG\r\n\x1a\n"), EmoteFormat::Png);
        let emote = Emote {
            id: "25".into(),
            format: EmoteFormat::Gif,
            data: vec![],
        };
        assert_eq!(emote.file_name(), "25.gif");
    }
}
