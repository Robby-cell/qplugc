use qsys_tools::scripts;

fn main() -> anyhow::Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    anyhow::ensure!(args.len() == 2, "Usage: copy_plugin <workspace> <basename>");
    let dst = scripts::copy_plugin(
        std::path::Path::new(&args[0]),
        &args[1],
        &scripts::documents()?,
    )?;
    println!("Copied {}", dst.display());
    Ok(())
}
