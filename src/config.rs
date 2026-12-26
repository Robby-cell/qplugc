//! Configuration paths are resolved relative to the TOML file at load time.
use std::{
    fs,
    path::{Path, PathBuf},
};

use anyhow::{Context, Result};
use serde::Deserialize;

use crate::{compiler::LineEndings, package::Mode};

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub compile: Compile,
    pub package: Package,
    pub prepare: Prepare,
    pub deploy: Deploy,
}
#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Compile {
    pub input: Option<PathBuf>,
    pub output: Option<PathBuf>,
    pub root: Option<PathBuf>,
    pub comments: bool,
    pub max_depth: Option<usize>,
    pub line_endings: LineEndings,
}
#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Package {
    pub input: Option<PathBuf>,
    pub output: Option<PathBuf>,
    pub mode: Mode,
}
#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Deploy {
    pub input: Option<PathBuf>,
    pub documents: Option<PathBuf>,
}
#[derive(Default, Debug, Clone, Copy, Deserialize, clap::ValueEnum)]
#[serde(rename_all = "lowercase")]
pub enum Bump {
    None,
    Major,
    Minor,
    Fix,
    #[default]
    Dev,
}
#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Prepare {
    pub info: Option<PathBuf>,
    pub bump: Bump,
}
impl Config {
    pub fn load(path: &Path) -> Result<Self> {
        let data =
            fs::read_to_string(path).with_context(|| format!("Reading {}", path.display()))?;
        let mut c: Self =
            toml::from_str(&data).with_context(|| format!("Parsing {}", path.display()))?;
        let base = path.parent().unwrap_or(Path::new("."));
        for p in [
            &mut c.compile.input,
            &mut c.compile.output,
            &mut c.compile.root,
            &mut c.package.input,
            &mut c.package.output,
            &mut c.prepare.info,
            &mut c.deploy.input,
            &mut c.deploy.documents,
        ]
        .into_iter()
        .flatten()
        {
            *p = base.join(&*p);
        }
        if c.prepare.info.is_none() {
            c.prepare.info = Some(base.join("info.lua"));
        }
        Ok(c)
    }
}
impl Compile {
    pub fn artifact(&self) -> Option<PathBuf> {
        self.output.clone().or_else(|| {
            self.input
                .as_ref()
                .map(|input| input.with_extension("qplug"))
        })
    }
}
