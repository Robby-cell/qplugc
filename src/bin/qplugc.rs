use std::path::{Path, PathBuf};

use anyhow::{Context, Result, ensure};
use clap::{Parser, Subcommand};

use qsys_tools::{
    compiler::{LineEndings, Options},
    config::{Bump, Config},
    output,
    package::{self, Mode},
    scripts,
};

/// Compile, package and deploy Q-SYS plugins.
#[derive(Parser)]
#[command(version)]
struct Args {
    /// Load a TOML project file. Command-line values take precedence.
    #[arg(short, long, global = true)]
    config: Option<PathBuf>,
    #[command(subcommand)]
    command: Command,
}
#[derive(Subcommand)]
enum Command {
    /// Expand Lua directives and emit a plain or encrypted plugin.
    #[command(visible_alias = "build")]
    Compile {
        /// Lua entry file or TOML project file.
        input: Option<PathBuf>,
        #[arg(short, long)]
        output: Option<PathBuf>,
        /// Resolve include and asset paths under this directory.
        #[arg(long)]
        root: Option<PathBuf>,
        /// Add include boundary comments. Pass --comments=false to override TOML.
        #[arg(long,num_args=0..=1,require_equals=true,default_missing_value="true")]
        comments: Option<bool>,
        #[arg(long)]
        max_depth: Option<usize>,
        #[arg(long)]
        line_endings: Option<LineEndings>,
        /// Sign with an explicitly supplied RSAKeyValue XML file.
        #[arg(long)]
        signing_key: Option<PathBuf>,
        /// Prepare metadata using the specified bump or the project's setting (default dev).
        #[arg(long, value_enum)]
        bump: Option<Option<Bump>>,
        /// Override the metadata file used by --bump.
        #[arg(long, requires = "bump")]
        info: Option<PathBuf>,
        /// Emit an encrypted plugin only, using package.output or the mode's extension.
        #[arg(long)]
        encrypt: bool,
        /// Override the package mode for --encrypt.
        #[arg(short, long, ignore_case = true, requires = "encrypt")]
        mode: Option<Mode>,
        /// Validate and expand in memory, without writing anything.
        #[arg(long, conflicts_with = "force")]
        check: bool,
        /// Replace an existing output.
        #[arg(short, long)]
        force: bool,
    },
    /// Encrypt a compiled plugin.
    #[command(visible_alias = "encrypt")]
    Package {
        input: Option<PathBuf>,
        #[arg(short, long)]
        output: Option<PathBuf>,
        #[arg(short, long, ignore_case = true)]
        mode: Option<Mode>,
        /// Replace an existing output.
        #[arg(short, long)]
        force: bool,
    },
    /// Update info.lua in place, assign a missing GUID and convert to CRLF.
    Prepare {
        /// Metadata file or TOML project file.
        info: Option<PathBuf>,
        /// Increment this component (default dev). Use none to keep the version.
        #[arg(long)]
        bump: Option<Bump>,
    },
    /// Install a .qplug file into the Designer plugins folder.
    #[command(visible_alias = "copy")]
    Deploy {
        input: Option<PathBuf>,
        #[arg(long)]
        documents: Option<PathBuf>,
        /// Replace an installed plugin.
        #[arg(short, long)]
        force: bool,
    },
    /// Print a new UUID.
    Uuid,
}

#[optimize(size)]
fn main() -> Result<()> {
    let mut args = Args::parse();
    if let Command::Compile { input, .. } | Command::Prepare { info: input, .. } = &mut args.command
        && let Some(project) = input.take_if(|path| {
            path.extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("toml"))
        })
    {
        ensure!(
            args.config.is_none(),
            "Specify the project either as a TOML argument or with --config"
        );
        args.config = Some(project);
    }
    let config = args.config.as_deref();
    let cfg = config.map(Config::load).transpose()?.unwrap_or_default();
    let protect_config = |dest: &Path| output::check_sources(dest, config);
    match args.command {
        Command::Compile {
            input,
            output,
            root,
            comments,
            max_depth,
            line_endings,
            signing_key,
            bump,
            info,
            encrypt,
            mode,
            check,
            force,
        } => {
            let c = cfg.compile;
            let input = input
                .or(c.input)
                .context("Specify input or compile.input")?;
            let plain = c.output.unwrap_or_else(|| input.with_extension("qplug"));
            let mode = mode.unwrap_or(cfg.package.mode);
            let dest = output.unwrap_or_else(|| {
                if encrypt {
                    cfg.package
                        .output
                        .unwrap_or_else(|| plain.with_extension(mode.extension()))
                } else {
                    plain
                }
            });
            let opts = Options {
                comments: comments.unwrap_or(c.comments),
                root: root.or(c.root),
                line_endings: line_endings.unwrap_or(c.line_endings),
                max_depth: max_depth.unwrap_or(Options::default().max_depth),
                ..Default::default()
            };
            let prepared = if let Some(component) = bump {
                let path = info.or(cfg.prepare.info).unwrap_or_else(|| {
                    opts.root
                        .as_deref()
                        .unwrap_or_else(|| input.parent().unwrap_or(Path::new(".")))
                        .join("info.lua")
                });
                protect_config(&path)?;
                let text = scripts::prepared_info(&path, component.unwrap_or(cfg.prepare.bump))?;
                Some((path, text))
            } else {
                None
            };
            let mut build = opts.build_with_source(
                &input,
                prepared
                    .as_ref()
                    .map(|(path, text)| (path.as_path(), text.as_str())),
            )?;
            if let Some(key) = signing_key {
                build.sign_with(&key)?;
            }
            let bytes = if encrypt {
                let code = build.code.strip_prefix('\u{feff}').unwrap_or(&build.code);
                mode.encrypt(&package::from_text_mode(code.as_bytes()))?
            } else {
                build.code.into_bytes()
            };
            if check {
                println!("Validated {} ({} bytes)", input.display(), bytes.len());
                return Ok(());
            }
            protect_config(&dest)?;
            // Stage metadata first, but only advance the version once the artifact exists.
            let pending = if let Some((path, text)) = &prepared {
                Some((
                    path,
                    output::stage(path, text.as_bytes(), &[] as &[&Path], true)?,
                ))
            } else {
                None
            };
            output::write(&dest, &bytes, &build.dependencies, force)?;
            if let Some((path, tmp)) = pending {
                output::commit(tmp, path, true).with_context(|| {
                    format!("Wrote {} but failed to update metadata", dest.display())
                })?;
            }
            println!("Compiled {}", dest.display());
        }
        Command::Package {
            input,
            output,
            mode,
            force,
        } => {
            let c = cfg.package;
            let mode = mode.unwrap_or(c.mode);
            let input = input
                .or(c.input)
                .or_else(|| cfg.compile.artifact())
                .context("Specify input or package.input")?;
            let dest = output
                .or(c.output)
                .unwrap_or_else(|| input.with_extension(mode.extension()));
            protect_config(&dest)?;
            mode.write(&package::read_text(&input, true)?, &input, &dest, force)?;
            println!("Packaged {} ({})", dest.display(), mode.name());
        }
        Command::Prepare { info, bump } => {
            let c = cfg.prepare;
            let info = info.or(c.info).unwrap_or_else(|| PathBuf::from("info.lua"));
            protect_config(&info)?;
            scripts::prepare_info(&info, bump.unwrap_or(c.bump))?;
        }
        Command::Deploy {
            input,
            documents,
            force,
        } => {
            let c = cfg.deploy;
            let input = input
                .or(c.input)
                .or_else(|| cfg.compile.artifact())
                .context("Specify input or deploy.input")?;
            ensure!(
                input
                    .extension()
                    .is_some_and(|s| s.eq_ignore_ascii_case("qplug")),
                "Expected a .qplug file"
            );
            let name = input
                .file_stem()
                .and_then(|s| s.to_str())
                .context("Invalid plugin name")?;
            let docs = match documents.or(c.documents) {
                Some(p) => p,
                None => scripts::documents()?,
            };
            let dest = scripts::destination(name, &docs)?;
            protect_config(&dest)?;
            output::write(&dest, &std::fs::read(&input)?, &[&input], force)?;
            println!("Installed {}", dest.display());
        }
        Command::Uuid => println!("{}", uuid::Uuid::new_v4()),
    }
    Ok(())
}
