use std::result;

use getset::Getters;
use path_tree::{Entry, Folder, Node, canonicalize};
#[cfg(feature = "simulate-diagnose")]
use webgal_language_core::element::AnimationList;
use webgal_language_core::{
    config::Config,
    resource::{ResourceInfo, ResourceKind},
    sentence::Scene,
};
#[cfg(feature = "simulate-diagnose")]
use webgal_simulate::ProjectView;

pub use error::*;
pub use ident::*;
pub use resource::*;
pub use variable::*;

mod error;
mod ident;
mod resource;
mod variable;

/// WebGAL 项目信息
#[derive(Debug, Default, Getters)]
pub struct Project {
    #[getset(get = "pub")]
    config: ConfigInfo,
    #[getset(get = "pub")]
    resource: Resource,
    #[getset(get = "pub")]
    ident: IdentTable,
    #[getset(get = "pub")]
    variable: VariableTable,
}

impl Project {
    pub fn new(config: impl Into<ConfigInfo>) -> Self {
        Self {
            config: config.into(),
            resource: Resource::new(),
            ident: IdentTable::new(),
            variable: VariableTable::default(),
        }
    }

    /// 插入 / 修改项目文件
    ///
    /// # Arguments
    /// * **path** - 文件相对于项目根目录的路径.
    /// * **f** - 获取文件内容 (字符串).
    ///
    /// # Behavior
    /// * 按需获取文件内容 (属于资源类型 + 该类型需要解析文件内容 + 路径正确).
    pub fn insert<F>(&mut self, path: &str, f: F) -> Result<()>
    where
        F: FnOnce() -> anyhow::Result<String>,
    {
        let path = try_canonicalize(path)?;
        let info = ResourceInfo::from_path(&path);

        if !info.is_relevant_file() {
            return Ok(());
        }

        let make_error = |detail| Error {
            path: path.clone(),
            kind: info.kind,
            detail,
        };
        let ResourceInfo { kind, path, .. } = info;

        match kind {
            ResourceKind::Config => {
                let content = f().map_err(ErrorKind::Content).map_err(make_error)?;
                self.config = ConfigInfo::parse(&content);
            }

            ResourceKind::Scene => {
                // 定位场景
                let entry = try_entry_of(path, &mut self.resource.scene).map_err(make_error)?;

                // 解析场景
                let content = f().map_err(ErrorKind::Content).map_err(make_error)?;
                let scene = Scene::from_str(content);

                // 检查更新
                let mut rebuild_variables = true;
                if let Entry::Occupied(o) = &entry {
                    let old_scene = o
                        .get()
                        .as_item()
                        .expect("场景条目已在 [`try_entry_of`] 校验");

                    let (_, is_scene_variables_changed) = rayon::join(
                        || self.ident.remove_scene(old_scene),
                        || is_scene_variables_changed(old_scene, &scene),
                    );
                    rebuild_variables = is_scene_variables_changed;
                }

                // 更新符号
                self.ident.insert_scene(&scene);
                // 插入场景
                entry.insert_entry(Node::Item(scene));

                // 重建变量表
                if rebuild_variables {
                    self.rebuild_variables();
                }
            }

            ResourceKind::Animation => {
                if path != "animationTable.json" {
                    self.resource
                        .insert_animation(path, f)
                        .map_err(make_error)?;
                }
            }

            ResourceKind::Background => {
                try_insert(path, (), &mut self.resource.background).map_err(make_error)?;
            }

            ResourceKind::Figure => {
                self.resource.insert_figure(path, f).map_err(make_error)?;
            }

            ResourceKind::Bgm => {
                try_insert(path, (), &mut self.resource.bgm).map_err(make_error)?;
            }

            ResourceKind::Vocal => {
                try_insert(path, (), &mut self.resource.vocal).map_err(make_error)?;
            }

            ResourceKind::Video => {
                try_insert(path, (), &mut self.resource.video).map_err(make_error)?;
            }

            ResourceKind::Other => {}
        }

        Ok(())
    }

    /// 移除项目文件或目录
    ///
    /// # Arguments
    /// * **path** - 文件或目录相对于项目根目录的路径.
    pub fn remove(&mut self, path: &str) -> Result<()> {
        let path = try_canonicalize(path)?;
        let info = ResourceInfo::from_path(&path);

        if !info.is_relevant_file() {
            return Ok(());
        }

        let make_error = |detail| Error {
            path: path.clone(),
            kind: info.kind,
            detail,
        };
        let ResourceInfo { kind, path, .. } = info;

        match kind {
            ResourceKind::Config => return Err(make_error(ErrorKind::RemoveConfig)),

            ResourceKind::Scene => {
                let scene = try_remove(path, &mut self.resource.scene).map_err(make_error)?;
                self.ident.remove_scene(&scene);
                self.rebuild_variables();
            }

            ResourceKind::Animation => {
                if path != "animationTable.json" {
                    try_remove(path, &mut self.resource.animation).map_err(make_error)?;
                }
            }

            ResourceKind::Background => {
                try_remove(path, &mut self.resource.background).map_err(make_error)?;
            }

            ResourceKind::Figure => {
                try_remove(path, &mut self.resource.figure).map_err(make_error)?;
            }

            ResourceKind::Bgm => {
                try_remove(path, &mut self.resource.bgm).map_err(make_error)?;
            }

            ResourceKind::Vocal => {
                try_remove(path, &mut self.resource.vocal).map_err(make_error)?;
            }

            ResourceKind::Video => {
                try_remove(path, &mut self.resource.video).map_err(make_error)?;
            }

            ResourceKind::Other => {}
        }

        Ok(())
    }

    fn rebuild_variables(&mut self) {
        self.variable = VariableTable::build(
            self.resource
                .scene
                .iter_recursively()
                .filter_map(|(path, node)| Some((path, node.as_item()?))),
        );
    }
}

#[cfg(feature = "simulate-diagnose")]
impl<'a> ProjectView<'a> for &'a Project {
    fn get_config(&self) -> &'a Config {
        self.config().config()
    }

    fn get_scene(&self, path: &str) -> Option<&'a Scene> {
        self.resource().scene.get(path)?.as_item()
    }

    fn iter_scenes(&self) -> impl Iterator<Item = (String, &'a Scene)> + Send {
        self.resource()
            .scene
            .iter_recursively()
            .filter_map(|(path, scene)| Some((path, scene.as_item()?)))
    }

    fn get_animation(&self, name: &str) -> Option<&'a AnimationList> {
        self.resource().get_animation(name)
    }
}

/// 项目配置模型及其原始行文本
#[derive(Debug, Default, Getters)]
pub struct ConfigInfo {
    #[getset(get = "pub")]
    config: Config,
    #[getset(get = "pub")]
    content: Vec<String>,
}

impl ConfigInfo {
    /// 解析配置并保留原始行, 供语言服务换算位置编码
    pub fn parse(config: &str) -> Self {
        Self {
            config: Config::from_str(config),
            content: config.lines().map(str::to_string).collect(),
        }
    }
}

impl From<Config> for ConfigInfo {
    fn from(config: Config) -> Self {
        Self {
            config,
            content: Vec::new(),
        }
    }
}

fn try_canonicalize(path: &str) -> Result<String> {
    let make_error = |error| Error {
        path: path.to_string(),
        kind: ResourceKind::Other,
        detail: ErrorKind::InvalidPath(error),
    };
    let path = canonicalize(path).ok_or_else(|| make_error(PathError::OutsideRoot))?;
    if path.is_empty() {
        return Err(make_error(PathError::IsFolder));
    }
    Ok(path)
}

fn try_entry_of<'a, 'p, T>(
    path: &'p str,
    folder: &'a mut Folder<T>,
) -> result::Result<Entry<'a, 'p, T>, ErrorKind> {
    let entry = folder
        .entry(path)
        .map_err(|_| ErrorKind::InvalidPath(PathError::CrashFile))?;
    if matches!(&entry, Entry::Occupied(o) if o.get().is_folder()) {
        return Err(ErrorKind::InvalidPath(PathError::IsFolder));
    }
    Ok(entry)
}

fn try_insert<T>(path: &str, item: T, folder: &mut Folder<T>) -> result::Result<(), ErrorKind> {
    let entry = try_entry_of(path, folder)?;
    entry.insert_entry(Node::Item(item));
    Ok(())
}

fn try_remove<T>(path: &str, folder: &mut Folder<T>) -> result::Result<T, ErrorKind> {
    let entry = folder
        .entry(path)
        .map_err(|_| ErrorKind::InvalidPath(PathError::CrashFile))?;
    match entry {
        Entry::Vacant(_) => Err(ErrorKind::InvalidPath(PathError::NotFound)),
        Entry::Occupied(o) => o
            .remove()
            .into_item()
            .ok_or(ErrorKind::InvalidPath(PathError::IsFolder)),
    }
}
