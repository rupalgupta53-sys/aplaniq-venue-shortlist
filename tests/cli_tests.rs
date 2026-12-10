use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command as Process;

use serde_json::json;
use venue_shortlist::cli::*;
use venue_shortlist::filter::{BudgetScope, Requirements};

// ---- helpers ---------------------------------------------------------------------

fn args(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| s.to_string()).collect()
}

fn parsed(items: &[&str]) -> Options {
    match parse_args(&args(items)) {
        Ok(Command::Run(options)) => options,
        other => panic!("expected a run command for {items:?}, got {other:?}"),
    }
}

fn usage_error(items: &[&str]) -> String {
    match parse_args(&args(items)) {
        Err(error @ AppError::Usage(_)) => {
            assert_eq!(error.exit_code(), 2, "{items:?}");
            error.to_string()
        }
        other => panic!("expected a usage error for {items:?}, got {other:?}"),
    }
}

/// Files go under cargo's per-target temp dir, one name per test.
fn temp_file(name: &str, contents: &[u8]) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"));
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join(format!("cli-{name}"));
    fs::write(&path, contents).unwrap();
    path
}

fn run_file(path: &Path) -> Result<String, AppError> {
    execute(&args(&["--input", path.to_str().unwrap()]))
}

fn binary(items: &[&str]) -> std::process::Output {
    Process::new(env!("CARGO_BIN_EXE_venue-shortlist"))
        .args(items)
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .expect("binary runs")
}

fn stdout(output: &std::process::Output) -> String {
    String::from_utf8(output.stdout.clone()).unwrap()
}

fn stderr(output: &std::process::Output) -> String {
    String::from_utf8(output.stderr.clone()).unwrap()
}

// ---- arguments ----------------------------------------------------------------------

#[test]
fn help_is_recognised_in_both_spellings_and_wins_over_other_arguments() {
    for items in [
        vec!["--help"],
        vec!["-h"],
        vec!["--bogus", "--help"],
        vec!["--headcount", "abc", "-h"],
    ] {
        assert_eq!(
            parse_args(&args(&items)).unwrap(),
            Command::Help,
            "{items:?}"
        );
    }
}

#[test]
fn help_text_documents_every_option_and_the_defaults() {
    let help = execute(&args(&["--help"])).unwrap();
    for needle in [
        "USAGE",
        "--input <PATH>",
        "--headcount <N>",
        "--catering-separate",
        "--help",
        "data/venues.json",
        "[default: 120]",
        "EXIT CODES",
    ] {
        assert!(help.contains(needle), "help is missing '{needle}'");
    }
    assert!(
        !help.contains("--budget"),
        "no undocumented or unneeded flags"
    );
}

#[test]
fn defaults_are_the_bundled_data_120_guests_and_all_in() {
    let options = parsed(&[]);
    assert_eq!(options.input, PathBuf::from("data/venues.json"));
    assert_eq!(options.headcount, 120);
    assert_eq!(options.budget_scope, BudgetScope::AllIn);
    assert_eq!(options, Options::default());
}

#[test]
fn the_default_headcount_comes_from_the_requirements_not_a_second_constant() {
    assert_eq!(
        Options::default().headcount,
        Requirements::default().headcount
    );
}

#[test]
fn custom_input_is_accepted_with_a_space_or_an_equals_sign() {
    assert_eq!(
        parsed(&["--input", "other.json"]).input,
        PathBuf::from("other.json")
    );
    assert_eq!(
        parsed(&["--input=other.json"]).input,
        PathBuf::from("other.json")
    );
    assert_eq!(
        parsed(&["--input=dir/with space.json"]).input,
        PathBuf::from("dir/with space.json")
    );
}

#[test]
fn custom_headcount_is_accepted_and_reaches_the_requirements() {
    assert_eq!(parsed(&["--headcount", "80"]).headcount, 80);
    assert_eq!(parsed(&["--headcount=200"]).headcount, 200);
    let requirements = parsed(&["--headcount", "80"]).requirements();
    assert_eq!(requirements.headcount, 80);
    assert_eq!(
        requirements.budget_eur, 15_000.0,
        "the budget stays provisional"
    );
}

#[test]
fn catering_separate_switches_to_the_venue_only_scope() {
    let options = parsed(&["--catering-separate"]);
    assert_eq!(options.budget_scope, BudgetScope::VenueOnly);
    assert_eq!(options.requirements().budget_scope, BudgetScope::VenueOnly);
}

#[test]
fn options_combine_in_any_order() {
    let a = parsed(&[
        "--input",
        "x.json",
        "--headcount",
        "90",
        "--catering-separate",
    ]);
    let b = parsed(&["--catering-separate", "--headcount=90", "--input=x.json"]);
    assert_eq!(a, b);
    assert_eq!(a.headcount, 90);
}

#[test]
fn invalid_headcounts_are_usage_errors() {
    for bad in ["0", "-5", "abc", "1.5", "", " ", "12x", "99999999999"] {
        let message = usage_error(&["--headcount", bad]);
        assert!(message.contains("invalid headcount"), "{bad}: {message}");
        assert!(message.contains("positive whole number"), "{bad}");
        assert!(message.contains("--help"), "usage errors point to --help");
    }
    assert!(usage_error(&["--headcount=0"]).contains("invalid headcount '0'"));
}

#[test]
fn options_that_need_a_value_say_so() {
    assert!(usage_error(&["--input"]).contains("--input requires a value"));
    assert!(usage_error(&["--headcount"]).contains("--headcount requires a value"));
    assert!(usage_error(&["--input="]).contains("non-empty path"));
}

#[test]
fn unknown_and_unexpected_arguments_are_rejected() {
    for bad in [
        "--budget",
        "--verbose",
        "-x",
        "venues.json",
        "--Headcount",
        "--catering",
    ] {
        let message = usage_error(&[bad]);
        assert!(message.contains("unknown argument"), "{bad}: {message}");
        assert!(message.contains(bad), "the argument is named: {message}");
    }
    assert!(usage_error(&["--budget=5"]).contains("unknown argument '--budget=5'"));
    assert!(usage_error(&["--catering-separate=yes"]).contains("takes no value"));
}

#[test]
fn repeating_an_option_is_an_error_rather_than_a_silent_override() {
    assert!(usage_error(&["--headcount", "80", "--headcount", "90"]).contains("more than once"));
    assert!(usage_error(&["--input", "a", "--input=b"]).contains("more than once"));
    assert!(usage_error(&["--catering-separate", "--catering-separate"]).contains("more than once"));
}

// ---- input errors ---------------------------------------------------------------------------

#[test]
fn a_missing_input_file_is_a_clear_runtime_error() {
    let path = PathBuf::from("no/such/venues.json");
    let error = run_file(&path).unwrap_err();
    assert!(matches!(error, AppError::Read { .. }));
    assert_eq!(error.exit_code(), 1);
    let message = error.to_string();
    assert!(
        message.contains("input file not found: no/such/venues.json"),
        "{message}"
    );
    assert!(message.contains("--input"));
}

#[test]
fn a_directory_given_as_input_is_reported_not_crashed_on() {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"));
    let error = run_file(&dir).unwrap_err();
    assert!(matches!(error, AppError::Read { .. }));
    assert!(error.to_string().contains("cannot read"));
}

#[cfg(unix)]
#[test]
fn an_unreadable_file_reports_permission_denied() {
    use std::os::unix::fs::PermissionsExt;
    let path = temp_file("no-permission.json", b"{}");
    fs::set_permissions(&path, fs::Permissions::from_mode(0o000)).unwrap();
    if fs::read(&path).is_ok() {
        // Running as a user that ignores file modes (e.g. root): nothing to test.
        return;
    }
    let error = run_file(&path).unwrap_err();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();
    assert!(error.to_string().contains("permission denied"), "{error}");
    assert_eq!(error.exit_code(), 1);
}

#[test]
fn a_file_that_is_not_text_is_reported() {
    let path = temp_file("binary.json", &[0xff, 0xfe, 0x00, 0x9f]);
    let error = run_file(&path).unwrap_err();
    assert!(error.to_string().contains("not valid UTF-8"), "{error}");
}

#[test]
fn invalid_json_is_a_clear_data_error() {
    let path = temp_file("bad-json.json", b"{ \"venues\": [ { oops } ] }");
    let error = run_file(&path).unwrap_err();
    assert!(matches!(error, AppError::Dataset { .. }));
    assert_eq!(error.exit_code(), 1);
    let message = error.to_string();
    assert!(
        message.contains("bad-json.json") && message.contains("not valid JSON"),
        "{message}"
    );
}

#[test]
fn a_missing_venues_array_is_a_clear_data_error() {
    for (name, body) in [
        ("no-venues.json", r#"{"source": "x"}"#),
        ("array-root.json", "[]"),
    ] {
        let path = temp_file(name, body.as_bytes());
        let error = run_file(&path).unwrap_err();
        assert!(
            error.to_string().contains("no top-level \"venues\" array"),
            "{error}"
        );
        assert_eq!(error.exit_code(), 1);
    }
}

#[test]
fn an_empty_dataset_is_an_error_with_a_non_zero_exit() {
    let path = temp_file("empty.json", br#"{"venues": []}"#);
    let error = run_file(&path).unwrap_err();
    assert!(error.to_string().contains("no venue records"), "{error}");
    assert_eq!(error.exit_code(), 1);
}

#[test]
fn one_malformed_record_does_not_stop_the_report() {
    let body = json!({"venues": [
        {"id": "a", "name": "Alpha", "city": "Utrecht", "capacity": 150},
        "not an object",
        {"id": "b", "name": "Beta", "city": "Utrecht", "capacity": 150}
    ]})
    .to_string();
    let path = temp_file("one-bad-record.json", body.as_bytes());
    let report = run_file(&path).expect("the file is usable");
    assert!(report.contains("INVALID RECORDS (1)"));
    assert!(report.contains("0 eligible + 2 need confirmation + 0 rejected + 1 invalid = 3"));
    assert!(report.contains("Alpha (a)") && report.contains("Beta (b)"));
}

// ---- the real binary ----------------------------------------------------------------------------

#[test]
fn binary_help_prints_usage_and_exits_zero() {
    let output = binary(&["--help"]);
    assert!(output.status.success());
    assert!(stdout(&output).contains("USAGE"));
    assert!(stderr(&output).is_empty());
}

#[test]
fn binary_reports_bad_arguments_on_stderr_with_exit_code_two() {
    for items in [
        vec!["--nonsense"],
        vec!["--headcount", "zero"],
        vec!["--input"],
    ] {
        let output = binary(&items);
        assert_eq!(output.status.code(), Some(2), "{items:?}");
        assert!(stdout(&output).is_empty(), "nothing on stdout for an error");
        let message = stderr(&output);
        assert!(message.starts_with("error: "), "{message}");
        assert!(message.contains("--help"));
    }
}

#[test]
fn binary_reports_a_missing_file_with_exit_code_one() {
    let output = binary(&["--input", "definitely/missing.json"]);
    assert_eq!(output.status.code(), Some(1));
    assert!(stdout(&output).is_empty());
    assert!(stderr(&output).contains("input file not found"));
}

#[test]
fn binary_runs_the_bundled_dataset_with_no_arguments() {
    let output = binary(&[]);
    assert!(output.status.success(), "{}", stderr(&output));
    let report = stdout(&output);
    assert!(report.contains("data/venues.json (30 records"));
    assert!(report.contains("5 eligible, 13 need confirmation, 12 rejected, 0 invalid"));
    assert!(stderr(&output).is_empty());
}

#[test]
fn binary_honours_every_option() {
    let output = binary(&[
        "--input",
        "data/venues.json",
        "--headcount",
        "80",
        "--catering-separate",
    ]);
    assert!(output.status.success());
    let report = stdout(&output);
    assert!(report.contains("80 guests"));
    assert!(report.contains("VENUE-ONLY assessment"));
    assert!(report.contains("10 eligible, 13 need confirmation, 7 rejected"));
}

#[test]
fn binary_output_is_identical_between_runs() {
    let first = binary(&[]);
    let second = binary(&[]);
    assert_eq!(stdout(&first), stdout(&second));
}

#[test]
fn binary_reports_a_bad_file_with_exit_code_one_and_a_message() {
    let path = temp_file("binary-bad.json", b"not json at all");
    let output = binary(&["--input", path.to_str().unwrap()]);
    assert_eq!(output.status.code(), Some(1));
    assert!(stderr(&output).contains("not valid JSON"));
}

// ---- D-11 / D-12: BOM file and all-invalid datasets (Phase 6 remediation) --------------

#[test]
fn a_file_with_a_byte_order_mark_runs_normally() {
    let body =
        json!({"venues": [{"id": "a", "name": "Alpha", "city": "Utrecht", "capacity": 150}]})
            .to_string();
    let path = temp_file("bom.json", format!("\u{feff}{body}").as_bytes());
    let report = run_file(&path).expect("BOM is accepted");
    assert!(report.contains("Alpha (a)"));
    let output = binary(&["--input", path.to_str().unwrap()]);
    assert!(output.status.success(), "{}", stderr(&output));
}

#[test]
fn a_dataset_with_only_invalid_records_is_a_data_error_that_still_shows_them() {
    let body = json!({"venues": [42, {"name": "No id", "capacity": 99}, null]}).to_string();
    let path = temp_file("all-invalid.json", body.as_bytes());

    let error = run_file(&path).unwrap_err();
    assert!(matches!(error, AppError::NoUsableVenues { invalid: 3, .. }));
    assert_eq!(error.exit_code(), 1);
    let message = error.to_string();
    assert!(message.contains("none of the 3 record(s)"), "{message}");
    let report = error.report().expect("the invalid-record report is kept");
    assert!(report.contains("INVALID RECORDS (3)"));
    assert!(report.contains("Raw data:       42"));
    assert!(report.contains("0 eligible, 0 need confirmation, 0 rejected, 3 invalid"));

    let output = binary(&["--input", path.to_str().unwrap()]);
    assert_eq!(output.status.code(), Some(1));
    assert!(
        stdout(&output).contains("INVALID RECORDS (3)"),
        "report goes to stdout"
    );
    assert!(stderr(&output).starts_with("error: "));
    assert!(stderr(&output).contains("none of the 3 record(s)"));
}

#[test]
fn a_mixed_dataset_still_succeeds_and_reports_its_invalid_records() {
    let body = json!({"venues": [
        {"id": "a", "name": "Alpha", "city": "Utrecht", "capacity": 150},
        42
    ]})
    .to_string();
    let path = temp_file("mixed-valid-invalid.json", body.as_bytes());
    let output = binary(&["--input", path.to_str().unwrap()]);
    assert!(output.status.success(), "{}", stderr(&output));
    let report = stdout(&output);
    assert!(report.contains("INVALID RECORDS (1)"));
    assert!(report.contains("Alpha (a)"));
}
