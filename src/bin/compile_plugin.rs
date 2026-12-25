fn main() -> anyhow::Result<()> {
    let mode = std::env::args().nth(1).unwrap_or_default();
    if mode == "CANCEL" {
        std::process::exit(1);
    }
    qsys_tools::scripts::prepare(std::path::Path::new("info.lua"), &mode)
}
