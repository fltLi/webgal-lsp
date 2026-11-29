use std::{collections::HashMap, fmt};

use lsp_types::*;
use once_cell::sync::Lazy;
use serde::Deserialize;
use webgal_language_core::{
    config::Config,
    sentence::{Scene, Sentence, SentenceInfo, SentenceLocation},
};

pub fn document_capability() -> HoverProviderCapability {
    HoverProviderCapability::Simple(true)
}

/// 配置文件悬浮文档
pub fn document_config(config: &Config, position: Position) -> Option<Hover> {
    let entry = config.entries().get(position.line as usize)?;
    let span = config.spans().get(position.line as usize)?;
    if !span.name.contains(&(position.character as usize)) {
        return None;
    }
    document_config_entry(&entry.name).map(|document| Hover {
        contents: HoverContents::Markup(document.to_markdown()),
        range: None, // TODO: 设置区间
    })
}

/// 悬浮文档
pub fn document(scene: &Scene, position: Position) -> Option<Hover> {
    // 定位输入
    let SentenceInfo {
        primary, sentence, ..
    } = scene.sentences().get(position.line as usize)?;

    // 查询文档
    let command = match sentence {
        Sentence::Say(_) => "say",
        Sentence::Comment(_) => "comment",
        _ => primary.command,
    };
    let documentation = match primary.locate(position.character as usize) {
        SentenceLocation::Command(..) => document_command(command),
        SentenceLocation::Content(..) => None, // 主参数不弹出悬浮文档, 减少干扰
        SentenceLocation::ArgumentName(_, name, ..) => document_argument(command, name),
        SentenceLocation::ArgumentValue(..) => None,
        SentenceLocation::Comment(..) => None,
        SentenceLocation::Other if matches!(sentence, Sentence::Comment(_)) => {
            document_comment_sentence()
        }
        SentenceLocation::Other => None,
    };
    documentation.map(|document| Hover {
        contents: HoverContents::Markup(document.to_markdown()),
        range: None, // TODO: 设置区间
    })
}

static CONFIG_DOCUMENT: Lazy<HashMap<String, Document>> = Lazy::new(|| {
    serde_json::from_str(include_str!("../../data/config-document.json"))
        .expect("WebGAL 配置离线文档 JSON 解析失败")
});

static DOCUMENT: Lazy<HashMap<String, SentenceDocument>> = Lazy::new(|| {
    serde_json::from_str(include_str!("../../data/document.json"))
        .expect("WebGAL 离线文档 JSON 解析失败")
});

pub(crate) fn document_config_entry(name: &str) -> Option<&'static Document> {
    CONFIG_DOCUMENT.get(name)
}

pub(crate) fn document_command(command: &str) -> Option<&'static Document> {
    DOCUMENT.get(command).map(|sentence| &sentence.command)
}

#[allow(dead_code)]
pub(crate) fn document_content(command: &str) -> Option<&'static Document> {
    DOCUMENT.get(command).map(|sentence| &sentence.content)
}

pub(crate) fn document_argument(command: &str, name: &str) -> Option<&'static Document> {
    DOCUMENT
        .get(command)
        .and_then(|sentence| sentence.arguments.get(name))
}

pub(crate) fn document_comment_sentence() -> Option<&'static Document> {
    DOCUMENT.get("comment").map(|sentence| &sentence.command)
}

#[derive(Deserialize)]
struct SentenceDocument {
    command: Document,
    content: Document,
    arguments: HashMap<String, Document>,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Deserialize)]
pub(crate) struct Document {
    pub link: String,
    pub document: String,
}

impl Document {
    pub(crate) fn to_markdown(&self) -> MarkupContent {
        MarkupContent {
            kind: MarkupKind::Markdown,
            value: self.to_string(),
        }
    }
}

impl fmt::Display for Document {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(&self.document)?;
        write!(
            f,
            "\n\n---\nWebGAL 官方文档: [{}]({})",
            self.link, self.link
        )
    }
}
