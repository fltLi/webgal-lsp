//! 游戏配置

use std::{collections::HashSet, fmt, ops::Range};

use derive_more::{Deref, DerefMut, From, Into, IntoIterator};
#[cfg(feature = "serde")]
use serde::Serialize;

use crate::util::span_of;

// TODO: 为配置文件添加 `nolint` 支持

// -------- entry --------

/// 配置条目信息打包
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash, Deref)]
#[cfg_attr(feature = "serde", derive(Serialize), serde(rename_all = "camelCase"))]
pub struct ConfigInfo {
    #[deref]
    pub content: String,
    pub entry: ConfigEntry,
    pub span: ConfigSpan,
}

/// 配置条目, 可表示配置 / 注释 / 空行
#[derive(Debug, Clone, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[cfg_attr(feature = "serde", derive(Serialize), serde(rename_all = "camelCase"))]
pub struct ConfigEntry {
    pub name: String,
    pub value: String,
    pub comment: String,
}

/// 配置条目内部位置, 可表示配置 / 注释 / 空行
///
/// # Behavior
/// * 区间以原始行为基准 (含行首缩进), 单位为 UTF-8 字节.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(Serialize), serde(rename_all = "camelCase"))]
pub struct ConfigSpan {
    pub name: Range<usize>,
    pub value: Option<Range<usize>>,
    pub comment: Option<Range<usize>>,
}

impl ConfigInfo {
    /// 解析单条配置
    #[allow(clippy::should_implement_trait)]
    pub fn from_str(line: &str) -> Self {
        let (entry, span) = ConfigEntry::from_str(line);
        Self {
            content: line.to_string(),
            entry,
            span,
        }
    }
}

impl fmt::Display for ConfigInfo {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        self.entry.fmt(f)
    }
}

impl ConfigEntry {
    /// 解析单条配置
    #[allow(clippy::should_implement_trait)]
    pub fn from_str(line: &str) -> (Self, ConfigSpan) {
        let span = ConfigSpan::from_str(line);
        let config = Self::from_span(line, &span);
        (config, span)
    }

    /// 从位置描述解析单条配置
    ///
    /// # Panics
    /// 该函数假设 `span` 与 `line` 对应, 当字符串切片非法时 panic.
    pub fn from_span(line: &str, span: &ConfigSpan) -> Self {
        Self {
            name: line[span.name.clone()].to_string(),
            value: span
                .value
                .as_ref()
                .map_or("", |value_span| &line[value_span.clone()])
                .to_string(),
            comment: span
                .comment
                .as_ref()
                .map_or("", |comment_span| &line[comment_span.clone()])
                .to_string(),
        }
    }

    pub fn is_config(&self) -> bool {
        !self.name.is_empty() && !self.value.is_empty()
    }

    pub fn is_comment(&self) -> bool {
        !self.is_config() && !self.comment.is_empty()
    }

    pub fn is_empty(&self) -> bool {
        !self.is_config() && self.comment.is_empty()
    }
}

impl fmt::Display for ConfigEntry {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        if self.is_empty() {
            Ok(())
        } else if self.is_comment() {
            write!(f, "; {}", self.comment)
        } else if self.comment.is_empty() {
            write!(f, "{}:{};", self.name, self.value)
        } else {
            write!(f, "{}:{}; {}", self.name, self.value, self.comment)
        }
    }
}

impl ConfigSpan {
    /// 解析单条配置
    ///
    /// # Behavior
    /// * 区间以传入的原始行为基准, 保留行首缩进, 便于直接换算 LSP 列号.
    /// * 未出现的字段为 `None`.
    #[allow(clippy::should_implement_trait)]
    pub fn from_str(line: &str) -> Self {
        let content = line.trim();
        let (body, comment) = content
            .split_once(';')
            .map_or((content, None), |(body, comment)| {
                (body.trim_end(), Some(comment.trim_start()))
            });
        let (name, value) = body.split_once(':').map_or((body, None), |(name, value)| {
            (name.trim_end(), Some(value.trim_start()))
        });
        Self {
            name: span_of(line, name),
            value: value.map(|value| span_of(line, value)),
            comment: comment.map(|comment| span_of(line, comment)),
        }
    }
}

// -------- config --------

/// 配置列表
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash, From, Into, IntoIterator, Deref, DerefMut)]
#[cfg_attr(feature = "serde", derive(Serialize), serde(rename_all = "camelCase"))]
pub struct Config(Vec<ConfigInfo>);

impl Config {
    /// 解析配置列表
    ///
    /// # Behavior
    /// * 跨行配置的解析与 WebGAL 实际行为不符.
    #[allow(clippy::should_implement_trait)]
    pub fn from_str(config: &str) -> Self {
        Self(config.lines().map(ConfigInfo::from_str).collect())
    }

    /// 查找指定配置
    ///
    /// 从后往前遍历查找, 配置及其下标.
    pub fn get_config(&self, name: &str) -> Option<(usize, &ConfigEntry, &ConfigSpan)> {
        self.iter()
            .enumerate()
            .rev()
            .find(|(_, info)| info.entry.name == name)
            .map(|(i, info)| (i, &info.entry, &info.span))
    }

    /// 返回注释重复配置项, 移除连续空行的新配置
    pub fn dedup(&self) -> Self {
        let mut last_is_empty = true; // 移除首个空行
        let mut configs = HashSet::new();

        let infos = self
            .iter()
            .filter_map(|info| {
                let mut keep = true;

                if info.entry.is_empty() {
                    keep &= !last_is_empty;
                    last_is_empty = true;
                } else {
                    last_is_empty = false;
                }

                if !keep {
                    return None;
                }

                let mut info = info.clone();
                if info.entry.is_config() && !configs.insert(info.entry.name.clone()) {
                    let comment = format!("[duplicate] {}", info.entry);
                    let comment_end = info
                        .span
                        .comment
                        .as_ref()
                        .or(info.span.value.as_ref())
                        .map_or(info.span.name.end, |range| range.end);
                    info.entry = ConfigEntry {
                        comment,
                        ..Default::default()
                    };
                    info.span = ConfigSpan {
                        name: info.span.name.start..info.span.name.start,
                        value: None,
                        comment: Some(info.span.name.start..comment_end),
                    };
                }
                Some(info)
            })
            .collect();
        Self(infos)
    }
}

impl fmt::Display for Config {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        self.iter().try_for_each(|entry| writeln!(f, "{entry}"))
    }
}

#[cfg(test)]
mod tests {
    // This module is generated by AI.

    use super::*;

    /// 区间应能切回条目字段, 且以原始行 (含缩进) 为基准
    fn assert_span_matches(line: &str, entry: &ConfigEntry, span: &ConfigSpan) {
        assert_eq!(&line[span.name.clone()], entry.name.as_str());
        assert_eq!(
            span.value.as_ref().map_or("", |range| &line[range.clone()]),
            entry.value.as_str()
        );
        assert_eq!(
            span.comment
                .as_ref()
                .map_or("", |range| &line[range.clone()]),
            entry.comment.as_str()
        );
    }

    // -------- ConfigEntry --------

    #[test]
    fn entry_parse_and_display() {
        let (entry, span) = ConfigEntry::from_str("key:value; comment");
        assert_eq!(entry.name, "key");
        assert_eq!(entry.value, "value");
        assert_eq!(entry.comment, "comment");
        assert_eq!(span.name, 0..3);
        assert_eq!(span.value, Some(4..9));
        assert_eq!(span.comment, Some(11..18));
        assert_eq!(entry.to_string(), "key:value; comment");

        let (entry, span) = ConfigEntry::from_str("key:value");
        assert_eq!(entry.value, "value");
        assert_eq!(entry.comment, "");
        assert_eq!(span.comment, None);
        assert_eq!(entry.to_string(), "key:value;");

        // 分号后的空白不算注释内容
        let (entry, _) = ConfigEntry::from_str("key:value;   ");
        assert_eq!(entry.comment, "");
        assert_eq!(entry.to_string(), "key:value;");
    }

    #[test]
    fn entry_parse_offsets_include_leading_whitespace() {
        let line = " \t Title_img : ext/cover-16x9.png ; cover ";
        let (entry, span) = ConfigEntry::from_str(line);
        assert_eq!(entry.name, "Title_img");
        assert_eq!(entry.value, "ext/cover-16x9.png");
        assert_eq!(entry.comment, "cover");
        assert_eq!(span.name, 3..12);
        assert_eq!(span.value, Some(15..33));
        assert_eq!(span.comment, Some(36..41));
        assert_span_matches(line, &entry, &span);
    }

    #[test]
    fn entry_parse_offsets_are_utf8_bytes() {
        let line = "名称 : 值 ; 注释";
        let (entry, span) = ConfigEntry::from_str(line);
        assert_eq!(entry.name, "名称");
        assert_eq!(entry.value, "值");
        assert_eq!(entry.comment, "注释");
        assert_eq!(span.name, 0..6);
        assert_eq!(span.value, Some(9..12));
        assert_eq!(span.comment, Some(15..21));
        assert_span_matches(line, &entry, &span);
    }

    #[test]
    fn entry_flags() {
        let config = ConfigEntry::from_str("a:b; c").0;
        assert!(config.is_config());
        assert!(!config.is_comment());
        assert!(!config.is_empty());

        let comment = ConfigEntry::from_str("; just a comment").0;
        assert!(!comment.is_config());
        assert!(comment.is_comment());
        assert!(!comment.is_empty());

        let empty = ConfigEntry::from_str("").0;
        assert!(!empty.is_config());
        assert!(!empty.is_comment());
        assert!(empty.is_empty());

        // 缺值的配置行与旧模型一致, 视作空行
        let missing_value = ConfigEntry::from_str("key:").0;
        assert!(missing_value.is_empty());
    }

    #[test]
    fn entry_comment_only_has_no_name_or_value() {
        let (entry, span) = ConfigEntry::from_str("; comment");
        assert!(entry.name.is_empty());
        assert_eq!(entry.comment, "comment");
        assert!(span.name.is_empty());
        assert_eq!(span.value, None);
        assert_eq!(span.comment, Some(2..9));
    }

    #[test]
    fn entry_blank_line_has_empty_span() {
        let (entry, span) = ConfigEntry::from_str("");
        assert!(entry.is_empty());
        assert!(span.name.is_empty());
        assert_eq!(span.value, None);
        assert_eq!(span.comment, None);

        let (entry, span) = ConfigEntry::from_str("   ");
        assert!(entry.is_empty());
        assert!(span.name.is_empty());
        assert_eq!(span.value, None);
        assert_eq!(span.comment, None);
    }

    #[test]
    fn span_parse_marks_missing_fields_none() {
        let span = ConfigSpan::from_str("key:value");
        assert_eq!(span.name, 0..3);
        assert_eq!(span.value, Some(4..9));
        assert_eq!(span.comment, None);

        let span = ConfigSpan::from_str("; comment");
        assert_eq!(span.name, 0..0);
        assert_eq!(span.value, None);
        assert_eq!(span.comment, Some(2..9));
    }

    // -------- Config --------

    #[test]
    fn config_from_str_parses_lines() {
        let input = "\
Game_name:test;
; comment line
Game_key:abc;
";
        let config = Config::from_str(input);
        assert_eq!(config.len(), 3);
        assert_eq!(config[0].entry.name, "Game_name");
        assert_eq!(config[0].entry.value, "test");
        assert_eq!(config[1].entry.name, "");
        assert_eq!(config[1].entry.comment, "comment line");
        assert_eq!(config[2].entry.name, "Game_key");
        assert_eq!(config[2].entry.value, "abc");
        assert_eq!(config[2].span.name, 0..8);
    }

    #[test]
    fn config_iter_bundles_entries_and_spans() {
        let config = Config::from_str("a:1;\nb:2;");
        let infos: Vec<_> = config.iter().collect();
        assert_eq!(infos.len(), 2);
        assert_eq!(infos[0].entry.name, "a");
        assert_eq!(infos[0].span.name, 0..1);
        assert_eq!(infos[1].entry.name, "b");
        assert_eq!(infos[1].span.name, 0..1);
    }

    #[test]
    fn config_into_iter_owned() {
        let config = Config::from_str("a:1;\nb:2;");
        let infos: Vec<_> = config.into_iter().collect();
        assert_eq!(infos.len(), 2);
        assert_eq!(infos[1].entry.value, "2");
        assert_eq!(infos[1].span.value, Some(2..3));
    }

    #[test]
    fn config_get_config_finds_last_occurrence() {
        let input = "\
key1:1;
key2:2;
key1:3;
";
        let config = Config::from_str(input);
        let (idx, entry, span) = config.get_config("key1").unwrap();
        assert_eq!(idx, 2);
        assert_eq!(entry.value, "3");
        assert_eq!(span.value, Some(5..6));
        assert!(config.get_config("missing").is_none());
    }

    // -------- dedup --------

    #[test]
    fn config_dedup_removes_duplicate_configs_to_comments() {
        let input = "\
key1:1;
key2:2;
key1:3;
key2:4;
";
        let config = Config::from_str(input);
        let deduped = config.dedup();

        // 只有第一次出现的 key1 和 key2 保留为配置, 其余变为注释
        assert_eq!(deduped.len(), 4);
        assert!(deduped[0].entry.is_config());
        assert_eq!(deduped[0].entry.name, "key1");
        assert_eq!(deduped[0].entry.value, "1");

        assert!(deduped[1].entry.is_config());
        assert_eq!(deduped[1].entry.name, "key2");
        assert_eq!(deduped[1].entry.value, "2");

        // 重复项变成注释
        assert!(deduped[2].entry.is_comment());
        assert_eq!(deduped[2].entry.comment, "[duplicate] key1:3;");
        assert!(deduped[3].entry.is_comment());
        assert_eq!(deduped[3].entry.comment, "[duplicate] key2:4;");

        // 原配置不受影响
        assert!(config[2].entry.is_config());
    }

    #[test]
    fn config_dedup_duplicate_span_covers_original_line() {
        let duplicate_line = "  key1:2;";
        let input = format!("key1:1;\n{duplicate_line}");
        let deduped = Config::from_str(&input).dedup();

        let info = &deduped[1];
        assert_eq!(info.entry.comment, "[duplicate] key1:2;");
        assert!(info.span.name.is_empty());
        assert_eq!(info.span.value, None);
        let comment = info.span.comment.as_ref().unwrap();
        assert_eq!(&duplicate_line[comment.clone()], "key1:2;");
    }

    #[test]
    fn config_dedup_removes_consecutive_empty_lines() {
        let input = "\
key1:1;

; comment

key2:2;
";
        let config = Config::from_str(input);
        let deduped = config.dedup();

        // 连续空行只保留一个
        assert_eq!(deduped.len(), 5);
        assert!(deduped[0].entry.is_config());
        assert!(deduped[1].entry.is_empty());
        assert!(deduped[2].entry.is_comment());
        assert!(deduped[3].entry.is_empty());
        assert!(deduped[4].entry.is_config());
    }

    #[test]
    fn config_dedup_removes_leading_and_trailing_empty_lines() {
        let config = Config::from_str("\n\nkey:value;\n\n");
        let deduped = config.dedup();

        // 前导空行被移除, 尾随空行只保留一个
        assert_eq!(deduped.len(), 2);
        assert!(deduped[0].entry.is_config());
        assert_eq!(deduped[0].entry.value, "value");
        assert!(deduped[1].entry.is_empty());
    }

    #[test]
    fn config_dedup_preserves_order() {
        let config = Config::from_str("z:1;\na:2;\nm:3;");
        let deduped = config.dedup();
        let names: Vec<_> = deduped
            .iter()
            .map(|info| info.entry.name.as_str())
            .collect();
        assert_eq!(names, vec!["z", "a", "m"]);
    }

    #[test]
    fn config_dedup_is_idempotent() {
        let config = Config::from_str("a:1;\n\na:2;\n\n\nb:3;\n");
        let once = config.dedup();
        let twice = once.dedup();
        assert_eq!(once, twice);
    }

    // -------- 往返 --------

    #[test]
    fn config_display_roundtrip() {
        let input = "\
key1:value1; comment1
key2:value2;
; standalone comment

";
        let config = Config::from_str(input);
        let reparsed = Config::from_str(&config.to_string());
        let entries = |config: &Config| {
            config
                .iter()
                .map(|info| info.entry.clone())
                .collect::<Vec<_>>()
        };
        assert_eq!(entries(&reparsed), entries(&config));
    }

    #[cfg(feature = "serde")]
    #[test]
    fn config_serializes_bundled_infos() {
        let config = Config::from_str("key:value; comment");
        let json = serde_json::to_value(&config).unwrap();
        assert_eq!(
            json,
            serde_json::json!([{
                "content": "key:value; comment",
                "entry": { "name": "key", "value": "value", "comment": "comment" },
                "span": {
                    "name": { "start": 0, "end": 3 },
                    "value": { "start": 4, "end": 9 },
                    "comment": { "start": 11, "end": 18 },
                },
            }])
        );
    }
}
