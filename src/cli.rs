//! Command-line handling and the application flow.
//!
//! `execute` is the whole program minus printing: parse arguments, read the
//! file, parse and normalise the dataset (invalid records are kept aside),
//! evaluate every venue against the hard requirements, rank the survivors and
//! render the report.

use std::fmt;
use std::fs;
use std::io;
use std::path::PathBuf;

use crate::filter::{evaluate_all, BudgetScope, Requirements};
use crate::models::Dataset;
use crate::normalize::{parse_dataset, DatasetError};
use crate::output::render;
use crate::ranking::rank;

pub const DEFAULT_INPUT: &str = "data/venues.json";

#[derive(Debug, Clone, PartialEq)]
pub struct Options {
    pub input: PathBuf,
    pub headcount: u32,
    pub budget_scope: BudgetScope,
}

impl Options {
    pub fn requirements(&self) -> Requirements {
        Requirements {
            headcount: self.headcount,
            budget_scope: self.budget_scope,
            ..Requirements::default()
        }
    }
}

impl Default for Options {
    fn default() -> Self {
        Options {
            input: PathBuf::from(DEFAULT_INPUT),
            headcount: Requirements::default().headcount,
            budget_scope: BudgetScope::AllIn,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Command {
    Help,
    Run(Options),
}

#[derive(Debug)]
pub enum AppError {
    /// Bad command line. Exit code 2.
    Usage(String),
    /// The input file could not be read. Exit code 1.
    Read { path: PathBuf, source: io::Error },
    /// The file was read but is not a usable dataset. Exit code 1.
    Dataset { path: PathBuf, source: DatasetError },
    /// The file has records, but none could be evaluated. Exit code 1. The
    /// report (listing every invalid record) is still available via `report`.
    NoUsableVenues {
        path: PathBuf,
        invalid: usize,
        report: String,
    },
}

impl AppError {
    pub fn exit_code(&self) -> u8 {
        match self {
            AppError::Usage(_) => 2,
            AppError::Read { .. } | AppError::Dataset { .. } | AppError::NoUsableVenues { .. } => 1,
        }
    }

    /// Text to print on stdout even though the run failed.
    pub fn report(&self) -> Option<&str> {
        match self {
            AppError::NoUsableVenues { report, .. } => Some(report),
            _ => None,
        }
    }
}

impl fmt::Display for AppError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            AppError::Usage(message) => {
                write!(f, "{message}\nTry 'venue-shortlist --help' for usage.")
            }
            AppError::Read { path, source } => {
                let path = path.display();
                match source.kind() {
                    io::ErrorKind::NotFound => write!(
                        f,
                        "input file not found: {path}\nCheck the path or pass --input PATH."
                    ),
                    io::ErrorKind::PermissionDenied => {
                        write!(f, "cannot read {path}: permission denied")
                    }
                    io::ErrorKind::InvalidData => {
                        write!(f, "cannot read {path}: the file is not valid UTF-8 text")
                    }
                    _ => write!(f, "cannot read {path}: {source}"),
                }
            }
            AppError::Dataset { path, source } => {
                write!(f, "{}: {source}", path.display())
            }
            AppError::NoUsableVenues { path, invalid, .. } => write!(
                f,
                "{}: none of the {invalid} record(s) could be read as a venue, so nothing can be \
                 evaluated; the invalid records are listed in the report on stdout",
                path.display()
            ),
        }
    }
}

impl std::error::Error for AppError {}

pub fn help_text() -> String {
    format!(
        "\
venue-shortlist - ranked venue shortlist for the annual partner day

USAGE:
    venue-shortlist [OPTIONS]

OPTIONS:
    --input <PATH>        Venue data file (JSON) [default: {DEFAULT_INPUT}]
    --headcount <N>       Guests the seated plenary must hold, a positive whole
                          number [default: {headcount}]
    --catering-separate   Assess the venue cost only, because catering has its own
                          budget. The report is labelled venue-only and never
                          claims the all-in budget is met [default: all-in]
    -h, --help            Show this help

OUTPUT:
    Venues are sorted into three groups: ELIGIBLE (every hard requirement
    confirmed, ranked), NEEDS CONFIRMATION (nothing failed, but important facts
    are unknown; ranked separately) and REJECTED (a hard requirement failed).
    Records that cannot be read are listed, never dropped.

EXIT CODES:
    0 success    1 input file or data problem    2 invalid command line
",
        headcount = Requirements::default().headcount
    )
}

fn usage(message: impl Into<String>) -> AppError {
    AppError::Usage(message.into())
}

/// Splits "--name=value" into ("--name", Some("value")).
fn split_flag(arg: &str) -> (&str, Option<&str>) {
    match arg.split_once('=') {
        Some((name, value)) if name.starts_with("--") => (name, Some(value)),
        _ => (arg, None),
    }
}

fn parse_headcount(text: &str) -> Result<u32, AppError> {
    match text.trim().parse::<u32>() {
        Ok(n) if n > 0 => Ok(n),
        _ => Err(usage(format!(
            "invalid headcount '{text}': expected a positive whole number"
        ))),
    }
}

/// Parses the arguments after the program name. `--help` wins over everything.
pub fn parse_args(args: &[String]) -> Result<Command, AppError> {
    if args.iter().any(|a| a == "--help" || a == "-h") {
        return Ok(Command::Help);
    }

    let mut options = Options::default();
    let (mut seen_input, mut seen_headcount, mut seen_separate) = (false, false, false);
    let mut remaining = args.iter();
    while let Some(arg) = remaining.next() {
        let (name, inline) = split_flag(arg);
        let mut value = |flag: &str| -> Result<String, AppError> {
            match inline {
                Some(v) => Ok(v.to_string()),
                None => remaining
                    .next()
                    .cloned()
                    .ok_or_else(|| usage(format!("{flag} requires a value"))),
            }
        };
        let once = |seen: &mut bool, flag: &str| -> Result<(), AppError> {
            if std::mem::replace(seen, true) {
                Err(usage(format!("{flag} was given more than once")))
            } else {
                Ok(())
            }
        };
        match name {
            "--input" => {
                once(&mut seen_input, name)?;
                let path = value(name)?;
                if path.is_empty() {
                    return Err(usage("--input requires a non-empty path"));
                }
                options.input = PathBuf::from(path);
            }
            "--headcount" => {
                once(&mut seen_headcount, name)?;
                options.headcount = parse_headcount(&value(name)?)?;
            }
            "--catering-separate" if inline.is_none() => {
                once(&mut seen_separate, name)?;
                options.budget_scope = BudgetScope::VenueOnly;
            }
            "--catering-separate" => return Err(usage("--catering-separate takes no value")),
            _ => return Err(usage(format!("unknown argument '{arg}'"))),
        }
    }
    Ok(Command::Run(options))
}

/// Reads and parses the input file. Invalid records stay in `Dataset::invalid`.
pub fn load_dataset(path: &PathBuf) -> Result<Dataset, AppError> {
    let text = fs::read_to_string(path).map_err(|source| AppError::Read {
        path: path.clone(),
        source,
    })?;
    parse_dataset(&text).map_err(|source| AppError::Dataset {
        path: path.clone(),
        source,
    })
}

/// Evaluates, ranks and renders an already loaded dataset.
pub fn report_for(dataset: &Dataset, requirements: &Requirements, input_label: &str) -> String {
    let evaluations = evaluate_all(&dataset.venues, requirements);
    let ranking = rank(evaluations, requirements);
    render(dataset, &ranking, requirements, input_label)
}

pub fn run(options: &Options) -> Result<String, AppError> {
    let dataset = load_dataset(&options.input)?;
    let label = options.input.display().to_string();
    let report = report_for(&dataset, &options.requirements(), &label);
    if dataset.venues.is_empty() {
        return Err(AppError::NoUsableVenues {
            path: options.input.clone(),
            invalid: dataset.invalid.len(),
            report,
        });
    }
    Ok(report)
}

/// Whole program: text to print on success (help or the report).
pub fn execute(args: &[String]) -> Result<String, AppError> {
    match parse_args(args)? {
        Command::Help => Ok(help_text()),
        Command::Run(options) => run(&options),
    }
}
