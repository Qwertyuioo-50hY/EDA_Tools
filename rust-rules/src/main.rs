mod check;
mod schema;

use anyhow::{bail, Context, Result};
use check::run_custom_checks;
use schema::{BoardJson, RulesFile};
use serde::Serialize;
use std::env;
use std::fs;
use std::path::Path;

#[derive(Debug, Serialize)]
struct CompiledNativeRules {
    board_name: String,
    native: schema::NativeRules,
    router: schema::RouterRules,
}

fn main() -> Result<()> {
    let args: Vec<String> = env::args().collect();
    if args.len() < 3 {
        eprintln!("用法:");
        eprintln!("  rust-rules compile <example_dir>");
        eprintln!("  rust-rules check   <example_dir>");
        std::process::exit(1);
    }

    let example_dir = Path::new(&args[2]);
    let rules_path = example_dir.join("rules/rules.yaml");
    let rules_raw = fs::read_to_string(&rules_path)
        .with_context(|| format!("读取 {:?} 失败", rules_path))?;
    let rules: RulesFile = serde_yaml::from_str(&rules_raw)
        .with_context(|| format!("解析 {:?} 失败", rules_path))?;

    let out_dir = example_dir.join("rules/out");
    fs::create_dir_all(&out_dir)?;

    match args[1].as_str() {
        "compile" => {
            let compiled = CompiledNativeRules {
                board_name: rules.board_name,
                native: rules.native,
                router: rules.router,
            };
            let out_path = out_dir.join("rules.native.json");
            let json_str = serde_json::to_string_pretty(&compiled)?;
            fs::write(&out_path, &json_str)?;
            println!("{}", json_str);
        }
        "check" => {
            let board_path = example_dir.join("pcb/out/board.json");
            let board_raw = fs::read_to_string(&board_path)
                .with_context(|| format!("读取 {:?} 失败，请先运行 rust-lceda export", board_path))?;
            let board: BoardJson = serde_json::from_str(&board_raw)?;
            let report = run_custom_checks(&board, &rules);
            let report_str = serde_json::to_string_pretty(&report)?;
            fs::write(out_dir.join("drc.report.json"), &report_str)?;
            println!("{}", report_str);
            if !report.passed {
                std::process::exit(2);
            }
        }
        other => bail!("未知子命令: {}", other),
    }
    Ok(())
}
