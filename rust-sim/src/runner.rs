use crate::config::CheckSpec;
use anyhow::{Context, Result};
use serde::Serialize;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command;

pub fn resolve_ngspice_bin(workspace_root: &Path) -> PathBuf {
    if let Ok(p) = std::env::var("NGSPICE_BIN") {
        if !p.trim().is_empty() {
            return PathBuf::from(p);
        }
    }
    let candidates = [
        workspace_root.join("ngspice/bin/ngspice_con.exe"),
        workspace_root.join("ngspice/Spice64/bin/ngspice_con.exe"),
        PathBuf::from("E:/EDA_Tools/ngspice/bin/ngspice_con.exe"),
    ];
    for p in candidates {
        if p.exists() {
            return p;
        }
    }
    PathBuf::from("ngspice_con")
}

#[derive(Debug)]
pub struct SimOutput {
    pub success: bool,
    pub stdout: String,
    pub stderr: String,
}

pub fn run_ngspice_batch(cir_path: &Path, workspace_root: &Path) -> Result<SimOutput> {
    let bin = resolve_ngspice_bin(workspace_root);
    let output = Command::new(&bin)
        .arg("-b")
        .arg(cir_path)
        .output()
        .with_context(|| format!("无法启动 Ngspice ({:?})", bin))?;

    Ok(SimOutput {
        success: output.status.success(),
        stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
    })
}

pub fn parse_metrics(stdout: &str) -> HashMap<String, f64> {
    let mut map = HashMap::new();
    for line in stdout.lines() {
        let trimmed = line.trim().trim_matches('"');
        if let Some(rest) = trimmed.strip_prefix("METRIC ") {
            if let Some((k, v)) = rest.split_once('=') {
                if let Ok(val) = v.trim().parse::<f64>() {
                    map.insert(k.trim().to_string(), val);
                }
            }
        }
    }
    map
}

#[derive(Debug, Serialize)]
pub struct CheckItem {
    pub name: String,
    pub passed: bool,
    pub actual: Option<f64>,
    pub expected: String,
}

#[derive(Debug, Serialize)]
pub struct SimReport {
    pub circuit_name: String,
    pub overall_pass: bool,
    pub metrics: HashMap<String, f64>,
    pub checks: Vec<CheckItem>,
}

pub fn evaluate_checks(
    circuit_name: &str,
    metrics: HashMap<String, f64>,
    spec: &CheckSpec,
) -> SimReport {
    let mut checks = Vec::new();

    let dc = metrics.get("dc_vout_v").copied();
    checks.push(CheckItem {
        name: "dc_offset".to_string(),
        passed: dc.map(|v| v.abs() <= spec.dc_offset_max_v).unwrap_or(false),
        actual: dc,
        expected: format!("|v| <= {}", spec.dc_offset_max_v),
    });

    let ac = metrics.get("ac_gain_1k_db").copied();
    checks.push(CheckItem {
        name: "ac_gain_1k_db".to_string(),
        passed: ac
            .map(|v| v >= spec.ac_gain_1k_db_min && v <= spec.ac_gain_1k_db_max)
            .unwrap_or(false),
        actual: ac,
        expected: format!("[{}, {}] dB", spec.ac_gain_1k_db_min, spec.ac_gain_1k_db_max),
    });

    let peak = metrics.get("tran_vout_peak_v").copied();
    checks.push(CheckItem {
        name: "tran_no_clipping".to_string(),
        passed: peak.map(|v| v <= spec.tran_vout_peak_max_v).unwrap_or(false),
        actual: peak,
        expected: format!("<= {} V", spec.tran_vout_peak_max_v),
    });

    let pp = metrics.get("tran_vout_pp_v").copied();
    checks.push(CheckItem {
        name: "tran_vout_pp".to_string(),
        passed: pp
            .map(|v| v >= spec.tran_vout_pp_min_v && v <= spec.tran_vout_pp_max_v)
            .unwrap_or(false),
        actual: pp,
        expected: format!("[{}, {}] Vpp", spec.tran_vout_pp_min_v, spec.tran_vout_pp_max_v),
    });

    let overall_pass = checks.iter().all(|c| c.passed);
    SimReport {
        circuit_name: circuit_name.to_string(),
        overall_pass,
        metrics,
        checks,
    }
}
