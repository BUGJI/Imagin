//! Offline evaluation CLI for the semantic search acceptance dataset.
//!
//! Usage:
//!   semantic-eval validate --dataset tests/semantic-eval [--verify-files]
//!   semantic-eval score --dataset tests/semantic-eval --predictions run.json [--predictions other.json]
//!   semantic-eval calibrate --dataset tests/semantic-eval --predictions run.json
//!
//! The CLI only depends on `imagin_lib::embedding::eval`; it does not start
//! Tauri, load secrets or send network requests.

use std::path::PathBuf;
use std::process::ExitCode;
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{bail, Context};
use imagin_lib::embedding::eval::{
    build_verification_artifact, calibrate_threshold, check_gates, evaluate_run, render_markdown,
    CalibrationReport, Dataset, PredictionFile, RegressionGates, RunReport,
};

struct Args {
    command: String,
    flags: Vec<(String, String)>,
}

fn parse_args() -> anyhow::Result<Args> {
    let mut iter = std::env::args().skip(1);
    let Some(command) = iter.next() else {
        bail!("missing command: validate | score | calibrate");
    };
    let mut flags = Vec::new();
    while let Some(arg) = iter.next() {
        if !arg.starts_with("--") {
            bail!("unexpected positional argument '{arg}'");
        }
        let name = arg.trim_start_matches("--").to_string();
        let value = match iter.next() {
            Some(value) if !value.starts_with("--") => value,
            _ => "true".to_string(),
        };
        flags.push((name, value));
    }
    Ok(Args { command, flags })
}

fn flag_values<'a>(args: &'a Args, name: &str) -> Vec<&'a str> {
    args.flags
        .iter()
        .filter(|(key, _)| key == name)
        .map(|(_, value)| value.as_str())
        .collect()
}

fn flag(args: &Args, name: &str) -> Option<String> {
    flag_values(args, name)
        .into_iter()
        .last()
        .map(str::to_string)
}

fn required_flag(args: &Args, name: &str) -> anyhow::Result<String> {
    flag(args, name).ok_or_else(|| anyhow::anyhow!("missing required --{name}"))
}

fn parse_number<T: std::str::FromStr>(value: &str, name: &str) -> anyhow::Result<T> {
    value
        .parse::<T>()
        .map_err(|_| anyhow::anyhow!("invalid value for --{name}: '{value}'"))
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn load_predictions(path: &str) -> anyhow::Result<PredictionFile> {
    let text = std::fs::read_to_string(path).with_context(|| format!("read predictions {path}"))?;
    serde_json::from_str(&text).with_context(|| format!("parse predictions {path}"))
}

fn gates_from(args: &Args) -> anyhow::Result<RegressionGates> {
    Ok(RegressionGates {
        min_recall_at_10: flag(args, "min-recall")
            .map(|v| parse_number(&v, "min-recall"))
            .transpose()?,
        min_ndcg_at_10: flag(args, "min-ndcg")
            .map(|v| parse_number(&v, "min-ndcg"))
            .transpose()?,
        max_no_match_fp_rate: flag(args, "max-no-match-fpr")
            .map(|v| parse_number(&v, "max-no-match-fpr"))
            .transpose()?,
        max_latency_p95_ms: flag(args, "max-latency-p95-ms")
            .map(|v| parse_number(&v, "max-latency-p95-ms"))
            .transpose()?,
    })
}

fn run_validate(args: &Args) -> anyhow::Result<()> {
    let dataset_path = required_flag(args, "dataset")?;
    let verify_files = args.flags.iter().any(|(name, _)| name == "verify-files");
    let dataset = Dataset::load(&PathBuf::from(&dataset_path))?;
    let stats = dataset.validate(verify_files)?;
    println!("{}", serde_json::to_string_pretty(&stats)?);
    println!(
        "dataset valid: {} images, {} queries ({}, {})",
        stats.images,
        stats.queries,
        dataset.manifest.name,
        dataset.version()
    );
    Ok(())
}

fn run_score(args: &Args) -> anyhow::Result<ExitCode> {
    let dataset_path = required_flag(args, "dataset")?;
    let dataset = Dataset::load(&PathBuf::from(&dataset_path))?;
    let stats = dataset.validate(false)?;
    let prediction_paths = flag_values(args, "predictions");
    if prediction_paths.is_empty() {
        bail!("score requires at least one --predictions <file>");
    }
    let threshold: Option<f32> = flag(args, "threshold")
        .map(|v| parse_number(&v, "threshold"))
        .transpose()?;
    let gates = gates_from(args)?;
    let mut reports: Vec<RunReport> = Vec::new();
    let mut calibrations: Vec<CalibrationReport> = Vec::new();
    let mut failures: Vec<String> = Vec::new();
    for path in &prediction_paths {
        let predictions = load_predictions(path)?;
        if predictions.schema_version != 1 {
            bail!("unsupported predictions schemaVersion in {path}");
        }
        let report = evaluate_run(&dataset, &predictions, threshold);
        let calibration = calibrate_threshold(&dataset, &predictions);
        let run_failures = check_gates(&report, &gates);
        for failure in &run_failures {
            failures.push(format!("[{}] {failure}", report.run.id));
        }
        if let Some(output) = flag(args, "verification-out") {
            let verified_at = flag(args, "verified-at")
                .map(|v| parse_number::<i64>(&v, "verified-at"))
                .transpose()?
                .unwrap_or_else(now_ms);
            if reports.is_empty() {
                let artifact =
                    build_verification_artifact(&dataset, &report, &calibration, verified_at);
                std::fs::write(&output, serde_json::to_string_pretty(&artifact)? + "\n")
                    .with_context(|| format!("write verification artifact {output}"))?;
            }
        }
        reports.push(report);
        calibrations.push(calibration);
    }

    let markdown = render_markdown(&dataset, &stats, &reports, &calibrations);
    if let Some(output) = flag(args, "markdown") {
        std::fs::write(&output, &markdown).with_context(|| format!("write {output}"))?;
    } else {
        print!("{markdown}");
    }
    if let Some(output) = flag(args, "output") {
        std::fs::write(
            &output,
            serde_json::to_string_pretty(&serde_json::json!({
                "dataset": {
                    "name": dataset.manifest.name,
                    "version": dataset.version(),
                    "stats": stats,
                },
                "reports": reports,
                "calibrations": calibrations,
                "failures": failures,
            }))? + "\n",
        )
        .with_context(|| format!("write report {output}"))?;
    }
    if let Some(output) = flag(args, "calibration-output") {
        std::fs::write(&output, serde_json::to_string_pretty(&calibrations)? + "\n")
            .with_context(|| format!("write calibration {output}"))?;
    }
    if !failures.is_empty() {
        for failure in &failures {
            eprintln!("regression gate failed: {failure}");
        }
        return Ok(ExitCode::from(2));
    }
    Ok(ExitCode::SUCCESS)
}

fn run_calibrate(args: &Args) -> anyhow::Result<()> {
    let dataset_path = required_flag(args, "dataset")?;
    let predictions_path = required_flag(args, "predictions")?;
    let dataset = Dataset::load(&PathBuf::from(&dataset_path))?;
    dataset.validate(false)?;
    let predictions = load_predictions(&predictions_path)?;
    let calibration = calibrate_threshold(&dataset, &predictions);
    if let Some(output) = flag(args, "output") {
        std::fs::write(&output, serde_json::to_string_pretty(&calibration)? + "\n")
            .with_context(|| format!("write {output}"))?;
    }
    println!("{}", serde_json::to_string_pretty(&calibration)?);
    Ok(())
}

fn main() -> ExitCode {
    let args = match parse_args() {
        Ok(args) => args,
        Err(error) => {
            eprintln!("error: {error:#}");
            return ExitCode::from(1);
        }
    };
    let result = match args.command.as_str() {
        "validate" => run_validate(&args).map(|_| ExitCode::SUCCESS),
        "score" => run_score(&args),
        "calibrate" => run_calibrate(&args).map(|_| ExitCode::SUCCESS),
        other => Err(anyhow::anyhow!("unknown command '{other}'")),
    };
    match result {
        Ok(code) => code,
        Err(error) => {
            eprintln!("error: {error:#}");
            ExitCode::from(1)
        }
    }
}
