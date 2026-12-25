fn main() {
    if std::env::args_os().len() != 1 {
        eprintln!("Usage: uuidgen");
        std::process::exit(1);
    }
    println!("{}", uuid::Uuid::new_v4());
}
