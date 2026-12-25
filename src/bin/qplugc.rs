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
    /// Expand Lua directives and emit a .qplug file.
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
        info: Option<PathBuf>,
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
    if let Command::Compile { input, .. } = &mut args.command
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
            check,
            force,
        } => {
            let c = cfg.compile;
            let input = input
                .or(c.input)
                .context("Specify input or compile.input")?;
            let dest = output
                .or(c.output)
                .unwrap_or_else(|| input.with_extension("qplug"));
            let opts = Options {
                comments: comments.unwrap_or(c.comments),
                root: root.or(c.root),
                line_endings: line_endings.unwrap_or(c.line_endings),
                max_depth: max_depth.unwrap_or(Options::default().max_depth),
                ..Default::default()
            };
            let mut build = opts.build(&input)?;
            if let Some(key) = signing_key {
                build.sign_with(&key)?;
            }
            if check {
                println!("Validated {} ({} bytes)", input.display(), build.code.len());
            } else {
                protect_config(&dest)?;
                build.write(&dest, force)?;
                println!("Compiled {}", dest.display());
            }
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
