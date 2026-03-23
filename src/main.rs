mod audio;
mod volume;

use openaction::{register_action, run};

#[tokio::main]
async fn main() {
	let log_level = std::env::var("RUST_LOG")
		.ok()
		.and_then(|s| s.parse().ok())
		.unwrap_or(log::LevelFilter::Info);

	if let Err(e) = simplelog::TermLogger::init(
		log_level,
		simplelog::Config::default(),
		simplelog::TerminalMode::Stdout,
		simplelog::ColorChoice::Never,
	) {
		eprintln!("logger init failed: {e}");
	}

	register_action(volume::VolumeAction::new()).await;
	if let Err(e) = run(std::env::args().collect()).await {
		log::error!("plugin exited with error: {e}");
		std::process::exit(1);
	}
}
