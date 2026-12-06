use anyhow::{Context, Result};
use rust_sim::{filter_source_layer, run_ngspice_batch};
use std::env;
use std::fs;
use std::path::Path;

fn main() -> Result<()> {
    let args: Vec<String> = env::args().collect();
    if args.len() < 3 {
        eprintln!("用法:");
        eprintln!("  rust-sim filter <circuit.json> <source_only.json>");
        eprintln!("  rust-sim sim <netlist.cir>");
        std::process::exit(1);
    }

    match args[1].as_str() {
        "filter" => {
            if args.len() < 4 {
                anyhow::bail!("请提供输出路径: rust-sim filter <in.json> <out.json>");
            }
            let raw = fs::read_to_string(&args[2]).context("读取 Circuit JSON 失败")?;
            let val: serde_json::Value = serde_json::from_str(&raw)?;
            let source_only = filter_source_layer(&val)?;
            fs::write(&args[3], serde_json::to_string_pretty(&source_only)?)?;
            println!("已提取 {} 条 source_* 逻辑元素 -> {}", source_only.len(), args[3]);
        }
        "sim" => {
            let res = run_ngspice_batch(Path::new(&args[2]))?;
            println!("{}", res.stdout);
            if !res.stderr.is_empty() {
                eprintln!("{}", res.stderr);
            }
            if !res.success {
                anyhow::bail!("Ngspice 仿真返回非零退出码");
            }
        }
        other => anyhow::bail!("未知子命令: {}", other),
    }
    Ok(())
}
