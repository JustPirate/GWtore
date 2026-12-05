use gwtore::daemon;

fn main() {
    let result = daemon::socket_path().and_then(|path| {
        println!("gwtored: listening on {}", path.display());
        daemon::run(&path)
    });
    if let Err(error) = result {
        eprintln!("gwtored: {error}");
        std::process::exit(1);
    }
}
