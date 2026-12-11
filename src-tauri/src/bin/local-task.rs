#[tokio::main]
async fn main() {
    if let Err(error) = ohmyworkpanel_lib::agents::local_tasks::run_cli().await {
        eprintln!("{error}");
        std::process::exit(1);
    }
}
