use std::process::ExitCode;

fn main() -> ExitCode {
    match cha2hare_cli::cli::run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(failure) => {
            eprintln!("{}", failure.headline());
            if let Some(hint) = failure.hint() {
                eprintln!("  {hint}");
            }
            ExitCode::from(failure.code())
        }
    }
}
