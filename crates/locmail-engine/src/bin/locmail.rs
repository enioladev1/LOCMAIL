//! The LOC MAIL command-line program.

#[tokio::main]
async fn main() -> std::process::ExitCode {
    locmail_engine::cli::main().await
}
