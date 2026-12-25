use std::path::Path;

use anyhow::{Result, ensure};
use clap::ValueEnum;

pub use crate::package::{from_text_mode, read_text, write_text};

use crate::package::Mode;

const USAGE: &str = "plugin_tool.exe encrypt {-i|--input-file} <input_file> [{-o|--output-file} <output_file>] [{-m|--mode} {CoreOnly|CoreAndEmulate|CoreOnlyV3|CoreAndEmulateV3|Legacy}]";
fn usage() {
    println!("plugin_tool.exe {{version|-v|--version}}");
    println!("plugin_tool.exe {{help|-h|--help|?}}");
    println!("{USAGE}");
}
pub fn run(args: &[String]) -> Result<()> {
    match args.first().map(|s| s.to_ascii_lowercase()).as_deref() {
        Some("version" | "-v" | "--version") => println!("{}", env!("CARGO_PKG_VERSION")),
        None | Some("help" | "-h" | "--help" | "?" | "sign" | "decrypt" | "verify") => usage(),
        Some("encrypt") if args.len() == 1 => println!("{USAGE}"),
        Some("encrypt") => package(&args[1..])?,
        _ => {}
    }
    Ok(())
}
fn package(args: &[String]) -> Result<()> {
    // The last occurrence of each flag wins. Preserve the legacy alias priority.
    let value = |key: &str| {
        args.iter()
            .rposition(|s| s.eq_ignore_ascii_case(key))
            .and_then(|i| args.get(i + 1))
            .filter(|s| !s.is_empty() && !s.starts_with('-'))
            .map(String::as_str)
    };
    let get = |a, b| value(a).or_else(|| value(b)).unwrap_or_default();
    let requested = get("--mode", "-m");
    let mode = if requested.is_empty() {
        Mode::default()
    } else {
        Mode::from_str(requested, true).map_err(|_| {
            anyhow::anyhow!(
                "Error: --mode must be one of: {}",
                Mode::ALL.map(Mode::name).join(", ")
            )
        })?
    };
    let input = get("-i", "--input-file");
    ensure!(!input.is_empty(), "Error: -i is a required argument");
    let input = Path::new(input);

    let dest = match get("-o", "--output-file") {
        "" => input.with_extension(mode.extension()),
        path => path.into(),
    };
    let data = read_text(input, true)?;
    println!("v{} encryption detected", mode.version());
    mode.write(&data, input, &dest, true)
}
