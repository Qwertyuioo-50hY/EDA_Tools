use crate::schema::{BoardJson, RulesFile};
use serde::Serialize;
use std::collections::HashMap;

#[derive(Debug, Serialize)]
pub struct Violation {
    pub rule_id: String,
    pub severity: String, // "hard" | "soft"
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub location: Option<(f64, f64)>,
}

#[derive(Debug, Serialize)]
pub struct DrcReport {
    pub board_name: String,
    pub passed: bool,
    pub hard_violations: usize,
    pub soft_warnings: usize,
    pub score: f64,
    pub stats: BoardStats,
    pub violations: Vec<Violation>,
}

#[derive(Debug, Serialize)]
pub struct BoardStats {
    pub component_count: usize,
    pub track_count: usize,
    pub via_count: usize,
    pub pour_count: usize,
    pub total_track_length_mil: f64,
}

fn seg_intersects_bbox(x1: f64, y1: f64, x2: f64, y2: f64, min_x: f64, min_y: f64, max_x: f64, max_y: f64) -> bool {
    // Liang-Barsky 线段与矩形相交检测（内缩 2 mil 避免边界误报）
    let (bx0, by0, bx1, by1) = (min_x + 2.0, min_y + 2.0, max_x - 2.0, max_y - 2.0);
    if bx0 >= bx1 || by0 >= by1 {
        return false;
    }
    let dx = x2 - x1;
    let dy = y2 - y1;
    let p = [-dx, dx, -dy, dy];
    let q = [x1 - bx0, bx1 - x1, y1 - by0, by1 - y1];
    let mut u1 = 0.0f64;
    let mut u2 = 1.0f64;
    for i in 0..4 {
        if p[i].abs() < 1e-9 {
            if q[i] < 0.0 {
                return false;
            }
        } else {
            let t = q[i] / p[i];
            if p[i] < 0.0 {
                if t > u2 {
                    return false;
                }
                if t > u1 {
                    u1 = t;
                }
            } else {
                if t < u1 {
                    return false;
                }
                if t < u2 {
                    u2 = t;
                }
            }
        }
    }
    u1 <= u2
}

pub fn run_custom_checks(board: &BoardJson, rules: &RulesFile) -> DrcReport {
    let mut violations = Vec::new();
    let custom = &rules.custom;

    let mut total_len = 0.0f64;
    for t in &board.tracks {
        total_len += ((t.x2 - t.x1).powi(2) + (t.y2 - t.y1).powi(2)).sqrt();
    }

    // 1. [HARD] 器件外形框重叠检测
    for i in 0..board.components.len() {
        let Some(bi) = board.components[i].bbox else { continue };
        for j in (i + 1)..board.components.len() {
            if board.components[i].layer != board.components[j].layer {
                continue;
            }
            let Some(bj) = board.components[j].bbox else { continue };
            let overlap = bi.min_x < bj.max_x
                && bi.max_x > bj.min_x
                && bi.min_y < bj.max_y
                && bi.max_y > bj.min_y;
            if overlap {
                violations.push(Violation {
                    rule_id: "no_component_overlap".to_string(),
                    severity: "hard".to_string(),
                    message: format!(
                        "器件 {} 与 {} 封装包络重叠",
                        board.components[i].designator, board.components[j].designator
                    ),
                    location: Some((board.components[i].x, board.components[i].y)),
                });
            }
        }
    }

    // 2. [HARD] 走线角度检查（仅允许 0° / 45° / 90° / 135°）
    if custom.enforce_45_90_angles {
        for t in &board.tracks {
            let dx = t.x2 - t.x1;
            let dy = t.y2 - t.y1;
            let len = (dx * dx + dy * dy).sqrt();
            if len < 1.0 {
                continue;
            }
            let deg = dy.atan2(dx).to_degrees().rem_euclid(180.0);
            let nearest = (deg / 45.0).round() * 45.0;
            if (deg - nearest).abs() > 1.5 {
                violations.push(Violation {
                    rule_id: "angle_45_90".to_string(),
                    severity: "hard".to_string(),
                    message: format!(
                        "网络 {} 存在非 45°/90° 走线 ({:.1}°)",
                        t.net, deg
                    ),
                    location: Some(((t.x1 + t.x2) / 2.0, (t.y1 + t.y2) / 2.0)),
                });
            }
        }
    }

    // 3. [HARD] 走线禁止穿过非目标器件内部包络
    if custom.forbid_trace_under_component {
        for t in &board.tracks {
            for comp in &board.components {
                if comp.layer != t.layer {
                    continue;
                }
                // 如果走线属于该器件自身焊盘的网络，允许接入
                let belongs_to_comp = comp.pads.iter().any(|p| p.net == t.net);
                if belongs_to_comp {
                    continue;
                }
                if let Some(b) = comp.bbox {
                    if seg_intersects_bbox(t.x1, t.y1, t.x2, t.y2, b.min_x, b.min_y, b.max_x, b.max_y) {
                        violations.push(Violation {
                            rule_id: "no_trace_under_component".to_string(),
                            severity: "hard".to_string(),
                            message: format!(
                                "网络 {} 在层 {} 穿过无关器件 {} 内部",
                                t.net, t.layer, comp.designator
                            ),
                            location: Some((comp.x, comp.y)),
                        });
                    }
                }
            }
        }
    }

    // 4. [HARD] 去耦电容距电源脚距离检查
    for dc in &custom.decoupling_checks {
        let cap = board.components.iter().find(|c| c.designator == dc.cap);
        let ic = board.components.iter().find(|c| c.designator == dc.target_ic);
        if let (Some(cap_c), Some(ic_c)) = (cap, ic) {
            let cap_pad = cap_c.pads.iter().find(|p| p.net == dc.net);
            let ic_pad = ic_c.pads.iter().find(|p| p.net == dc.net);
            if let (Some(cp), Some(ip)) = (cap_pad, ic_pad) {
                let dist = ((cp.x - ip.x).powi(2) + (cp.y - ip.y).powi(2)).sqrt();
                if dist > dc.max_dist_mil {
                    violations.push(Violation {
                        rule_id: "decoupling_distance".to_string(),
                        severity: "hard".to_string(),
                        message: format!(
                            "去耦电容 {} 到 {} ({}) 距离 {:.1} mil > 上限 {:.1} mil",
                            dc.cap, dc.target_ic, dc.net, dist, dc.max_dist_mil
                        ),
                        location: Some((cp.x, cp.y)),
                    });
                }
            }
        }
    }

    // 5. [SOFT] 器件坐标网格对齐检查
    if custom.grid_mil > 0.0 {
        for c in &board.components {
            let rx = (c.x / custom.grid_mil).round() * custom.grid_mil;
            let ry = (c.y / custom.grid_mil).round() * custom.grid_mil;
            if (c.x - rx).abs() > 1.0 || (c.y - ry).abs() > 1.0 {
                violations.push(Violation {
                    rule_id: "grid_alignment".to_string(),
                    severity: "soft".to_string(),
                    message: format!(
                        "器件 {} ({:.1}, {:.1}) 未对齐到 {:.0} mil 网格",
                        c.designator, c.x, c.y, custom.grid_mil
                    ),
                    location: Some((c.x, c.y)),
                });
            }
        }
    }

    // 6. [SOFT] 单网络过孔数量检查
    let mut via_by_net: HashMap<&str, usize> = HashMap::new();
    for v in &board.vias {
        *via_by_net.entry(v.net.as_str()).or_insert(0) += 1;
    }
    for (net, cnt) in via_by_net {
        if cnt > custom.max_vias_per_net {
            violations.push(Violation {
                rule_id: "via_count_limit".to_string(),
                severity: "soft".to_string(),
                message: format!(
                    "网络 {} 过孔数 {} > 建议上限 {}",
                    net, cnt, custom.max_vias_per_net
                ),
                location: None,
            });
        }
    }

    let hard_violations = violations.iter().filter(|v| v.severity == "hard").count();
    let soft_warnings = violations.iter().filter(|v| v.severity == "soft").count();
    let score = (100.0 - hard_violations as f64 * 20.0 - soft_warnings as f64 * 3.0).max(0.0);

    DrcReport {
        board_name: rules.board_name.clone(),
        passed: hard_violations == 0,
        hard_violations,
        soft_warnings,
        score,
        stats: BoardStats {
            component_count: board.components.len(),
            track_count: board.tracks.len(),
            via_count: board.vias.len(),
            pour_count: board.pours.len(),
            total_track_length_mil: (total_len * 10.0).round() / 10.0,
        },
        violations,
    }
}
