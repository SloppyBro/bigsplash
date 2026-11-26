fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let opts = match replayer::parse_args(&args) {
        Ok(Some(o)) => o,
        Ok(None) => {
            println!("{}", replayer::USAGE);
            return;
        }
        Err(e) => {
            eprintln!("error: {e}\n{}", replayer::USAGE);
            std::process::exit(2);
        }
    };
    match replayer::run(&opts) {
        Ok(s) => std::process::exit(s.exit_code()),
        Err(e) => {
            eprintln!("error: {e}");
            std::process::exit(2);
        }
    }
}
