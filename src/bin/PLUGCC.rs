fn main() -> anyhow::Result<()> {
    qsys_tools::compiler::run(&std::env::args().skip(1).collect::<Vec<_>>())
}
