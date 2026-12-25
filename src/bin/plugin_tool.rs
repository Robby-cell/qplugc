fn main() {
    if let Err(err) = qsys_tools::cli::run(&std::env::args().skip(1).collect::<Vec<_>>()) {
        println!("{err:#}");
        std::process::exit(-1)
    }
}
