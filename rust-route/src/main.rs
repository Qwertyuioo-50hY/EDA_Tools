use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::env;
use std::fs;
use std::path::Path;

#[derive(Debug, Deserialize)]
struct BoardJson {
    components: Vec<BoardComponent>,
}

#[derive(Debug, Deserialize)]
struct BoardComponent {
    designator: String,
    layer: i32,
    bbox: Option<BBox>,
    pads: Vec<BoardPad>,
}

#[derive(Debug, Deserialize, Serialize, Clone, Copy)]
struct BBox {
    min_x: f64,
    min_y: f64,
    max_x: f64,
    max_y: f64,
}

#[derive(Debug, Deserialize)]
struct BoardPad {
    net: String,
    x: f64,
    y: f64,
}

#[derive(Debug, Deserialize)]
struct RulesFile {
    native: NativeRules,
    #[serde(default)]
    router: RouterRules,
    #[serde(default)]
    custom: CustomRules,
}

#[derive(Debug, Deserialize)]
struct NativeRules {
    default_track_width_mil: f64,
    #[serde(default)]
    net_classes: Vec<NetClassRule>,
}

#[derive(Debug, Deserialize)]
struct NetClassRule {
    nets: Vec<String>,
    track_width_mil: f64,
}

#[derive(Debug, Default, Deserialize, Serialize, Clone)]
struct RouterRules {
    #[serde(default)]
    layers: Vec<i32>,
    #[serde(default)]
    pour_net: Option<String>,
    #[serde(default)]
    pour_layer: Option<i32>,
}

#[derive(Debug, Default, Deserialize)]
struct CustomRules {
    #[serde(default)]
    decoupling_checks: Vec<DecouplingRule>,
}

#[derive(Debug, Deserialize)]
struct DecouplingRule {
    cap: String,
    target_ic: String,
    net: String,
}

#[derive(Debug, Serialize)]
struct PreRouteSegment {
    net: String,
    layer: i32,
    x1: f64,
    y1: f64,
    x2: f64,
    y2: f64,
    width: f64,
    reason: String,
}

#[derive(Debug, Serialize)]
struct RoutePlan {
    engine: String,
    freerouting_detected: bool,
    router: RouterRules,
    preroutes: Vec<PreRouteSegment>,
    keepout_zones: Vec<(String, i32, BBox)>,
}

fn net_width(net: &str, rules: &RulesFile) -> f64 {
    for nc in &rules.native.net_classes {
        if nc.nets.iter().any(|n| n == net) {
            return nc.track_width_mil;
        }
    }
    rules.native.default_track_width_mil
}

fn seg_hits_bbox(x1: f64, y1: f64, x2: f64, y2: f64, b: BBox) -> bool {
    let min_x = x1.min(x2);
    let max_x = x1.max(x2);
    let min_y = y1.min(y2);
    let max_y = y1.max(y2);
    max_x >= b.min_x && min_x <= b.max_x && max_y >= b.min_y && min_y <= b.max_y
}

fn l_path_clear(
    p1: (f64, f64),
    mid: (f64, f64),
    p2: (f64, f64),
    net: &str,
    components: &[BoardComponent],
) -> bool {
    for c in components {
        if c.layer != 1 {
            continue;
        }
        // 避开所有非本网络焊盘（含同器件邻脚）
        for pad in &c.pads {
            if pad.net == net {
                continue;
            }
            let pb = BBox {
                min_x: pad.x - 32.0,
                min_y: pad.y - 32.0,
                max_x: pad.x + 32.0,
                max_y: pad.y + 32.0,
            };
            if seg_hits_bbox(p1.0, p1.1, mid.0, mid.1, pb)
                || seg_hits_bbox(mid.0, mid.1, p2.0, p2.1, pb)
            {
                return false;
            }
        }
        if c.pads.iter().any(|p| p.net == net) {
            continue;
        }
        if let Some(b) = c.bbox {
            if seg_hits_bbox(p1.0, p1.1, mid.0, mid.1, b)
                || seg_hits_bbox(mid.0, mid.1, p2.0, p2.1, b)
            {
                return false;
            }
        }
    }
    true
}

fn main() -> Result<()> {
    let args: Vec<String> = env::args().collect();
    if args.len() < 3 || args[1] != "plan" {
        eprintln!("用法: rust-route plan <example_dir>");
        std::process::exit(1);
    }

    let example_dir = Path::new(&args[2]);
    let board: BoardJson = serde_json::from_str(
        &fs::read_to_string(example_dir.join("pcb/out/board.json"))
            .context("读取 pcb/out/board.json 失败")?,
    )?;
    let rules: RulesFile = serde_yaml::from_str(
        &fs::read_to_string(example_dir.join("rules/rules.yaml"))
            .context("读取 rules/rules.yaml 失败")?,
    )?;

    let mut preroutes = Vec::new();

    // 1. 特殊线预布：为去耦电容到主芯片电源脚尝试两种 L 形路径，仅输出无碰撞的安全 20 mil 预布线
    for dc in &rules.custom.decoupling_checks {
        let cap = board.components.iter().find(|c| c.designator == dc.cap);
        let ic = board.components.iter().find(|c| c.designator == dc.target_ic);
        if let (Some(cc), Some(ic_c)) = (cap, ic) {
            let cp = cc.pads.iter().find(|p| p.net == dc.net);
            let ip = ic_c.pads.iter().find(|p| p.net == dc.net);
            if let (Some(p1), Some(p2)) = (cp, ip) {
                let w = net_width(&dc.net, &rules);
                let cands = [(p2.x, p1.y), (p1.x, p2.y)];
                if let Some(&(mid_x, mid_y)) = cands.iter().find(|&&(mx, my)| {
                    l_path_clear((p1.x, p1.y), (mx, my), (p2.x, p2.y), &dc.net, &board.components)
                }) {
                    if (p1.x - mid_x).abs() > 0.5 || (p1.y - mid_y).abs() > 0.5 {
                        preroutes.push(PreRouteSegment {
                            net: dc.net.clone(),
                            layer: 1,
                            x1: p1.x,
                            y1: p1.y,
                            x2: mid_x,
                            y2: mid_y,
                            width: w,
                            reason: format!("decoupling_preroute {}->{}", dc.cap, dc.target_ic),
                        });
                    }
                    if (mid_x - p2.x).abs() > 0.5 || (mid_y - p2.y).abs() > 0.5 {
                        preroutes.push(PreRouteSegment {
                            net: dc.net.clone(),
                            layer: 1,
                            x1: mid_x,
                            y1: mid_y,
                            x2: p2.x,
                            y2: p2.y,
                            width: w,
                            reason: format!("decoupling_preroute {}->{}", dc.cap, dc.target_ic),
                        });
                    }
                }
            }
        }
    }

    // 2. 导出所有器件外形包络作为禁布区参考（防止顶层无关走线穿肚）
    let mut keepout_zones = Vec::new();
    for c in &board.components {
        if let Some(b) = c.bbox {
            keepout_zones.push((c.designator.clone(), c.layer, b));
        }
    }

    let freerouting_detected = env::var("FREEROUTING_JAR")
        .map(|p| Path::new(&p).exists())
        .unwrap_or(false);

    let plan = RoutePlan {
        engine: if freerouting_detected {
            "freerouting_dsn_ses".to_string()
        } else {
            "lceda_autoroute_with_preroute".to_string()
        },
        freerouting_detected,
        router: rules.router,
        preroutes,
        keepout_zones,
    };

    let out_path = example_dir.join("pcb/out/route_plan.json");
    let json_str = serde_json::to_string_pretty(&plan)?;
    fs::write(&out_path, &json_str)?;
    println!("{}", json_str);
    Ok(())
}
