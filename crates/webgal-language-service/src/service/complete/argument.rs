use std::hash::Hash;

use count::HashCounter;
use expression::ValueKind;
use json_language_service::{Schema, ToJsonSchema};
use lsp_types::*;
use once_cell::sync::Lazy;
use path_tree::{Folder, Node, PATH_SEPARATORS, extension_of};
use webgal_language_core::{
    dispatch_sentence,
    element::{
        AnimationList, FigureSide, Forward, Live2dBlink, Live2dFocus, Transform, VariableKind,
    },
    resource::{FigureInfo, FigureKind, Live2dModelKind, ResourceKind},
    sentence::*,
    util::{rsplit_once_escaped, split_once_escaped},
};

use crate::{
    project::{Project, VariableTable},
    service::{
        Document,
        complete::{PrimaryCompletion, make_span},
        document_argument,
    },
};

/// 语句的代码补全服务
///
/// 为 [`webgal_language_core::sentence::Sentence`] 枚举项及其自身实现.
pub trait Complete {
    /// 补全主参数
    #[allow(unused_variables)]
    fn complete_content(
        &self,
        input: &str,
        position: Position,
        project: &Project,
    ) -> Vec<PrimaryCompletion> {
        Default::default()
    }

    /// 补全参数名
    #[allow(unused_variables)]
    fn complete_argument_name(
        &self,
        input: &str,
        position: Position,
        project: &Project,
    ) -> Vec<PrimaryCompletion> {
        Default::default()
    }

    /// 补全参数值
    #[allow(unused_variables)]
    fn complete_argument_value(
        &self,
        name: &str,
        input: &str,
        position: Position,
        project: &Project,
    ) -> Vec<PrimaryCompletion> {
        Default::default()
    }
}

impl Complete for Sentence {
    fn complete_content(
        &self,
        input: &str,
        position: Position,
        project: &Project,
    ) -> Vec<PrimaryCompletion> {
        dispatch_sentence!(self.complete_content(input, position, project))
    }

    fn complete_argument_name(
        &self,
        input: &str,
        position: Position,
        project: &Project,
    ) -> Vec<PrimaryCompletion> {
        dispatch_sentence!(self.complete_argument_name(input, position, project))
    }

    fn complete_argument_value(
        &self,
        name: &str,
        input: &str,
        position: Position,
        project: &Project,
    ) -> Vec<PrimaryCompletion> {
        dispatch_sentence!(self.complete_argument_value(name, input, position, project))
    }
}

/// 补全文件目录
pub fn complete_file<T, F>(
    folder: &Folder<T>,
    describe: F,
    input: &str,
    position: Position,
) -> Vec<PrimaryCompletion>
where
    F: Fn(&str, &T) -> (CompletionItemKind, String),
{
    let (parent, current) = input.rsplit_once(PATH_SEPARATORS).unwrap_or(("", input));
    let folder = if parent.is_empty() {
        folder
    } else {
        match folder.get(parent).and_then(Node::as_folder) {
            Some(folder) => folder,
            None => return Vec::default(),
        }
    };

    folder
        .iter()
        .map(|(name, node)| {
            let span = make_span(position, current.len());
            match node {
                Node::Item(item) => {
                    let (kind, description) = describe(name, item);
                    PrimaryCompletion {
                        name: name.to_string(),
                        kind,
                        description: Some(description),
                        document: None,
                        sort_key: Some(format!("d{name}")),
                        span,
                        insert_text: None,
                    }
                }
                Node::Folder(_) => PrimaryCompletion {
                    name: name.to_string(),
                    kind: CompletionItemKind::FOLDER,
                    description: None,
                    document: None,
                    sort_key: Some(format!("c{name}")),
                    span,
                    insert_text: Some(format!("{name}/")),
                },
            }
        })
        .collect()
}

fn complete_enum<I, N, D>(
    iter: I,
    kind: CompletionItemKind,
    input: &str,
    position: Position,
) -> Vec<PrimaryCompletion>
where
    I: IntoIterator<Item = (N, D)>,
    N: AsRef<str>,
    D: AsRef<str>,
{
    complete_enum_with_order(
        iter.into_iter()
            .enumerate()
            .map(|(i, (name, description))| (i, name, description)),
        kind,
        input,
        position,
    )
}

/// 补全枚举迭代器
fn complete_enum_with_order<I, N, D>(
    iter: I,
    kind: CompletionItemKind,
    input: &str,
    position: Position,
) -> Vec<PrimaryCompletion>
where
    I: IntoIterator<Item = (usize, N, D)>,
    N: AsRef<str>,
    D: AsRef<str>,
{
    iter.into_iter()
        .map(|(i, name, description)| {
            let name = name.as_ref();
            PrimaryCompletion {
                name: name.to_string(),
                kind,
                description: Some(description.as_ref().to_string()),
                document: None,
                sort_key: Some(format!("{i:016x}{name}")),
                span: make_span(position, input.len()),
                insert_text: None,
            }
        })
        .collect()
}

fn complete_image_figure_file(
    description: &str,
    input: &str,
    position: Position,
    project: &Project,
) -> Vec<PrimaryCompletion> {
    complete_file(
        &project.resource().figure,
        |_, info| {
            (
                CompletionItemKind::FILE,
                matches!(info, FigureInfo::Image)
                    .then_some(description)
                    .unwrap_or_default()
                    .to_string(),
            )
        },
        input,
        position,
    )
}

fn complete_scene_file(
    input: &str,
    position: Position,
    project: &Project,
) -> Vec<PrimaryCompletion> {
    complete_file(
        &project.resource().scene,
        |name, _| {
            (
                CompletionItemKind::FILE,
                if name.ends_with(".txt") {
                    "场景".to_string()
                } else {
                    Default::default()
                },
            )
        },
        input,
        position,
    )
}

fn complete_animation_enum(
    input: &str,
    position: Position,
    project: &Project,
) -> Vec<PrimaryCompletion> {
    complete_enum(
        project
            .resource()
            .animation
            .iter()
            .map(|(name, _)| (name.strip_suffix(".json").unwrap_or(name), "动画")),
        CompletionItemKind::ENUM_MEMBER,
        input,
        position,
    )
}

fn complete_ident_enum<T: Eq + Hash + AsRef<str>>(
    ident: &HashCounter<T>,
    description: &str,
    input: &str,
    position: Position,
) -> Vec<PrimaryCompletion> {
    complete_enum_with_order(
        ident
            .iter_with_count()
            .filter(|&(name, count)| count != 1 || name.as_ref() != input) // 过滤当前输入项
            .map(|(name, count)| (!count, name, description)),
        CompletionItemKind::VARIABLE,
        input,
        position,
    )
}

fn complete_duration_enum(
    description: &str,
    input: &str,
    position: Position,
    project: &Project,
) -> Vec<PrimaryCompletion> {
    complete_enum_with_order(
        project
            .ident()
            .duration
            .iter_with_count()
            .map(|(name, count)| (!count, name.to_string(), description)),
        CompletionItemKind::VARIABLE,
        input,
        position,
    )
}

fn complete_font_size_enum(input: &str, position: Position) -> Vec<PrimaryCompletion> {
    complete_enum(
        [("small", "小号"), ("medium", "中号"), ("large", "大号")],
        CompletionItemKind::ENUM_MEMBER,
        input,
        position,
    )
}

fn complete_ease_enum(input: &str, position: Position) -> Vec<PrimaryCompletion> {
    complete_enum(
        [
            ("linear", "线性"),
            ("easeIn", "缓入"),
            ("easeOut", "缓出"),
            ("easeInOut", "缓入缓出"),
            ("circIn", "圆形缓入"),
            ("circOut", "圆形缓出"),
            ("circInOut", "圆形缓入缓出"),
            ("backIn", "起点回弹"),
            ("backOut", "终点回弹"),
            ("backInOut", "起止回弹"),
            ("bounceIn", "起点弹跳"),
            ("bounceOut", "终点弹跳"),
            ("bounceInOut", "起止弹跳"),
            ("anticipate", "预先反向"),
        ],
        CompletionItemKind::ENUM_MEMBER,
        input,
        position,
    )
}

fn complete_variables(
    input: &str,
    position: Position,
    variables: &VariableTable,
) -> Vec<PrimaryCompletion> {
    // TODO: 支持变量文档注释
    variables
        .iter()
        .map(|(name, variable)| PrimaryCompletion {
            name: name.to_string(),
            kind: CompletionItemKind::VARIABLE,
            description: variable.kind.as_kind().as_ref().map(ValueKind::to_string),
            document: None,
            sort_key: Some(format!("b{name}")),
            span: make_span(position, input.len()),
            insert_text: None,
        })
        .collect()
}

pub fn try_complete_interpolate(
    input: &str,
    position: Position,
    variables: &VariableTable,
) -> Option<Vec<PrimaryCompletion>> {
    if let Some((_, input)) = input.rsplit_once('{')
        && !input.contains('}')
    {
        Some(complete_variables(input, position, variables))
    } else {
        None
    }
}

/// 提取表达式末尾的变量 token
///
/// # Behavior
/// * 表达式变量名允许包含中文等非 ASCII 字符, 也允许在首字符之后包含数字.
/// * 以数字开头的 token 按字面量处理, 不作为变量返回.
pub fn trailing_variable(input: &str) -> Option<&str> {
    const RESERVED: &[char] = &[
        '+', '-', '*', '/', '%', '<', '>', '=', '!', '&', '|', '?', ':', ',', '(', ')',
    ];

    let token = input
        .trim_end()
        .rsplit(|character: char| character.is_whitespace() || RESERVED.contains(&character))
        .next()?
        .trim();

    let first = token.chars().next()?;
    (!first.is_ascii_digit()).then_some(token)
}

pub fn try_complete_expression(
    input: &str,
    position: Position,
    variables: &VariableTable,
) -> Option<Vec<PrimaryCompletion>> {
    Some(complete_variables(
        trailing_variable(input)?,
        position,
        variables,
    ))
}

fn live2d_blink_json_schema() -> &'static Schema {
    static SCHEMA: Lazy<Schema> = Lazy::new(Live2dBlink::schema);
    &SCHEMA
}

fn live2d_focus_json_schema() -> &'static Schema {
    static SCHEMA: Lazy<Schema> = Lazy::new(Live2dFocus::schema);
    &SCHEMA
}

fn transform_json_schema() -> &'static Schema {
    static SCHEMA: Lazy<Schema> = Lazy::new(Transform::schema);
    &SCHEMA
}

fn animation_list_json_schema() -> &'static Schema {
    static SCHEMA: Lazy<Schema> = Lazy::new(AnimationList::schema);
    &SCHEMA
}

macro_rules! complete_argument_name_collect {
    (
        ($command:literal, $input:ident, $position:ident):
        {$($guard:expr => ($name:literal, $insert:literal, $description:literal)),* $(,)?}
    ) => {{
        let mut completions = Vec::new();
        $(
            if $guard {
                completions.push(PrimaryCompletion {
                    name: $name.to_string(),
                    kind: CompletionItemKind::PROPERTY,
                    description: Some($description.to_string()),
                    document: document_argument($command, $name).map(Document::to_markdown),
                    sort_key: Some(format!("a{}", $name)),
                    span: make_span($position, $input.len()),
                    insert_text: Some($insert.to_string()),
                });
            }
        )*
        completions
    }};
}

// -------- 常规演出 --------

impl Complete for SaySentence {
    fn complete_content(
        &self,
        input: &str,
        position: Position,
        project: &Project,
    ) -> Vec<PrimaryCompletion> {
        try_complete_interpolate(input, position, project.variable()).unwrap_or_default()
    }

    fn complete_argument_name(
        &self,
        input: &str,
        position: Position,
        project: &Project,
    ) -> Vec<PrimaryCompletion> {
        // 补全参数
        let mut arguments = complete_argument_name_collect! {
            ("say", input, position): {
                self.speaker.is_none() => ("speaker", "speaker=", "人物"),
                self.vocal.is_none() => ("vocal", "vocal=", "播放语音"),
                self.figure.is_none() => ("figureId", "figureId=", "指定立绘 ID"),
                self.figure.is_none() => ("center", "center", "指定中间立绘"),
                self.figure.is_none() => ("left", "left", "指定左侧立绘"),
                self.figure.is_none() => ("left13", "left13", "指定左侧 1/3 立绘"),
                self.figure.is_none() => ("left14", "left14", "指定左侧 1/4 立绘"),
                self.figure.is_none() => ("right", "right", "指定右侧立绘"),
                self.figure.is_none() => ("right13", "right13", "指定右侧 1/3 立绘"),
                self.figure.is_none() => ("right14", "right14", "指定右侧 1/4 立绘"),
                self.font_size == Default::default() => ("fontSize", "fontSize=", "字体大小"),
                !self.concat => ("concat", "concat", "将该对话与上一句连接"),
                !self.notend => ("notend", "notend", "文字展示完执行下一句"),
                self.when.is_none() => ("when", "when=", "条件执行"),
            }
        };

        // 补全语音
        let mut vocal = complete_file(
            &project.resource().vocal,
            |_, _| (CompletionItemKind::FILE, "语音".to_string()),
            input,
            position,
        );

        arguments.append(&mut vocal);
        arguments
    }

    fn complete_argument_value(
        &self,
        name: &str,
        input: &str,
        position: Position,
        project: &Project,
    ) -> Vec<PrimaryCompletion> {
        match name {
            "speaker" => try_complete_interpolate(input, position, project.variable())
                .unwrap_or_else(|| {
                    complete_ident_enum(&project.ident().speaker, "人物", input, position)
                }),
            "vocal" => complete_file(
                &project.resource().vocal,
                |_, _| (CompletionItemKind::FILE, "语音".to_string()),
                input,
                position,
            ),
            "figureId" => complete_ident_enum(&project.ident().id, "立绘 ID", input, position),
            "fontSize" => complete_font_size_enum(input, position),
            "when" => {
                try_complete_expression(input, position, project.variable()).unwrap_or_default()
            }
            _ => Vec::default(),
        }
    }
}

impl Complete for ChangeBackgroundSentence {
    fn complete_content(
        &self,
        input: &str,
        position: Position,
        project: &Project,
    ) -> Vec<PrimaryCompletion> {
        complete_file(
            &project.resource().background,
            |_, _| (CompletionItemKind::FILE, "背景".to_string()),
            input,
            position,
        )
    }

    fn complete_argument_name(
        &self,
        input: &str,
        position: Position,
        _project: &Project,
    ) -> Vec<PrimaryCompletion> {
        complete_argument_name_collect! {
            ("changeBg", input, position): {
                self.transform.is_none() => ("transform", "transform=", "设置变换效果"),
                self.enter.is_none() => ("enter", "enter=", "入场动画"),
                self.exit.is_none() => ("exit", "exit=", "退场动画"),
                self.ease == Default::default() => ("ease", "ease=", "缓动类型"),
                self.unlockname.is_none() => ("unlockname", "unlockname=", "鉴赏解锁名称"),
                self.series.is_none() => ("series", "series=", "鉴赏系列名称"),
                self.duration.is_none() => ("duration", "duration=", "持续时间 (ms)"),
                self.enter_duration.is_none() => ("enterDuration", "enterDuration=", "入场时长"),
                self.exit_duration.is_none() => ("exitDuration", "exitDuration=", "退场时长"),
                self.forward != Forward::Continue => ("continue", "continue", "继续执行"),
                self.forward != Forward::Next => ("next", "next", "连续执行"),
                self.when.is_none() => ("when", "when=", "条件执行"),
            }
        }
    }

    fn complete_argument_value(
        &self,
        name: &str,
        input: &str,
        position: Position,
        project: &Project,
    ) -> Vec<PrimaryCompletion> {
        match name {
            "transform" => transform_json_schema()
                .complete_lsp(input, position)
                .into_iter()
                .map(From::from)
                .collect(),
            "enter" => complete_animation_enum(input, position, project),
            "exit" => complete_animation_enum(input, position, project),
            "ease" => complete_ease_enum(input, position),
            "series" => complete_ident_enum(&project.ident().series, "鉴赏系列", input, position),
            "duration" => complete_duration_enum("持续时间 (ms)", input, position, project),
            "enterDuration" => complete_duration_enum("持续时间 (ms)", input, position, project),
            "exitDuration" => complete_duration_enum("持续时间 (ms)", input, position, project),
            "when" => {
                try_complete_expression(input, position, project.variable()).unwrap_or_default()
            }
            _ => Vec::default(),
        }
    }
}

impl Complete for ChangeFigureSentence {
    fn complete_content(
        &self,
        input: &str,
        position: Position,
        project: &Project,
    ) -> Vec<PrimaryCompletion> {
        fn is_image_figure(name: &str) -> bool {
            extension_of(name)
                .is_some_and(|extension| ResourceKind::Background.is_extension_relevant(extension))
        }

        complete_file(
            &project.resource().figure,
            |name, info| {
                (
                    CompletionItemKind::FILE,
                    match info {
                        FigureInfo::Image if is_image_figure(name) => "图片立绘",
                        FigureInfo::Image => "",
                        FigureInfo::Spine => "Spine 立绘",
                        FigureInfo::Live2d {
                            kind: Live2dModelKind::Cubism2,
                            ..
                        } => "Live2D Cubism2 立绘",
                        FigureInfo::Live2d {
                            kind: Live2dModelKind::Cubism3,
                            ..
                        } => "Live2D Cubism3 立绘",
                        FigureInfo::Wmdl { .. } => "WMDL 立绘",
                        FigureInfo::Composite => "Composite 立绘",
                    }
                    .to_string(),
                )
            },
            input,
            position,
        )
    }

    fn complete_argument_name(
        &self,
        input: &str,
        position: Position,
        _project: &Project,
    ) -> Vec<PrimaryCompletion> {
        complete_argument_name_collect! {
            ("changeFigure", input, position): {
                self.side != FigureSide::Left => ("left", "left", "将立绘置于左侧"),
                self.side != FigureSide::Left13 => ("left13", "left13", "将立绘置于左侧 1/3"),
                self.side != FigureSide::Left14 => ("left14", "left14", "将立绘置于左侧 1/4"),
                self.side != FigureSide::Right => ("right", "right", "将立绘置于右侧"),
                self.side != FigureSide::Right13 => ("right13", "right13", "将立绘置于右侧 1/3"),
                self.side != FigureSide::Right14 => ("right14", "right14", "将立绘置于右侧 1/4"),
                self.id.is_none() => ("id", "id=", "设置 ID"),
                self.mouth_open.is_none() => ("mouthOpen", "mouthOpen=", "嘴巴张开的图片立绘"),
                self.mouth_half_open.is_none() => ("mouthHalfOpen", "mouthHalfOpen=", "嘴巴半张开的图片立绘"),
                self.mouth_close.is_none() => ("mouthClose", "mouthClose=", "嘴巴闭上的图片立绘"),
                self.eyes_open.is_none() => ("eyesOpen", "eyesOpen=", "眼睛睁开的图片立绘"),
                self.eyes_close.is_none() => ("eyesClose", "eyesClose=", "眼睛闭上的图片立绘"),
                self.skin.is_none() => ("skin", "skin=", "Spine 皮肤"),
                self.motion.is_none() => ("motion", "motion=", "Live2D 动作"),
                self.expression.is_none() => ("expression", "expression=", "Live2D 表情"),
                self.bounds.is_none() => ("bounds", "bounds=[$1,$2,$3,$4]$0", "Live2D 的边界"),
                self.blink.is_none() => ("blink", "blink=", "Live2D 立绘眨眼"),
                self.focus.is_none() => ("focus", "focus=", "Live2D 立绘注视"),
                self.transform.is_none() => ("transform", "transform=", "设置变换效果"),
                self.enter.is_none() => ("enter", "enter=", "入场动画"),
                self.exit.is_none() => ("exit", "exit=", "退场动画"),
                self.ease == Default::default() => ("ease", "ease=", "缓动类型"),
                self.z_index.is_none() => ("zIndex", "zIndex=", "图层排序 (大号在上)"),
                self.duration.is_none() => ("duration", "duration=", "持续时间 (ms)"),
                self.enter_duration.is_none() => ("enterDuration", "enterDuration=", "入场时长"),
                self.exit_duration.is_none() => ("exitDuration", "exitDuration=", "退场时长"),
                self.forward != Forward::Continue => ("continue", "continue", "继续执行"),
                self.forward != Forward::Next => ("next", "next", "连续执行"),
                self.when.is_none() => ("when", "when=", "条件执行"),
            }
        }
    }

    fn complete_argument_value(
        &self,
        name: &str,
        input: &str,
        position: Position,
        project: &Project,
    ) -> Vec<PrimaryCompletion> {
        match name {
            "id" => complete_ident_enum(&project.ident().id, "立绘 ID", input, position),
            "mouthOpen" => complete_image_figure_file("图片立绘", input, position, project),
            "mouthHalfOpen" => complete_image_figure_file("图片立绘", input, position, project),
            "mouthClose" => complete_image_figure_file("图片立绘", input, position, project),
            "eyesOpen" => complete_image_figure_file("图片立绘", input, position, project),
            "eyesClose" => complete_image_figure_file("图片立绘", input, position, project),
            "skin" => complete_enum(
                [("default", "默认值")],
                CompletionItemKind::ENUM_MEMBER,
                input,
                position,
            ),
            "motion"
                if let Some(figure) = &self.figure
                    && let Some(info) = project.resource().get_figure_redirected(figure) =>
            {
                let description = match info.get_type() {
                    FigureKind::Spine => "Spine 动作",
                    FigureKind::Live2d => "Live2D 动作",
                    _ => "立绘动作",
                };
                match info {
                    FigureInfo::Live2d { motions, .. } => complete_file(
                        motions,
                        |_, _| (CompletionItemKind::ENUM_MEMBER, description.to_string()),
                        input,
                        position,
                    ),
                    _ => Vec::default(),
                }
            }
            "expression"
                if let Some(figure) = &self.figure
                    && let Some(FigureInfo::Live2d { expressions, .. }) =
                        project.resource().get_figure_redirected(figure) =>
            {
                complete_file(
                    expressions,
                    |_, _| (CompletionItemKind::ENUM_MEMBER, "Live2D 表情".to_string()),
                    input,
                    position,
                )
            }
            "blink" => live2d_blink_json_schema()
                .complete_lsp(input, position)
                .into_iter()
                .map(From::from)
                .collect(),
            "focus" => live2d_focus_json_schema()
                .complete_lsp(input, position)
                .into_iter()
                .map(From::from)
                .collect(),
            "transform" => transform_json_schema()
                .complete_lsp(input, position)
                .into_iter()
                .map(From::from)
                .collect(),
            "enter" => complete_animation_enum(input, position, project),
            "exit" => complete_animation_enum(input, position, project),
            "ease" => complete_ease_enum(input, position),
            "duration" => complete_duration_enum("持续时间 (ms)", input, position, project),
            "enterDuration" => complete_duration_enum("持续时间 (ms)", input, position, project),
            "exitDuration" => complete_duration_enum("持续时间 (ms)", input, position, project),
            "when" => {
                try_complete_expression(input, position, project.variable()).unwrap_or_default()
            }
            _ => Vec::default(),
        }
    }
}

impl Complete for BgmSentence {
    fn complete_content(
        &self,
        input: &str,
        position: Position,
        project: &Project,
    ) -> Vec<PrimaryCompletion> {
        complete_file(
            &project.resource().bgm,
            |_, _| (CompletionItemKind::FILE, "音乐".to_string()),
            input,
            position,
        )
    }

    fn complete_argument_name(
        &self,
        input: &str,
        position: Position,
        _project: &Project,
    ) -> Vec<PrimaryCompletion> {
        complete_argument_name_collect! {
            ("bgm", input, position): {
                self.volume.is_none() => ("volume", "volume=", "音量大小 [0..100]"),
                self.enter.is_none() => ("enter", "enter=", "音量淡入淡出时长"),
                self.unlockname.is_none() => ("unlockname", "unlockname=", "鉴赏解锁名称"),
                self.series.is_none() => ("series", "series=", "鉴赏系列名称"),
                self.when.is_none() => ("when", "when=", "条件执行"),
            }
        }
    }

    fn complete_argument_value(
        &self,
        name: &str,
        input: &str,
        position: Position,
        project: &Project,
    ) -> Vec<PrimaryCompletion> {
        match name {
            "enter" => complete_duration_enum("淡入淡出时间 (ms)", input, position, project),
            "series" => complete_ident_enum(&project.ident().series, "鉴赏系列", input, position),
            "when" => {
                try_complete_expression(input, position, project.variable()).unwrap_or_default()
            }
            _ => Vec::default(),
        }
    }
}

impl Complete for PlayVideoSentence {
    fn complete_content(
        &self,
        input: &str,
        position: Position,
        project: &Project,
    ) -> Vec<PrimaryCompletion> {
        complete_file(
            &project.resource().video,
            |_, _| (CompletionItemKind::FILE, "视频".to_string()),
            input,
            position,
        )
    }

    fn complete_argument_name(
        &self,
        input: &str,
        position: Position,
        _project: &Project,
    ) -> Vec<PrimaryCompletion> {
        complete_argument_name_collect! {
            ("playVideo", input, position): {
                !self.skip_off => ("skipOff", "skipOff", "禁止跳过"),
                self.when.is_none() => ("when", "when=", "条件执行"),
            }
        }
    }

    fn complete_argument_value(
        &self,
        name: &str,
        input: &str,
        position: Position,
        project: &Project,
    ) -> Vec<PrimaryCompletion> {
        match name {
            "when" => {
                try_complete_expression(input, position, project.variable()).unwrap_or_default()
            }
            _ => Vec::default(),
        }
    }
}

impl Complete for PlayEffectSentence {
    fn complete_content(
        &self,
        input: &str,
        position: Position,
        project: &Project,
    ) -> Vec<PrimaryCompletion> {
        complete_file(
            &project.resource().vocal,
            |_, _| (CompletionItemKind::FILE, "语音".to_string()),
            input,
            position,
        )
    }

    fn complete_argument_name(
        &self,
        input: &str,
        position: Position,
        _project: &Project,
    ) -> Vec<PrimaryCompletion> {
        complete_argument_name_collect! {
            ("playEffect", input, position): {
                self.id.is_none() => ("id", "id=", "设置 ID"),
                self.volume.is_none() => ("volume", "volume=", "音量大小 [0..100]"),
                self.when.is_none() => ("when", "when=", "条件执行"),
            }
        }
    }

    fn complete_argument_value(
        &self,
        name: &str,
        input: &str,
        position: Position,
        project: &Project,
    ) -> Vec<PrimaryCompletion> {
        match name {
            "id" => complete_ident_enum(&project.ident().id, "语音 ID", input, position),
            "when" => {
                try_complete_expression(input, position, project.variable()).unwrap_or_default()
            }
            _ => Vec::default(),
        }
    }
}

// -------- 舞台对象控制 --------

impl Complete for SetAnimationSentence {
    fn complete_content(
        &self,
        input: &str,
        position: Position,
        project: &Project,
    ) -> Vec<PrimaryCompletion> {
        // complete_file(
        //     &project.resource().animation,
        //     |name| name.strip_suffix(".json").unwrap_or(name).to_string(),
        //     |_, _| "动画".to_string(),
        //     input,
        //     position,
        // )
        complete_animation_enum(input, position, project)
    }

    fn complete_argument_name(
        &self,
        input: &str,
        position: Position,
        _project: &Project,
    ) -> Vec<PrimaryCompletion> {
        complete_argument_name_collect! {
            ("setAnimation", input, position): {
                self.target.is_none() => ("target", "target=", "指定目标"),
                true => ("transformFrom", "transformFrom=", "变换起点"),
                !self.keep => ("keep", "keep", "跨语句动画"),
                !self.parallel => ("parallel", "parallel", "并行动画"),
                self.forward != Forward::Continue => ("continue", "continue", "继续执行"),
                self.forward != Forward::Next => ("next", "next", "连续执行"),
                self.when.is_none() => ("when", "when=", "条件执行"),
            }
        }
    }

    fn complete_argument_value(
        &self,
        name: &str,
        input: &str,
        position: Position,
        project: &Project,
    ) -> Vec<PrimaryCompletion> {
        match name {
            "target" => complete_ident_enum(&project.ident().id, "对象", input, position),
            "transformFrom" => complete_enum(
                [("current", "当前状态"), ("default", "默认状态")],
                CompletionItemKind::ENUM_MEMBER,
                input,
                position,
            ),
            "when" => {
                try_complete_expression(input, position, project.variable()).unwrap_or_default()
            }
            _ => Vec::default(),
        }
    }
}

impl Complete for SetComplexAnimationSentence {
    fn complete_content(
        &self,
        input: &str,
        position: Position,
        _project: &Project,
    ) -> Vec<PrimaryCompletion> {
        complete_enum(
            [
                ("universalSoftIn", "通用透明度淡入"),
                ("universalSoftOut", "通用透明度淡出"),
            ],
            CompletionItemKind::ENUM_MEMBER,
            input,
            position,
        )
    }

    fn complete_argument_name(
        &self,
        input: &str,
        position: Position,
        _project: &Project,
    ) -> Vec<PrimaryCompletion> {
        complete_argument_name_collect! {
            ("setComplexAnimation", input, position): {
                self.target.is_none() => ("target", "target=", "指定目标"),
                true => ("transformFrom", "transformFrom=", "变换起点"),
                self.duration.is_none() => ("duration", "duration=", "持续时间 (ms)"),
                self.forward != Forward::Continue => ("continue", "continue", "继续执行"),
                self.forward != Forward::Next => ("next", "next", "连续执行"),
                self.when.is_none() => ("when", "when=", "条件执行"),
            }
        }
    }

    fn complete_argument_value(
        &self,
        name: &str,
        input: &str,
        position: Position,
        project: &Project,
    ) -> Vec<PrimaryCompletion> {
        match name {
            "target" => complete_ident_enum(&project.ident().id, "对象 ID", input, position),
            "transformFrom" => complete_enum(
                [("current", "当前状态"), ("default", "默认状态")],
                CompletionItemKind::ENUM_MEMBER,
                input,
                position,
            ),
            "duration" => complete_duration_enum("持续时间 (ms)", input, position, project),
            "when" => {
                try_complete_expression(input, position, project.variable()).unwrap_or_default()
            }
            _ => Vec::default(),
        }
    }
}

impl Complete for SetTransformSentence {
    fn complete_content(
        &self,
        input: &str,
        position: Position,
        _project: &Project,
    ) -> Vec<PrimaryCompletion> {
        transform_json_schema()
            .complete_lsp(input, position)
            .into_iter()
            .map(From::from)
            .collect()
    }

    fn complete_argument_name(
        &self,
        input: &str,
        position: Position,
        _project: &Project,
    ) -> Vec<PrimaryCompletion> {
        complete_argument_name_collect! {
            ("setTransform", input, position): {
                self.target.is_none() => ("target", "target=", "指定目标"),
                true => ("transformFrom", "transformFrom=", "变换起点"),
                self.ease == Default::default() => ("ease", "ease=", "缓动类型"),
                self.duration.is_none() => ("duration", "duration=", "持续时间 (ms)"),
                !self.keep => ("keep", "keep", "跨语句动画"),
                !self.parallel => ("parallel", "parallel", "并行动画"),
                self.forward != Forward::Continue => ("continue", "continue", "继续执行"),
                self.forward != Forward::Next => ("next", "next", "连续执行"),
                self.when.is_none() => ("when", "when=", "条件执行"),
            }
        }
    }

    fn complete_argument_value(
        &self,
        name: &str,
        input: &str,
        position: Position,
        project: &Project,
    ) -> Vec<PrimaryCompletion> {
        match name {
            "target" => complete_ident_enum(&project.ident().id, "对象 ID", input, position),
            "transformFrom" => complete_enum(
                [("current", "当前状态"), ("default", "默认状态")],
                CompletionItemKind::ENUM_MEMBER,
                input,
                position,
            ),
            "ease" => complete_ease_enum(input, position),
            "duration" => complete_duration_enum("持续时间 (ms)", input, position, project),
            "when" => {
                try_complete_expression(input, position, project.variable()).unwrap_or_default()
            }
            _ => Vec::default(),
        }
    }
}

impl Complete for SetTempAnimationSentence {
    fn complete_content(
        &self,
        input: &str,
        position: Position,
        _project: &Project,
    ) -> Vec<PrimaryCompletion> {
        animation_list_json_schema()
            .complete_lsp(input, position)
            .into_iter()
            .map(From::from)
            .collect()
    }

    fn complete_argument_name(
        &self,
        input: &str,
        position: Position,
        _project: &Project,
    ) -> Vec<PrimaryCompletion> {
        complete_argument_name_collect! {
            ("setTempAnimation", input, position): {
                self.target.is_none() => ("target", "target=", "指定目标"),
                true => ("transformFrom", "transformFrom=", "变换起点"),
                !self.keep => ("keep", "keep", "跨语句动画"),
                !self.parallel => ("parallel", "parallel", "并行动画"),
                self.forward != Forward::Continue => ("continue", "continue", "继续执行"),
                self.forward != Forward::Next => ("next", "next", "连续执行"),
                self.when.is_none() => ("when", "when=", "条件执行"),
            }
        }
    }

    fn complete_argument_value(
        &self,
        name: &str,
        input: &str,
        position: Position,
        project: &Project,
    ) -> Vec<PrimaryCompletion> {
        match name {
            "target" => complete_ident_enum(&project.ident().id, "对象", input, position),
            "transformFrom" => complete_enum(
                [("current", "当前状态"), ("default", "默认状态")],
                CompletionItemKind::ENUM_MEMBER,
                input,
                position,
            ),
            "when" => {
                try_complete_expression(input, position, project.variable()).unwrap_or_default()
            }
            _ => Vec::default(),
        }
    }
}

impl Complete for SetTransitionSentence {
    fn complete_argument_name(
        &self,
        input: &str,
        position: Position,
        _project: &Project,
    ) -> Vec<PrimaryCompletion> {
        complete_argument_name_collect! {
            ("setTransition", input, position): {
                self.target.is_none() => ("target", "target=", "指定目标"),
                self.enter.is_none() => ("enter", "enter=", "入场动画"),
                self.exit.is_none() => ("exit", "exit=", "退场动画"),
                self.when.is_none() => ("when", "when=", "条件执行"),
            }
        }
    }

    fn complete_argument_value(
        &self,
        name: &str,
        input: &str,
        position: Position,
        project: &Project,
    ) -> Vec<PrimaryCompletion> {
        match name {
            "target" => complete_ident_enum(&project.ident().id, "对象", input, position),
            "enter" => complete_animation_enum(input, position, project),
            "exit" => complete_animation_enum(input, position, project),
            "when" => {
                try_complete_expression(input, position, project.variable()).unwrap_or_default()
            }
            _ => Vec::default(),
        }
    }
}

// -------- 特殊演出 --------

impl Complete for PixiPerformSentence {
    fn complete_content(
        &self,
        input: &str,
        position: Position,
        _project: &Project,
    ) -> Vec<PrimaryCompletion> {
        complete_enum(
            [
                ("snow", "雪"),
                ("heavySnow", "大雪"),
                ("rain", "雨"),
                ("cherryBlossoms", "樱花"),
            ],
            CompletionItemKind::ENUM_MEMBER,
            input,
            position,
        )
    }

    fn complete_argument_name(
        &self,
        input: &str,
        position: Position,
        _project: &Project,
    ) -> Vec<PrimaryCompletion> {
        complete_argument_name_collect! {
            ("pixiPerform", input, position): {
                self.when.is_none() => ("when", "when=", "条件执行"),
            }
        }
    }

    fn complete_argument_value(
        &self,
        name: &str,
        input: &str,
        position: Position,
        project: &Project,
    ) -> Vec<PrimaryCompletion> {
        match name {
            "when" => {
                try_complete_expression(input, position, project.variable()).unwrap_or_default()
            }
            _ => Vec::default(),
        }
    }
}

impl Complete for PixiInitSentence {
    fn complete_argument_name(
        &self,
        input: &str,
        position: Position,
        _project: &Project,
    ) -> Vec<PrimaryCompletion> {
        complete_argument_name_collect! {
            ("pixiInit", input, position): {
                self.when.is_none() => ("when", "when=", "条件执行"),
            }
        }
    }

    fn complete_argument_value(
        &self,
        name: &str,
        input: &str,
        position: Position,
        project: &Project,
    ) -> Vec<PrimaryCompletion> {
        match name {
            "when" => {
                try_complete_expression(input, position, project.variable()).unwrap_or_default()
            }
            _ => Vec::default(),
        }
    }
}

impl Complete for IntroSentence {
    fn complete_content(
        &self,
        input: &str,
        position: Position,
        project: &Project,
    ) -> Vec<PrimaryCompletion> {
        try_complete_interpolate(input, position, project.variable()).unwrap_or_default()
    }

    fn complete_argument_name(
        &self,
        input: &str,
        position: Position,
        _project: &Project,
    ) -> Vec<PrimaryCompletion> {
        complete_argument_name_collect! {
            ("intro", input, position): {
                self.font_size == Default::default() => ("fontSize", "fontSize=", "字体大小"),
                self.font_color.is_none() => ("fontColor", "fontColor=rgba($1,$2,$3,$4)$0", "字体颜色"),
                self.background_color.is_none() => ("backgroundColor", "backgroundColor=rgba($1,$2,$3,$4)$0", "背景颜色"),
                self.background_image == Default::default() => ("backgroundImage", "backgroundImage=", "背景图片"),
                self.animation != Default::default() => ("animation", "animation=", "动画"),
                self.delay.is_none() => ("delayTime", "delayTime=", "延迟时间 (ms)"),
                !self.hold => ("hold", "hold", "结束后保持"),
                !self.user_forward => ("userForward", "userForward", "手动播放每行文本"),
                self.when.is_none() => ("when", "when=", "条件执行"),
            }
        }
    }

    fn complete_argument_value(
        &self,
        name: &str,
        input: &str,
        position: Position,
        project: &Project,
    ) -> Vec<PrimaryCompletion> {
        match name {
            "fontSize" => complete_font_size_enum(input, position),
            "backgroundImage" => complete_file(
                &project.resource().background,
                |_, _| (CompletionItemKind::FILE, "背景".to_string()),
                input,
                position,
            ),
            "animation" => complete_enum(
                [
                    ("fadeIn", "透明度淡入"),
                    ("slideIn", "滑入"),
                    ("typingEffect", "打字机效果"),
                    ("pixelateEffect", "模糊"),
                    ("revealAnimation", "卷轴展开"),
                ],
                CompletionItemKind::ENUM_MEMBER,
                input,
                position,
            ),
            "delayTime" => complete_duration_enum("延迟时间 (ms)", input, position, project),
            "when" => {
                try_complete_expression(input, position, project.variable()).unwrap_or_default()
            }
            _ => Vec::default(),
        }
    }
}

impl Complete for MiniAvatarSentence {
    fn complete_content(
        &self,
        input: &str,
        position: Position,
        project: &Project,
    ) -> Vec<PrimaryCompletion> {
        complete_image_figure_file("小头像", input, position, project)
    }

    fn complete_argument_name(
        &self,
        input: &str,
        position: Position,
        _project: &Project,
    ) -> Vec<PrimaryCompletion> {
        complete_argument_name_collect! {
            ("miniAvatar", input, position): {
                self.when.is_none() => ("when", "when=", "条件执行"),
            }
        }
    }

    fn complete_argument_value(
        &self,
        name: &str,
        input: &str,
        position: Position,
        project: &Project,
    ) -> Vec<PrimaryCompletion> {
        match name {
            "when" => {
                try_complete_expression(input, position, project.variable()).unwrap_or_default()
            }
            _ => Vec::default(),
        }
    }
}

impl Complete for SetTextboxSentence {
    fn complete_content(
        &self,
        input: &str,
        position: Position,
        _project: &Project,
    ) -> Vec<PrimaryCompletion> {
        complete_enum(
            [("on", "显示"), ("hide", "隐藏")],
            CompletionItemKind::ENUM_MEMBER,
            input,
            position,
        )
    }

    fn complete_argument_name(
        &self,
        input: &str,
        position: Position,
        _project: &Project,
    ) -> Vec<PrimaryCompletion> {
        complete_argument_name_collect! {
            ("setTextbox", input, position): {
                self.when.is_none() => ("when", "when=", "条件执行"),
            }
        }
    }

    fn complete_argument_value(
        &self,
        name: &str,
        input: &str,
        position: Position,
        project: &Project,
    ) -> Vec<PrimaryCompletion> {
        match name {
            "when" => {
                try_complete_expression(input, position, project.variable()).unwrap_or_default()
            }
            _ => Vec::default(),
        }
    }
}

impl Complete for FilmModeSentence {
    fn complete_content(
        &self,
        input: &str,
        position: Position,
        _project: &Project,
    ) -> Vec<PrimaryCompletion> {
        complete_enum(
            [("enable", "开启"), ("none", "关闭")],
            CompletionItemKind::ENUM_MEMBER,
            input,
            position,
        )
    }

    fn complete_argument_name(
        &self,
        input: &str,
        position: Position,
        _project: &Project,
    ) -> Vec<PrimaryCompletion> {
        complete_argument_name_collect! {
            ("filmMode", input, position): {
                self.when.is_none() => ("when", "when=", "条件执行"),
            }
        }
    }

    fn complete_argument_value(
        &self,
        name: &str,
        input: &str,
        position: Position,
        project: &Project,
    ) -> Vec<PrimaryCompletion> {
        match name {
            "when" => {
                try_complete_expression(input, position, project.variable()).unwrap_or_default()
            }
            _ => Vec::default(),
        }
    }
}

// -------- 场景与分支 --------

impl Complete for CallSceneSentence {
    fn complete_content(
        &self,
        input: &str,
        position: Position,
        project: &Project,
    ) -> Vec<PrimaryCompletion> {
        complete_scene_file(input, position, project)
    }

    fn complete_argument_name(
        &self,
        input: &str,
        position: Position,
        _project: &Project,
    ) -> Vec<PrimaryCompletion> {
        complete_argument_name_collect! {
            ("callScene", input, position): {
                // TODO: 查变量表提供补全
                self.write_return_to.is_none() => ("writeReturnTo", "writeReturnTo=", ""),
                self.when.is_none() => ("when", "when=", "条件执行"),
            }
        }
    }

    fn complete_argument_value(
        &self,
        name: &str,
        input: &str,
        position: Position,
        project: &Project,
    ) -> Vec<PrimaryCompletion> {
        match name {
            "writeReturnTo" => complete_variables(input, position, project.variable()),
            "when" => {
                try_complete_expression(input, position, project.variable()).unwrap_or_default()
            }
            _ => Vec::default(),
        }
    }
}

impl Complete for ChangeSceneSentence {
    fn complete_content(
        &self,
        input: &str,
        position: Position,
        project: &Project,
    ) -> Vec<PrimaryCompletion> {
        complete_scene_file(input, position, project)
    }

    fn complete_argument_name(
        &self,
        input: &str,
        position: Position,
        _project: &Project,
    ) -> Vec<PrimaryCompletion> {
        complete_argument_name_collect! {
            ("changeScene", input, position): {
                self.when.is_none() => ("when", "when=", "条件执行"),
            }
        }
    }

    fn complete_argument_value(
        &self,
        name: &str,
        input: &str,
        position: Position,
        project: &Project,
    ) -> Vec<PrimaryCompletion> {
        match name {
            "when" => {
                try_complete_expression(input, position, project.variable()).unwrap_or_default()
            }
            _ => Vec::default(),
        }
    }
}

impl Complete for ChooseSentence {
    fn complete_content(
        &self,
        input: &str,
        position: Position,
        project: &Project,
    ) -> Vec<PrimaryCompletion> {
        // 提取最近一个选项
        let choice = match rsplit_once_escaped(input, '|') {
            Some((_, v)) => v,
            None => input,
        };

        let complete_prompt = |prompt| {
            // TODO: 恢复转义前的文本进行补全
            if let Some((_, target)) = split_once_escaped(prompt, ':') {
                // 补全场景和标签
                let mut scene = complete_scene_file(target, position, project);
                let mut label =
                    complete_ident_enum(&project.ident().label, "标签", target, position);
                scene.append(&mut label);
                scene
            } else {
                // 补全文本中的变量插值
                try_complete_interpolate(prompt, position, project.variable()).unwrap_or_default()
            }
        };

        if let Some((_, prompt)) = choice.split_once("->") {
            complete_prompt(prompt)
        } else if rsplit_once_escaped(choice, '(').is_some_and(|(_, s)| !s.contains(')'))
            || rsplit_once_escaped(choice, '[').is_some_and(|(_, s)| !s.contains(']'))
        {
            // 补全选项启用和显示表达式
            try_complete_expression(choice, position, project.variable()).unwrap_or_default()
        } else {
            complete_prompt(choice)
        }
    }

    fn complete_argument_name(
        &self,
        input: &str,
        position: Position,
        _project: &Project,
    ) -> Vec<PrimaryCompletion> {
        complete_argument_name_collect! {
            ("choose", input, position): {
                self.default_choice.is_none() => ("defaultChoice", "defaultChoice=", "快速预览默认选项"),
                self.when.is_none() => ("when", "when=", "条件执行"),
            }
        }
    }

    fn complete_argument_value(
        &self,
        name: &str,
        input: &str,
        position: Position,
        _project: &Project,
    ) -> Vec<PrimaryCompletion> {
        match name {
            "defaultChoice" => complete_enum(
                (1..=self.choices.len()).map(|i| (i.to_string(), "选项")),
                CompletionItemKind::VALUE,
                input,
                position,
            ),
            "when" => {
                try_complete_expression(input, position, _project.variable()).unwrap_or_default()
            }
            _ => Vec::default(),
        }
    }
}

impl Complete for LabelSentence {
    fn complete_argument_name(
        &self,
        input: &str,
        position: Position,
        _project: &Project,
    ) -> Vec<PrimaryCompletion> {
        complete_argument_name_collect! {
            ("label", input, position): {
                self.when.is_none() => ("when", "when=", "条件执行"),
            }
        }
    }

    fn complete_argument_value(
        &self,
        name: &str,
        input: &str,
        position: Position,
        project: &Project,
    ) -> Vec<PrimaryCompletion> {
        match name {
            "when" => {
                try_complete_expression(input, position, project.variable()).unwrap_or_default()
            }
            _ => Vec::default(),
        }
    }
}

impl Complete for JumpLabelSentence {
    fn complete_content(
        &self,
        input: &str,
        position: Position,
        project: &Project,
    ) -> Vec<PrimaryCompletion> {
        complete_ident_enum(&project.ident().label, "标签", input, position)
    }

    fn complete_argument_name(
        &self,
        input: &str,
        position: Position,
        _project: &Project,
    ) -> Vec<PrimaryCompletion> {
        complete_argument_name_collect! {
            ("jumpLabel", input, position): {
                self.when.is_none() => ("when", "when=", "条件执行"),
            }
        }
    }

    fn complete_argument_value(
        &self,
        name: &str,
        input: &str,
        position: Position,
        project: &Project,
    ) -> Vec<PrimaryCompletion> {
        match name {
            "when" => {
                try_complete_expression(input, position, project.variable()).unwrap_or_default()
            }
            _ => Vec::default(),
        }
    }
}

impl Complete for ReturnSentence {
    fn complete_content(
        &self,
        input: &str,
        position: Position,
        project: &Project,
    ) -> Vec<PrimaryCompletion> {
        try_complete_expression(input, position, project.variable()).unwrap_or_default()
    }

    fn complete_argument_name(
        &self,
        input: &str,
        position: Position,
        _project: &Project,
    ) -> Vec<PrimaryCompletion> {
        complete_argument_name_collect! {
            ("return", input, position): {
                self.when.is_none() => ("when", "when=", "条件执行"),
            }
        }
    }

    fn complete_argument_value(
        &self,
        name: &str,
        input: &str,
        position: Position,
        project: &Project,
    ) -> Vec<PrimaryCompletion> {
        match name {
            "when" => {
                try_complete_expression(input, position, project.variable()).unwrap_or_default()
            }
            _ => Vec::default(),
        }
    }
}

// -------- 鉴赏 --------

impl Complete for UnlockCgSentence {
    fn complete_content(
        &self,
        input: &str,
        position: Position,
        project: &Project,
    ) -> Vec<PrimaryCompletion> {
        complete_file(
            &project.resource().background,
            |_, _| (CompletionItemKind::FILE, "背景".to_string()),
            input,
            position,
        )
    }

    fn complete_argument_name(
        &self,
        input: &str,
        position: Position,
        _project: &Project,
    ) -> Vec<PrimaryCompletion> {
        complete_argument_name_collect! {
            ("unlockCg", input, position): {
                self.name.is_none() => ("name", "name=", "鉴赏解锁名称"),
                self.series.is_none() => ("series", "series=", "鉴赏系列名称"),
                self.when.is_none() => ("when", "when=", "条件执行"),
            }
        }
    }

    fn complete_argument_value(
        &self,
        name: &str,
        input: &str,
        position: Position,
        project: &Project,
    ) -> Vec<PrimaryCompletion> {
        match name {
            "series" => complete_ident_enum(&project.ident().series, "鉴赏系列", input, position),
            "when" => {
                try_complete_expression(input, position, project.variable()).unwrap_or_default()
            }
            _ => Vec::default(),
        }
    }
}

impl Complete for UnlockBgmSentence {
    fn complete_content(
        &self,
        input: &str,
        position: Position,
        project: &Project,
    ) -> Vec<PrimaryCompletion> {
        complete_file(
            &project.resource().bgm,
            |_, _| (CompletionItemKind::FILE, "音乐".to_string()),
            input,
            position,
        )
    }

    fn complete_argument_name(
        &self,
        input: &str,
        position: Position,
        _project: &Project,
    ) -> Vec<PrimaryCompletion> {
        complete_argument_name_collect! {
            ("unlockBgm", input, position): {
                self.name.is_none() => ("name", "name=", "鉴赏解锁名称"),
                self.series.is_none() => ("series", "series=", "鉴赏系列名称"),
                self.when.is_none() => ("when", "when=", "条件执行"),
            }
        }
    }

    fn complete_argument_value(
        &self,
        name: &str,
        input: &str,
        position: Position,
        project: &Project,
    ) -> Vec<PrimaryCompletion> {
        match name {
            "series" => complete_ident_enum(&project.ident().series, "鉴赏系列", input, position),
            "when" => {
                try_complete_expression(input, position, project.variable()).unwrap_or_default()
            }
            _ => Vec::default(),
        }
    }
}

// -------- 游戏控制 --------

impl Complete for GetUserInputSentence {
    fn complete_content(
        &self,
        input: &str,
        position: Position,
        project: &Project,
    ) -> Vec<PrimaryCompletion> {
        complete_variables(input, position, project.variable())
    }

    fn complete_argument_name(
        &self,
        input: &str,
        position: Position,
        _project: &Project,
    ) -> Vec<PrimaryCompletion> {
        complete_argument_name_collect! {
            ("getUserInput", input, position): {
                self.title.is_none() => ("title", "title=", "对话框标题"),
                self.button_text.is_none() => ("buttonText", "buttonText=", "确认按钮文本"),
                self.default_value.is_none() => ("defaultValue", "defaultValue=", "默认值"),
                self.rule.is_none() => ("rule", "rule=", "输入校验正则"),
                self.rule_flag.is_none() => ("ruleFlag", "ruleFlag=", "正则标记"),
                self.rule_text.is_none() => ("ruleText", "ruleText=", "校验失败提示"),
                self.rule_button_text.is_none() => ("ruleButtonText", "ruleButtonText=", "提示按钮文本"),
                self.when.is_none() => ("when", "when=", "条件执行"),
            }
        }
    }

    fn complete_argument_value(
        &self,
        name: &str,
        input: &str,
        position: Position,
        project: &Project,
    ) -> Vec<PrimaryCompletion> {
        match name {
            "when" => {
                try_complete_expression(input, position, project.variable()).unwrap_or_default()
            }
            _ => Vec::default(),
        }
    }
}

impl Complete for SetVariableSentence {
    fn complete_content(
        &self,
        input: &str,
        position: Position,
        project: &Project,
    ) -> Vec<PrimaryCompletion> {
        if let Some((_, input)) = input.split_once('=') {
            try_complete_expression(input, position, project.variable()).unwrap_or_default()
        } else {
            complete_variables(input, position, project.variable())
        }
    }

    fn complete_argument_name(
        &self,
        input: &str,
        position: Position,
        _project: &Project,
    ) -> Vec<PrimaryCompletion> {
        complete_argument_name_collect! {
            ("setVar", input, position): {
                self.kind != VariableKind::Local => ("local", "local", "局部变量"),
                self.kind != VariableKind::Global => ("global", "global", "全局变量"),
                self.when.is_none() => ("when", "when=", "条件执行"),
            }
        }
    }

    fn complete_argument_value(
        &self,
        name: &str,
        input: &str,
        position: Position,
        project: &Project,
    ) -> Vec<PrimaryCompletion> {
        match name {
            "when" => {
                try_complete_expression(input, position, project.variable()).unwrap_or_default()
            }
            _ => Vec::default(),
        }
    }
}

impl Complete for ShowVariablesSentence {
    fn complete_argument_name(
        &self,
        input: &str,
        position: Position,
        _project: &Project,
    ) -> Vec<PrimaryCompletion> {
        complete_argument_name_collect! {
            ("showVars", input, position): {
                self.when.is_none() => ("when", "when=", "条件执行"),
            }
        }
    }

    fn complete_argument_value(
        &self,
        name: &str,
        input: &str,
        position: Position,
        project: &Project,
    ) -> Vec<PrimaryCompletion> {
        match name {
            "when" => {
                try_complete_expression(input, position, project.variable()).unwrap_or_default()
            }
            _ => Vec::default(),
        }
    }
}

impl Complete for WaitSentence {
    fn complete_content(
        &self,
        input: &str,
        position: Position,
        project: &Project,
    ) -> Vec<PrimaryCompletion> {
        complete_duration_enum("持续时间 (ms)", input, position, project)
    }

    fn complete_argument_name(
        &self,
        input: &str,
        position: Position,
        _project: &Project,
    ) -> Vec<PrimaryCompletion> {
        complete_argument_name_collect! {
            ("wait", input, position): {
                self.when.is_none() => ("when", "when=", "条件执行"),
            }
        }
    }

    fn complete_argument_value(
        &self,
        name: &str,
        input: &str,
        position: Position,
        project: &Project,
    ) -> Vec<PrimaryCompletion> {
        match name {
            "when" => {
                try_complete_expression(input, position, project.variable()).unwrap_or_default()
            }
            _ => Vec::default(),
        }
    }
}

impl Complete for ApplyStyleSentence {
    fn complete_argument_name(
        &self,
        input: &str,
        position: Position,
        _project: &Project,
    ) -> Vec<PrimaryCompletion> {
        complete_argument_name_collect! {
            ("applyStyle", input, position): {
                self.when.is_none() => ("when", "when=", "条件执行"),
            }
        }
    }

    fn complete_argument_value(
        &self,
        name: &str,
        input: &str,
        position: Position,
        project: &Project,
    ) -> Vec<PrimaryCompletion> {
        match name {
            "when" => {
                try_complete_expression(input, position, project.variable()).unwrap_or_default()
            }
            _ => Vec::default(),
        }
    }
}

impl Complete for CallSteamSentence {
    fn complete_argument_name(
        &self,
        input: &str,
        position: Position,
        _project: &Project,
    ) -> Vec<PrimaryCompletion> {
        complete_argument_name_collect! {
            ("callSteam", input, position): {
                self.achivement_id.is_none() => ("achivementId", "achivementId=", "成就 ID"),
                self.when.is_none() => ("when", "when=", "条件执行"),
            }
        }
    }

    fn complete_argument_value(
        &self,
        name: &str,
        input: &str,
        position: Position,
        project: &Project,
    ) -> Vec<PrimaryCompletion> {
        match name {
            "when" => {
                try_complete_expression(input, position, project.variable()).unwrap_or_default()
            }
            _ => Vec::default(),
        }
    }
}

impl Complete for EndSentence {
    fn complete_argument_name(
        &self,
        input: &str,
        position: Position,
        _project: &Project,
    ) -> Vec<PrimaryCompletion> {
        complete_argument_name_collect! {
            ("end", input, position): {
                self.when.is_none() => ("when", "when=", "条件执行"),
            }
        }
    }

    fn complete_argument_value(
        &self,
        name: &str,
        input: &str,
        position: Position,
        project: &Project,
    ) -> Vec<PrimaryCompletion> {
        match name {
            "when" => {
                try_complete_expression(input, position, project.variable()).unwrap_or_default()
            }
            _ => Vec::default(),
        }
    }
}

// -------- 空白注释 --------

impl Complete for CommentSentence {}

#[cfg(test)]
mod tests {
    // This module is generated by AI.

    use webgal_language_core::config::Config;

    use crate::service::complete;

    use super::*;

    #[test]
    fn extracts_trailing_variable() {
        for (input, expected) in [
            ("hp + name", Some("name")),
            ("角色 + 主角2号   ", Some("主角2号")),
            ("hp + 123abc", None),
            ("random(name)", None),
            ("", None),
        ] {
            assert_eq!(trailing_variable(input), expected, "input: {input:?}");
        }
    }

    #[test]
    fn choose_completes_scene_target_without_conditions() {
        let input = "choose:Option:scene_";
        let mut project = Project::new(Config::default());
        project
            .insert("scene/scene_target.txt", || Ok(String::new()))
            .unwrap();
        let scene = Scene::from_str(input);

        let completions = complete(&scene, Position::new(0, input.len() as u32), &project);

        assert!(
            completions
                .iter()
                .any(|completion| completion.label == "scene_target.txt"),
            "expected scene target completion, got: {:?}",
            completions
                .iter()
                .map(|completion| &completion.label)
                .collect::<Vec<_>>()
        );
    }
}
