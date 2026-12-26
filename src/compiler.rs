use std::{
    env, fs,
    path::{Path, PathBuf},
    sync::LazyLock,
};

use anyhow::{Context, Result, ensure};
use regex::Regex;
use zeroize::Zeroizing;

use crate::crypto::{encode, sign};

const NL: &str = if cfg!(windows) { "\r\n" } else { "\n" };
static INCLUDE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?im)^(\t| *)--\[\[\s*#include "([^"]*)"\s*\]\]\r?\n?"#).unwrap()
});
static ENCODE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"(?i)--\[\[\s*#encode "([^"]*)"\s*\]\]"#).unwrap());

fn read(path: &Path) -> Result<String> {
    let b = fs::read(path).with_context(|| format!("Cannot read {}", path.display()))?;
    let text = match b.as_slice() {
        [255, 254, 0, 0, rest @ ..] => utf32(rest, u32::from_le_bytes),
        [0, 0, 254, 255, rest @ ..] => utf32(rest, u32::from_be_bytes),
        [255, 254, rest @ ..] => utf16(rest, u16::from_le_bytes),
        [254, 255, rest @ ..] => utf16(rest, u16::from_be_bytes),
        [239, 187, 191, rest @ ..] => String::from_utf8_lossy(rest).into_owned(),
        _ => String::from_utf8(b)
            .unwrap_or_else(|e| String::from_utf8_lossy(e.as_bytes()).into_owned()),
    };
    Ok(text)
}

fn utf16(data: &[u8], decode: fn([u8; 2]) -> u16) -> String {
    let units = data.as_chunks::<2>().0.iter().copied().map(decode);
    char::decode_utf16(units)
        .map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER))
        .collect()
}

fn utf32(data: &[u8], decode: fn([u8; 4]) -> u32) -> String {
    data.as_chunks::<4>()
        .0
        .iter()
        .map(|&bytes| char::from_u32(decode(bytes)).unwrap_or(char::REPLACEMENT_CHARACTER))
        .collect()
}

/// Options for embedding the compiler. Legacy diagnostics are opt-in.
#[derive(Debug, Clone)]
pub struct Options {
    pub comments: bool,
    pub max_depth: usize,
    pub legacy: bool,
    pub root: Option<PathBuf>,
    pub line_endings: LineEndings,
}
impl Default for Options {
    fn default() -> Self {
        Self {
            comments: false,
            max_depth: 64,
            legacy: false,
            root: None,
            line_endings: LineEndings::Native,
        }
    }
}
#[derive(Default, Debug, Copy, Clone, clap::ValueEnum, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LineEndings {
    #[default]
    Native,
    Lf,
    Crlf,
    Preserve,
}
impl LineEndings {
    fn newline(self) -> &'static str {
        match self {
            Self::Lf => "\n",
            Self::Crlf => "\r\n",
            _ => NL,
        }
    }

    fn apply(self, s: String) -> String {
        if matches!(self, Self::Preserve) || (self.newline() == "\n" && !s.contains('\r')) {
            return s;
        }
        s.replace("\r\n", "\n")
            .replace('\r', "\n")
            .replace('\n', self.newline())
    }
}
pub struct Compilation {
    endings: LineEndings,
    pub code: String,
    pub dependencies: Vec<PathBuf>,
}
struct Compiler<'a> {
    options: &'a Options,
    source: Option<(PathBuf, &'a str)>,
    source_used: bool,
    dir: PathBuf,
    root: PathBuf,
    stack: Vec<PathBuf>,
    dependencies: Vec<PathBuf>,
}
// A fallible replacement pass. Return the original allocation if nothing matches.
fn rewrite(
    code: String,
    pattern: &Regex,
    mut emit: impl FnMut(&regex::Captures<'_>, &mut String) -> Result<()>,
) -> Result<String> {
    let mut hits = pattern.captures_iter(&code).peekable();
    if hits.peek().is_none() {
        return Ok(code);
    }
    let mut out = String::with_capacity(code.len());
    let mut pos = 0;
    for cap in hits {
        let m = cap.get(0).unwrap();
        out.push_str(&code[pos..m.start()]);
        emit(&cap, &mut out)?;
        pos = m.end();
    }
    out.push_str(&code[pos..]);
    Ok(out)
}
impl Compiler<'_> {
    fn read_source(&mut self, path: &Path) -> Result<String> {
        if let Some((id, text)) = &self.source
            && id == path
        {
            self.source_used = true;
            return Ok(text.trim_start_matches('\u{feff}').to_owned());
        }
        read(path)
    }
    fn resolve(&mut self, path: &Path) -> Result<PathBuf> {
        let id = path
            .canonicalize()
            .with_context(|| format!("Resolving {}", path.display()))?;
        ensure!(
            self.options.legacy || id.starts_with(&self.root),
            "{} is outside the project root {}",
            path.display(),
            self.root.display()
        );
        ensure!(id.is_file(), "Expected a file at {}", path.display());
        self.dependencies.push(id.clone());
        Ok(id)
    }
    fn expand(&mut self, code: String, indent: &str) -> Result<String> {
        rewrite(code, &INCLUDE, |cap, out| {
            let prefix = format!("{indent}{}", &cap[1]);
            let path = self.dir.join(&cap[2]);
            let name = path.display();
            if self.options.legacy && !path.is_file() {
                out.push_str(&format!("ERROR - NOT FOUND:: {name}"));
                return Ok(());
            }
            let id = self.resolve(&path)?;
            if self.stack.contains(&id) {
                let chain = self
                    .stack
                    .iter()
                    .map(|p| p.display().to_string())
                    .collect::<Vec<_>>()
                    .join(" >> ");
                let msg = format!("ERROR - RECURSIVE INCLUDE: {chain} >> {name}");
                ensure!(self.options.legacy, "{msg}");
                out.push_str(&msg);
                return Ok(());
            }
            ensure!(
                self.stack.len() <= self.options.max_depth,
                "Include depth exceeds {} at {name}",
                self.options.max_depth
            );
            if self.options.legacy {
                println!("Including {name}");
            }
            self.stack.push(id.clone());
            let child_indent = if self.options.legacy { &prefix } else { "" };
            let source = self.read_source(&id)?;
            let mut text = self
                .expand(source, child_indent)
                .with_context(|| format!("Including {name}"))?;
            self.stack.pop();
            if self.options.comments {
                text = format!(
                    "\r\n--[[ BEGIN INCLUDE {name} ]]\r\n{text}\r\n--[[ END INCLUDE {name} ]]\r\n"
                );
            }
            if text.contains('\r') {
                text = text.replace("\r\n", "\n").replace('\r', "\n");
            }
            for line in text.lines() {
                out.push_str(&prefix);
                out.push_str(line);
                out.push_str(NL);
            }
            Ok(())
        })
    }
    fn assets(&mut self, code: String) -> Result<String> {
        rewrite(code, &ENCODE, |cap, out| {
            let path = self.dir.join(&cap[1]);
            if self.options.legacy && !path.is_file() {
                out.push_str(&format!("File {} does not exist", path.display()));
                return Ok(());
            }
            let file = self.resolve(&path)?;
            match fs::read(&file) {
                Ok(data) => out.push_str(&encode(&data)),
                Err(err) if self.options.legacy => out.push_str(&format!(
                    "Could not read {} because of {err}",
                    file.display()
                )),
                Err(err) => {
                    return Err(err).with_context(|| format!("Encoding {}", path.display()));
                }
            }
            Ok(())
        })
    }
}

impl Options {
    pub fn build(&self, input: &Path) -> Result<Compilation> {
        self.build_with_source(input, None)
    }

    /// Substitute a pending edit during expansion, before signing or writing files.
    pub fn build_with_source(
        &self,
        input: &Path,
        source: Option<(&Path, &str)>,
    ) -> Result<Compilation> {
        ensure!(
            (1..=128).contains(&self.max_depth),
            "max_depth must be 1 through 128"
        );
        let dir = self
            .root
            .clone()
            .unwrap_or_else(|| input.parent().unwrap_or(Path::new(".")).to_owned());
        let root = if dir.as_os_str().is_empty() {
            env::current_dir()?
        } else {
            dir.canonicalize()
                .with_context(|| format!("Resolving project root {}", dir.display()))?
        };
        let mut c = Compiler {
            options: self,
            source: match source {
                Some((file, text)) => Some((file.canonicalize()?, text)),
                None => None,
            },
            source_used: false,
            dir,
            root,
            stack: vec![],
            dependencies: vec![],
        };
        let id = c.resolve(input)?;
        c.stack.push(id.clone());
        let entry = c.read_source(&id)?;
        let expanded = c.expand(entry, "")?;
        if let Some((file, _)) = source {
            ensure!(
                c.source_used,
                "{} is not included in the build",
                file.display()
            );
        }
        let code = self.line_endings.apply(c.assets(expanded)?);
        Ok(Compilation {
            endings: self.line_endings,
            code,
            dependencies: c.dependencies,
        })
    }
}
fn legacy(verbose: bool) -> Options {
    Options {
        comments: verbose,
        legacy: true,
        max_depth: 128,
        line_endings: LineEndings::Preserve,
        root: None,
    }
}
pub fn compile(input: &Path, verbose: bool) -> Result<String> {
    Ok(legacy(verbose).build(input)?.code)
}
impl Compilation {
    pub fn sign_with(&mut self, file: &Path) -> Result<()> {
        let xml = Zeroizing::new(read(file)?);
        append(&mut self.code, &xml, self.endings)?;
        self.dependencies.push(file.to_owned());
        Ok(())
    }
    pub fn write(&self, dest: &Path, overwrite: bool) -> Result<()> {
        crate::output::write(dest, self.code.as_bytes(), &self.dependencies, overwrite)
    }
}
pub fn sign_and_append(code: &mut String, xml: &str) -> Result<()> {
    append(code, xml, LineEndings::Native)
}
fn append(code: &mut String, xml: &str, endings: LineEndings) -> Result<()> {
    let nl = endings.newline();
    let bytes: Vec<_> = code
        .chars()
        .flat_map(|c| (c as u32).to_le_bytes())
        .collect();
    let signature = encode(&sign(xml, &bytes)?);

    code.push_str("--[[--BEGIN CERTIFIED SIGNATURE-");
    code.push_str(nl);
    for chunk in signature.as_bytes().chunks(32) {
        code.push_str(std::str::from_utf8(chunk)?);
        code.push_str(nl);
    }
    code.push_str("------END CERTIFIED SIGNATURE-]]");
    code.push_str(nl);
    Ok(())
}
pub fn run(args: &[String]) -> Result<()> {
    println!("Starting Compile...");
    ensure!(
        args.len() >= 2,
        "Usage: PLUGCC <name> <input> [sign|-] [verbose|-] [debug|-]"
    );
    let input = Path::new(&args[1]);
    let output = input.with_file_name(format!("{}.qplug", args[0]));
    let signing = args.len() > 3 && args[2] == "sign";
    let verbose = args.len() > 4 && args[3] == "verbose";
    if signing {
        println!("SignPlugin is true");
    }
    if verbose {
        println!("Output Verbose is true");
    }
    if args.len() == 5 && args[4] == "debug" {
        eprintln!("Attach a debugger manually to PID {}", std::process::id());
    }
    println!("{}", input.display());
    let mut build = legacy(verbose).build(input)?;
    println!("Writing plugin: {}", output.display());
    if signing {
        let file = env::current_exe()?.with_file_name("QPLUG_Private_key.xml");
        build.sign_with(&file)?;
        println!("Signing Plugin with QSC key...");
    }
    build.write(&output, true)
}
