use anyhow::{Context, Result};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::Command;

/// 从 Circuit JSON 扁平数组中一键过滤出 `source_*` 逻辑层对象
pub fn filter_source_layer(circuit_json: &Value) -> Result<Vec<Value>> {
    let arr = circuit_json
        .as_array()
        .context("Circuit JSON 根节点必须是数组")?;
    let filtered = arr
        .iter()
        .filter(|item| {
            item.get("type")
                .and_then(|t| t.as_str())
                .map(|t| t.starts_with("source_"))
                .unwrap_or(false)
        })
        .cloned()
        .collect();
    Ok(filtered)
}

/// 定位本地 ngspice 可执行文件：
/// 1. 环境变量 NGSPICE_BIN
/// 2. ../ngspice/bin/ngspice_con.exe 或 ../ngspice/Spice64/bin/ngspice_con.exe
/// 3. 系统 PATH 中的 ngspice_con / ngspice
pub fn resolve_ngspice_bin() -> PathBuf {
    if let Ok(p) = std::env::var("NGSPICE_BIN") {
        if !p.trim().is_empty() {
            return PathBuf::from(p);
        }
    }
    let candidates = [
        "ngspice/bin/ngspice_con.exe",
        "ngspice/Spice64/bin/ngspice_con.exe",
        "../ngspice/bin/ngspice_con.exe",
        "../ngspice/Spice64/bin/ngspice_con.exe",
    ];
    for c in candidates {
        let p = PathBuf::from(c);
        if p.exists() {
            return p;
        }
    }
    PathBuf::from("ngspice_con")
}

#[derive(Debug)]
pub struct SimResult {
    pub success: bool,
    pub stdout: String,
    pub stderr: String,
}

/// 以 batch 模式 (-b) 调用 Ngspice 运行指定 .cir 网表
pub fn run_ngspice_batch(cir_path: &Path) -> Result<SimResult> {
    let bin = resolve_ngspice_bin();
    let output = Command::new(&bin)
        .arg("-b")
        .arg(cir_path)
        .output()
        .with_context(|| format!("无法启动 Ngspice ({:?})，请检查 NGSPICE_BIN 或安装路径", bin))?;

    Ok(SimResult {
        success: output.status.success(),
        stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
    })
}
