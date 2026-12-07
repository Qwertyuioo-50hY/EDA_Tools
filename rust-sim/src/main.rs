use anyhow::{bail, Context, Result};
use rust_sim::config::SimConfig;
use rust_sim::lceda::LcedaClient;
use rust_sim::netlist::{filter_source_layer, generate_spice_netlist};
use rust_sim::runner::{evaluate_checks, parse_metrics, run_ngspice_batch};
use std::env;
use std::fs;
use std::path::Path;

fn main() -> Result<()> {
    let args: Vec<String> = env::args().collect();
    if args.len() < 3 {
        eprintln!("用法:");
        eprintln!("  rust-sim run <example_dir> [workspace_root]");
        eprintln!("  rust-sim filter <circuit.json> <source.json>");
        eprintln!("  rust-sim eda doctor");
        eprintln!("  rust-sim eda sessions");
        eprintln!("  rust-sim eda env");
        eprintln!("  rust-sim eda lookup <C编号1> [C编号2 ...]");
        std::process::exit(1);
    }

    match args[1].as_str() {
        "run" => {
            let example_dir = Path::new(&args[2]);
            let workspace_root = if args.len() >= 4 {
                Path::new(&args[3]).to_path_buf()
            } else {
                example_dir
                    .canonicalize()?
                    .parent()
                    .and_then(|p| p.parent())
                    .map(|p| p.to_path_buf())
                    .unwrap_or_else(|| Path::new(".").to_path_buf())
            };

            let source_path = example_dir.join("schematic/out/source.json");
            let circuit_path = example_dir.join("schematic/out/circuit.json");
            let input_path = if source_path.exists() {
                source_path
            } else {
                circuit_path
            };

            let raw_json = fs::read_to_string(&input_path)
                .with_context(|| format!("读取 {:?} 失败", input_path))?;
            let val: serde_json::Value = serde_json::from_str(&raw_json)?;
            let source_items = filter_source_layer(&val)?;

            let cfg_path = example_dir.join("sim/sim.config.json");
            let cfg_raw = fs::read_to_string(&cfg_path)
                .with_context(|| format!("读取 {:?} 失败", cfg_path))?;
            let cfg: SimConfig = serde_json::from_str(&cfg_raw)?;

            let cir = generate_spice_netlist(&source_items, &cfg, &workspace_root)?;
            let out_dir = example_dir.join("sim/out");
            fs::create_dir_all(&out_dir)?;
            let cir_path = out_dir.join("netlist.cir");
            fs::write(&cir_path, &cir)?;

            let sim_out = run_ngspice_batch(&cir_path, &workspace_root)?;
            fs::write(out_dir.join("ngspice.log"), &sim_out.stdout)?;
            if !sim_out.stderr.is_empty() {
                fs::write(out_dir.join("ngspice.err.log"), &sim_out.stderr)?;
            }
            if !sim_out.success {
                eprintln!("{}", sim_out.stderr);
                bail!("Ngspice 执行失败，请查看 {:?}", out_dir.join("ngspice.log"));
            }

            let metrics = parse_metrics(&sim_out.stdout);
            let report = evaluate_checks(&cfg.circuit_name, metrics, &cfg.checks);
            let report_json = serde_json::to_string_pretty(&report)?;
            fs::write(out_dir.join("report.json"), &report_json)?;
            println!("{}", report_json);

            if !report.overall_pass {
                std::process::exit(2);
            }
        }
        "filter" => {
            if args.len() < 4 {
                bail!("用法: rust-sim filter <in.json> <out.json>");
            }
            let raw = fs::read_to_string(&args[2])?;
            let val: serde_json::Value = serde_json::from_str(&raw)?;
            let filtered = filter_source_layer(&val)?;
            fs::write(&args[3], serde_json::to_string_pretty(&filtered)?)?;
            println!("已提取 {} 条 source_* 元素", filtered.len());
        }
        "eda" => {
            let client = LcedaClient::new();
            match args[2].as_str() {
                "doctor" => {
                    let info = client.doctor()?;
                    println!("{}", serde_json::to_string_pretty(&info)?);
                }
                "sessions" => {
                    let list = client.list_sessions()?;
                    println!("{}", serde_json::to_string_pretty(&list)?);
                }
                "env" => {
                    let sid = client.active_session_id()?;
                    let info = client.env_info(&sid)?;
                    println!("{}", serde_json::to_string_pretty(&info)?);
                }
                "lookup" => {
                    if args.len() < 4 {
                        bail!("用法: rust-sim eda lookup <C编号1> [C编号2 ...]");
                    }
                    let sid = client.active_session_id()?;
                    let ids = &args[3..];
                    let res = client.lookup_lcsc_ids(&sid, ids)?;
                    println!("{}", serde_json::to_string_pretty(&res)?);
                }
                other => bail!("未知 eda 子命令: {}", other),
            }
        }
        other => bail!("未知子命令: {}", other),
    }

    Ok(())
}
