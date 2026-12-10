use std::io::Write;
use std::process::ExitCode;

use venue_shortlist::cli::execute;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match execute(&args) {
        Ok(text) => {
            // A closed pipe (e.g. `| head`) is not an error worth reporting.
            let _ = std::io::stdout().write_all(text.as_bytes());
            ExitCode::SUCCESS
        }
        Err(error) => {
            if let Some(report) = error.report() {
                let _ = std::io::stdout().write_all(report.as_bytes());
            }
            eprintln!("error: {error}");
            ExitCode::from(error.exit_code())
        }
    }
}
