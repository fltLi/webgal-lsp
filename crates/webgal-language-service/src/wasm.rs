//! 单场景语言服务 WASM 封装
//!
//! 本文件只随 `wasm32` 目标编译, 宿主目标下 clippy 与 `cargo check` 都看不到它 ——
//! 改动后要单独跑 `cargo check -p webgal-language-service --features simulate-diagnose
//! --target wasm32-unknown-unknown`, 且不新增告警。
//!
//! 新增一项语言能力的完整落点是四处: `service/` 下的实现 → `webgal-language-server`
//! 的能力位与 `--disable-*` 开关 → 本文件的封装 → 消费方 (`editor/src/lsp/` 或 playground)。

use std::ops::Deref;

use lsp_types::*;
use serde::Serialize;
use wasm_bindgen::prelude::*;
use webgal_language_core::{resource::Config, sentence::Scene as SceneInfo};

use crate::{encode::*, project::Project, service::*};

/// WebGAL 场景实例
///
/// 提供语句访问和单场景语言服务.
#[wasm_bindgen]
pub struct Scene(Project);

#[wasm_bindgen]
impl Scene {
    const fn project_root() -> &'static str {
        "file:///webgal-playground"
    }

    #[wasm_bindgen(constructor)]
    pub fn new(text: &str) -> Self {
        let mut project = Project::new(Config::default());
        project
            .insert("scene/start.txt", || Ok(text.to_string()))
            .unwrap();
        Self(project)
    }

    pub fn sentences(&self) -> Vec<JsValue> {
        self.deref().sentences().iter().map(serialize).collect()
    }

    // -------- service --------

    pub fn diagnose(&self) -> Vec<JsValue> {
        let mut diagnostics = diagnose_project(&self.0)
            .into_iter()
            .find_map(|(path, _, diagnostics)| (path == "start.txt").then_some(diagnostics))
            .unwrap_or_default();
        diagnostics_utf8_to_utf16(&self, &mut diagnostics);

        diagnostics.into_iter().map(serialize).collect()
    }

    pub fn definition(&self, line: u32, character: u32) -> Vec<JsValue> {
        let position = position_utf16_to_utf8(&self, Position { line, character });
        let mut definitions = definition("start.txt", position, &self.0)
            .unwrap_or_default()
            .to_locations(Self::project_root());
        locations_utf8_to_utf16(&self.0, Self::project_root(), &mut definitions);

        definitions.into_iter().map(serialize).collect()
    }

    pub fn reference(&self, line: u32, character: u32) -> Vec<JsValue> {
        let position = position_utf16_to_utf8(&self, Position { line, character });
        let mut references = references("start.txt", position, &self.0)
            .unwrap_or_default()
            .to_locations(Self::project_root());
        locations_utf8_to_utf16(&self.0, Self::project_root(), &mut references);

        references.into_iter().map(serialize).collect()
    }

    /// 语句中的颜色字面量
    ///
    /// 区间为 UTF-16 行列 (与 Monaco 一致).
    pub fn document_color(&self) -> Vec<JsValue> {
        let mut colors = document_color("start.txt", &self.0).unwrap_or_default();
        document_colors_utf8_to_utf16(&self, &mut colors);

        colors.into_iter().map(serialize).collect()
    }

    /// 颜色的规范写法 (供编辑器色块改写)
    ///
    /// # Arguments
    /// * 区间为 UTF-16 行列 (与 Monaco 一致).
    /// * **color** - 形如 `{ red, green, blue, alpha }` 的对象, 分量为 `[0, 1]`
    ///   (即 [`Color`]).
    pub fn color_presentation(
        &self,
        start_line: u32,
        start_character: u32,
        end_line: u32,
        end_character: u32,
        color: JsValue,
    ) -> Vec<JsValue> {
        let Ok(color) = serde_wasm_bindgen::from_value::<Color>(color) else {
            return Vec::new();
        };
        let span = range_utf16_to_utf8(
            &self,
            Range {
                start: Position {
                    line: start_line,
                    character: start_character,
                },
                end: Position {
                    line: end_line,
                    character: end_character,
                },
            },
        );
        let mut presentations =
            color_presentation("start.txt", span, color, &self.0).unwrap_or_default();
        color_presentations_utf8_to_utf16(&self, &mut presentations);

        presentations.into_iter().map(serialize).collect()
    }

    /// 悬浮文档
    pub fn document(&self, line: u32, character: u32) -> Option<JsValue> {
        let position = position_utf16_to_utf8(&self, Position { line, character });
        let mut documentation = document(&self, position)?;
        document_utf8_to_utf16(&self, &mut documentation);
        Some(serialize(&documentation))
    }

    pub fn highlight_token_types() -> Vec<String> {
        token_types()
            .iter()
            .map(|token_type| token_type.as_str().to_string())
            .collect()
    }

    /// 提供场景高亮
    ///
    /// # Returns
    /// [`SemanticToken`] 数组, 每五个整型分别表示:
    /// * `delta_line`.
    /// * `delta_start`.
    /// * `length`.
    /// * `token_type`.
    /// * `token_modifiers_bitset`.
    pub fn highlight(&self) -> Vec<u32> {
        let mut tokens = highlight(&self);
        highlights_utf8_to_utf16(&self, &mut tokens);

        flatten_highlights(tokens)
    }

    /// 提供局部场景高亮
    ///
    /// 区间为 UTF-16 行列 (与 Monaco 一致), 返回格式同 [`Scene::highlight`].
    pub fn highlight_range(
        &self,
        start_line: u32,
        start_character: u32,
        end_line: u32,
        end_character: u32,
    ) -> Vec<u32> {
        let span = range_utf16_to_utf8(
            &self,
            Range {
                start: Position {
                    line: start_line,
                    character: start_character,
                },
                end: Position {
                    line: end_line,
                    character: end_character,
                },
            },
        );
        let mut tokens = highlight_range(&self, span);
        highlights_utf8_to_utf16(&self, &mut tokens);

        flatten_highlights(tokens)
    }

    pub fn inlay_hint(&self) -> Vec<JsValue> {
        let mut hints = inlay_hint(
            "start.txt",
            Range {
                end: Position {
                    line: u32::MAX,
                    character: u32::MAX,
                },
                ..Default::default()
            },
            &self.0,
        )
        .unwrap_or_default();
        inlay_hints_utf8_to_utf16(&self, &mut hints);

        hints.into_iter().map(serialize).collect()
    }

    pub fn complete(&self, line: u32, character: u32) -> Vec<JsValue> {
        let position = position_utf16_to_utf8(&self, Position { line, character });

        let mut completions = complete(&self, position, &Project::default());
        completions_utf8_to_utf16(&self, &mut completions);

        completions.into_iter().map(serialize).collect()
    }

    pub fn format(&self) -> Vec<JsValue> {
        let mut edits = format(&self);
        text_edits_utf8_to_utf16(&self, &mut edits);

        edits.into_iter().map(serialize).collect()
    }
}

impl Deref for Scene {
    type Target = SceneInfo;

    fn deref(&self) -> &Self::Target {
        self.0
            .resource()
            .scene
            .get("start.txt")
            .unwrap()
            .as_item()
            .unwrap()
    }
}

// -------- util --------

fn flatten_highlights(tokens: Vec<SemanticToken>) -> Vec<u32> {
    tokens
        .into_iter()
        .flat_map(|token| {
            [
                token.delta_line,
                token.delta_start,
                token.length,
                token.token_type,
                token.token_modifiers_bitset,
            ]
        })
        .collect()
}

fn serialize<T: Serialize>(value: T) -> JsValue {
    serde_wasm_bindgen::to_value(&value).unwrap()
}
