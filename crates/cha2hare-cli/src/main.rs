fn main() -> std::process::ExitCode {
    if let Err(err) = cha2hare_cli::cli::run() {
        eprintln!("错误: {err}");
        return std::process::ExitCode::FAILURE;
    }
    std::process::ExitCode::SUCCESS
}
