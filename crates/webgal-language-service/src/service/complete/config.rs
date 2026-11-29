use std::ops;

use expression::ValueKind;
use lsp_types::*;
use path_tree::extension_of;
use webgal_language_core::resource::ResourceKind;

use crate::{
    project::Project,
    service::{
        Document,
        complete::{
            PrimaryCompletion,
            argument::{complete_file, try_complete_expression},
            make_span,
        },
        document_config_entry,
    },
};

/// 配置项名称 + 类型 + 补全项 (首项为默认项) (升序)
#[allow(clippy::type_complexity)]
const CONFIG_ENTRIES: &[(&str, &str, Option<(CompletionItemKind, &[&str])>)] = &[
    (
        "Cubism_Memory_Reserved_Size_MB",
        "Live2D 预留内存",
        Some((CompletionItemKind::CONSTANT, &["32", "64", "128"])),
    ),
    (
        "Default_Language",
        "默认语言",
        Some((
            CompletionItemKind::ENUM_MEMBER,
            &["zh_CN", "zh_TW", "en", "ja", "fr", "de", "pt_BR", "ko"],
        )),
    ),
    (
        "Enable_Appreciation",
        "启用鉴赏",
        Some((CompletionItemKind::ENUM_MEMBER, &["true", "false"])),
    ),
    (
        "Enable_Continue",
        "标题界面显示「继续游戏」",
        Some((CompletionItemKind::ENUM_MEMBER, &["true", "false"])),
    ),
    (
        "Enable_flowchart",
        "启用流程图",
        Some((CompletionItemKind::ENUM_MEMBER, &["false", "true"])),
    ),
    (
        "Flowchart_Locked_Node_Visibility",
        "流程图未解锁节点显示方式",
        Some((CompletionItemKind::ENUM_MEMBER, &["node", "all", "none"])),
    ),
    (
        "Game_Logo",
        "游戏 Logo (启动图)",
        Some((CompletionItemKind::FILE, &["background"])),
    ),
    ("Game_key", "游戏识别码", None),
    ("Game_name", "游戏名称", None),
    (
        "Legacy_Expression_Blend_Mode",
        "启用 Live2D 旧表情混合模式",
        Some((CompletionItemKind::ENUM_MEMBER, &["false", "true"])),
    ),
    ("Line_height", "文本框行高", None),
    ("Max_line", "文本框最大显示行数", None),
    (
        "Show_panic",
        "启用紧急回避",
        Some((CompletionItemKind::ENUM_MEMBER, &["true", "false"])),
    ),
    ("Steam_AppID", "Steam 应用 ID", None),
    (
        "Title_bgm",
        "标题背景音乐",
        Some((CompletionItemKind::FILE, &["bgm"])),
    ),
    (
        "Title_img",
        "标题图片",
        Some((CompletionItemKind::FILE, &["background"])),
    ),
];

/// 补全配置项名称
pub fn complete_config_name(
    span: ops::Range<usize>,
    position: Position,
    project: &Project,
) -> Vec<PrimaryCompletion> {
    let span = make_span(position, position.character as usize - span.start);

    // 常规配置项
    let config_completions =
        CONFIG_ENTRIES
            .iter()
            .map(|(name, description, ..)| PrimaryCompletion {
                name: name.to_string(),
                kind: CompletionItemKind::PROPERTY,
                description: Some(description.to_string()),
                document: document_config_entry(name).map(Document::to_markdown),
                sort_key: Some(format!("a{name}")),
                span,
                insert_text: Some(format!("{name}:")),
            });

    // 变量配置项
    let variable_completions =
        project
            .variable()
            .iter()
            .map(|(name, variable)| PrimaryCompletion {
                name: name.clone(),
                kind: CompletionItemKind::VARIABLE,
                description: variable.kind.as_kind().as_ref().map(ValueKind::to_string),
                document: None,
                sort_key: Some(format!("b{name}")),
                span,
                insert_text: Some(format!("{name}:")),
            });

    config_completions.chain(variable_completions).collect()
}

/// 补全配置项值
pub fn complete_config_value(
    name: &str,
    value: &str,
    span: ops::Range<usize>,
    position: Position,
    project: &Project,
) -> Vec<PrimaryCompletion> {
    let full_span = make_span(position, position.character as usize - span.start);
    let entry = CONFIG_ENTRIES
        .binary_search_by(|(probe, ..)| probe.cmp(&name))
        .ok()
        .map(|index| CONFIG_ENTRIES[index]);

    // 路径补全项
    if let Some((_, _, Some((CompletionItemKind::FILE, root)))) = entry {
        let input = value.rsplit_once('|').map_or(value, |(_, s)| s);
        let root = root.first().expect("路径补全项应提供根目录");

        macro_rules! describe_file {
            ($kind:ident, $name:literal) => {
                |name, _| {
                    (
                        CompletionItemKind::FILE,
                        if let Some(extension) = extension_of(name)
                            && ResourceKind::$kind.is_extension_relevant(extension)
                        {
                            $name.to_string()
                        } else {
                            "".to_string()
                        },
                    )
                }
            };
        }

        return match *root {
            "background" => complete_file(
                &project.resource().background,
                describe_file!(Background, "图片"),
                input,
                position,
            ),
            "bgm" => complete_file(
                &project.resource().bgm,
                describe_file!(Bgm, "音频"),
                input,
                position,
            ),
            _ => unreachable!("路径补全根目录未处理"),
        };
    }

    // 常规补全项
    if let Some((_, _, Some((kind, options)))) = entry
        && kind != CompletionItemKind::FILE
    {
        return options
            .iter()
            .enumerate()
            .map(|(i, option)| PrimaryCompletion {
                name: option.to_string(),
                kind,
                description: None,
                document: None,
                sort_key: Some(format!("{i:016x}")),
                span: full_span,
                insert_text: None,
            })
            .collect();
    }

    if entry.is_some() {
        return Vec::default();
    }

    // 表达式补全项
    try_complete_expression(value, position, project.variable()).unwrap_or_default()
}
