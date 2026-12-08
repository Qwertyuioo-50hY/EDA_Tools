use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::env;
use std::fs;
use std::path::Path;

#[derive(Debug, Deserialize)]
struct BoardJson {
    tracks: Vec<BoardTrack>,
    vias: Vec<BoardVia>,
    pours: Vec<BoardPour>,
}

#[derive(Debug, Deserialize)]
struct BoardTrack {
    net: String,
    layer: i32,
    x1: f64,
    y1: f64,
    x2: f64,
    y2: f64,
    width: f64,
}

#[derive(Debug, Deserialize)]
struct BoardVia {
    net: String,
}

#[derive(Debug, Deserialize)]
struct BoardPour {
    net: String,
    layer: i32,
}

#[derive(Debug, Serialize)]
struct NetSiMetrics {
    net: String,
    total_length_mil: f64,
    min_width_mil: f64,
    via_count: usize,
    est_impedance_ohm: f64,
    ipc2152_max_current_a: f64,
    dc_resistance_mohm: f64,
    ir_drop_at_20ma_mv: f64,
}

#[derive(Debug, Serialize)]
struct CrosstalkWarning {
    net_a: String,
    net_b: String,
    layer: i32,
    spacing_mil: f64,
    parallel_len_mil: f64,
    rule_3w_threshold_mil: f64,
}

#[derive(Debug, Serialize)]
struct SiReport {
    stackup: String,
    agnd_reference_plane: bool,
    total_nets_routed: usize,
    crosstalk_warnings_count: usize,
    overall_pass: bool,
    net_metrics: Vec<NetSiMetrics>,
    crosstalk_warnings: Vec<CrosstalkWarning>,
}

/// 嘉立创标准 2 层 1.6mm FR-4 (er=4.5, H=63mil, T=1.38mil) 微带线单端阻抗估算
fn microstrip_z0_ohm(width_mil: f64) -> f64 {
    let er = 4.5_f64;
    let h = 63.0_f64;
    let w = width_mil.max(3.0);
    let u = w / h;
    let er_eff = (er + 1.0) / 2.0 + (er - 1.0) / 2.0 * (1.0 + 12.0 / u).powf(-0.5);
    let z0 = if u <= 1.0 {
        (60.0 / er_eff.sqrt()) * (8.0 / u + 0.25 * u).ln()
    } else {
        (120.0 * std::f64::consts::PI)
            / (er_eff.sqrt() * (u + 1.393 + 0.667 * (u + 1.444).ln()))
    };
    (z0 * 10.0).round() / 10.0
}

/// IPC-2152 外层 1oz 铜箔 ΔT=10°C 载流近似估算 (I = 0.048 * dT^0.44 * A^0.725)
fn ipc2152_current_a(width_mil: f64) -> f64 {
    let area_sq_mil = width_mil * 1.378; // 1oz = 1.378 mil
    let i = 0.048 * (10.0_f64).powf(0.44) * area_sq_mil.powf(0.725);
    (i * 100.0).round() / 100.0
}

/// 1oz 铜箔直流电阻 (mΩ): R = rho * L / A (rho_Cu = 1.72e-8 Ω·m)
fn dc_resistance_mohm(len_mil: f64, width_mil: f64) -> f64 {
    let len_m = len_mil * 0.0000254;
    let w_m = width_mil.max(1.0) * 0.0000254;
    let t_m = 0.000035; // 1oz = 35 um
    let r_ohm = 1.72e-8 * len_m / (w_m * t_m);
    (r_ohm * 1000.0 * 100.0).round() / 100.0
}

/// 检查两条同层线段是否构成 3W 平行串扰风险
fn check_parallel_pair(a: &BoardTrack, b: &BoardTrack) -> Option<CrosstalkWarning> {
    if a.layer != b.layer || a.net == b.net || a.net.is_empty() || b.net.is_empty() {
        return None;
    }
    let ax = a.x2 - a.x1;
    let ay = a.y2 - a.y1;
    let alen = (ax * ax + ay * ay).sqrt();
    let bx = b.x2 - b.x1;
    let by = b.y2 - b.y1;
    let blen = (bx * bx + by * by).sqrt();
    if alen < 50.0 || blen < 50.0 {
        return None;
    }
    let ux = ax / alen;
    let uy = ay / alen;
    let vx = bx / blen;
    let vy = by / blen;
    // 平行判定：|cos(theta)| > 0.999
    if (ux * vx + uy * vy).abs() < 0.999 {
        return None;
    }
    // 投影到 a 方向，计算重叠平行长度
    let p1 = (b.x1 - a.x1) * ux + (b.y1 - a.y1) * uy;
    let p2 = (b.x2 - a.x1) * ux + (b.y2 - a.y1) * uy;
    let lo = p1.min(p2).max(0.0);
    let hi = p1.max(p2).min(alen);
    let overlap = hi - lo;
    if overlap < 80.0 {
        return None;
    }
    // 中心距 - 半宽和 = 净间距
    let perp = ((b.x1 - a.x1) * (-uy) + (b.y1 - a.y1) * ux).abs();
    let edge_spacing = (perp - (a.width + b.width) / 2.0).max(0.0);
    let threshold_3w = 3.0 * a.width.max(b.width);
    if edge_spacing < threshold_3w {
        return Some(CrosstalkWarning {
            net_a: a.net.clone(),
            net_b: b.net.clone(),
            layer: a.layer,
            spacing_mil: (edge_spacing * 10.0).round() / 10.0,
            parallel_len_mil: (overlap * 10.0).round() / 10.0,
            rule_3w_threshold_mil: threshold_3w,
        });
    }
    None
}

fn main() -> Result<()> {
    let args: Vec<String> = env::args().collect();
    if args.len() < 3 || args[1] != "analyze" {
        eprintln!("用法: rust-si analyze <example_dir>");
        std::process::exit(1);
    }

    let example_dir = Path::new(&args[2]);
    let board: BoardJson = serde_json::from_str(
        &fs::read_to_string(example_dir.join("pcb/out/board.json"))
            .context("读取 pcb/out/board.json 失败")?,
    )?;

    let mut len_by_net: HashMap<&str, f64> = HashMap::new();
    let mut min_w_by_net: HashMap<&str, f64> = HashMap::new();
    for t in &board.tracks {
        if t.net.is_empty() {
            continue;
        }
        let l = ((t.x2 - t.x1).powi(2) + (t.y2 - t.y1).powi(2)).sqrt();
        *len_by_net.entry(t.net.as_str()).or_insert(0.0) += l;
        min_w_by_net
            .entry(t.net.as_str())
            .and_modify(|w| *w = w.min(t.width))
            .or_insert(t.width);
    }

    let mut vias_by_net: HashMap<&str, usize> = HashMap::new();
    for v in &board.vias {
        *vias_by_net.entry(v.net.as_str()).or_insert(0) += 1;
    }

    let mut net_metrics = Vec::new();
    let mut sorted_nets: Vec<&str> = len_by_net.keys().copied().collect();
    sorted_nets.sort();
    for net in sorted_nets {
        let len = len_by_net[net];
        let min_w = min_w_by_net[net];
        let r_mohm = dc_resistance_mohm(len, min_w);
        let ir_mv = (r_mohm * 0.02 * 100.0).round() / 100.0; // 20mA
        net_metrics.push(NetSiMetrics {
            net: net.to_string(),
            total_length_mil: (len * 10.0).round() / 10.0,
            min_width_mil: min_w,
            via_count: vias_by_net.get(net).copied().unwrap_or(0),
            est_impedance_ohm: microstrip_z0_ohm(min_w),
            ipc2152_max_current_a: ipc2152_current_a(min_w),
            dc_resistance_mohm: r_mohm,
            ir_drop_at_20ma_mv: ir_mv,
        });
    }

    let mut crosstalk_warnings = Vec::new();
    for i in 0..board.tracks.len() {
        for j in (i + 1)..board.tracks.len() {
            if let Some(w) = check_parallel_pair(&board.tracks[i], &board.tracks[j]) {
                crosstalk_warnings.push(w);
            }
        }
    }

    let agnd_reference_plane = board
        .pours
        .iter()
        .any(|p| p.net.eq_ignore_ascii_case("AGND") && p.layer == 2);

    let report = SiReport {
        stackup: "JLC 2-Layer 1.6mm FR-4 (er=4.5, 1oz Cu)".to_string(),
        agnd_reference_plane,
        total_nets_routed: net_metrics.len(),
        crosstalk_warnings_count: crosstalk_warnings.len(),
        overall_pass: agnd_reference_plane && crosstalk_warnings.is_empty(),
        net_metrics,
        crosstalk_warnings,
    };

    let out_path = example_dir.join("pcb/out/si.report.json");
    let json_str = serde_json::to_string_pretty(&report)?;
    fs::write(&out_path, &json_str)?;
    println!("{}", json_str);
    Ok(())
}
