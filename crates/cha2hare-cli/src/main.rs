use std::process::ExitCode;

fn main() -> ExitCode {
    match cha2hare_cli::cli::run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("错误: {err}");
            ExitCode::from(err.code())
        }
    }
}
