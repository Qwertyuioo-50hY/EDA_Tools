use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::env;
use std::fs;
use std::path::Path;

#[derive(Debug, Deserialize)]
struct BoardJson {
    board_outline: Option<BBox>,
    components: Vec<BoardComponent>,
}

#[derive(Debug, Deserialize, Clone, Copy)]
struct BBox {
    min_x: f64,
    min_y: f64,
    max_x: f64,
    max_y: f64,
}

#[derive(Debug, Deserialize, Clone)]
struct BoardComponent {
    designator: String,
    x: f64,
    y: f64,
    rotation: f64,
    layer: i32,
    bbox: Option<BBox>,
    pads: Vec<BoardPad>,
}

#[derive(Debug, Deserialize, Clone)]
struct BoardPad {
    pad_number: String,
    net: String,
    x: f64,
    y: f64,
}

#[derive(Debug, Deserialize)]
struct RulesFile {
    #[serde(default)]
    custom: CustomRules,
}

#[derive(Debug, Default, Deserialize)]
struct CustomRules {
    #[serde(default = "default_grid")]
    grid_mil: f64,
    #[serde(default)]
    decoupling_checks: Vec<DecouplingRule>,
}

fn default_grid() -> f64 {
    50.0
}

#[derive(Debug, Deserialize)]
struct DecouplingRule {
    cap: String,
    target_ic: String,
    net: String,
    max_dist_mil: f64,
}

#[derive(Debug, Serialize, Clone)]
struct PlacedComp {
    designator: String,
    x: f64,
    y: f64,
    rotation: f64,
    layer: i32,
    stage: String,
}

#[derive(Debug, Serialize)]
struct PlacementReport {
    grid_mil: f64,
    hpwl_before_mil: f64,
    hpwl_after_mil: f64,
    hpwl_reduction_pct: f64,
    overlaps: usize,
    placements: Vec<PlacedComp>,
}

fn snap(v: f64, grid: f64) -> f64 {
    if grid <= 0.0 {
        return v;
    }
    (v / grid).round() * grid
}

fn half_size(c: &BoardComponent) -> (f64, f64) {
    if let Some(b) = c.bbox {
        ((b.max_x - b.min_x) / 2.0 + 25.0, (b.max_y - b.min_y) / 2.0 + 25.0)
    } else {
        (75.0, 50.0)
    }
}

fn overlaps_any(
    x: f64,
    y: f64,
    hw: f64,
    hh: f64,
    placed: &[(String, f64, f64, f64, f64)],
    ignore: &str,
) -> bool {
    for (des, px, py, phw, phh) in placed {
        if des == ignore {
            continue;
        }
        if (x - px).abs() < (hw + phw) && (y - py).abs() < (hh + phh) {
            return true;
        }
    }
    false
}

/// 计算给定器件坐标下的所有多焊盘网络半周线长（HPWL）
fn compute_hpwl(components: &[BoardComponent], pos: &HashMap<String, (f64, f64)>) -> f64 {
    let mut net_pts: HashMap<&str, Vec<(f64, f64)>> = HashMap::new();
    for c in components {
        let (cx, cy) = pos.get(&c.designator).copied().unwrap_or((c.x, c.y));
        let dx = cx - c.x;
        let dy = cy - c.y;
        for p in &c.pads {
            if p.net.is_empty() {
                continue;
            }
            net_pts.entry(p.net.as_str()).or_default().push((p.x + dx, p.y + dy));
        }
    }
    let mut total = 0.0;
    for pts in net_pts.values() {
        if pts.len() < 2 {
            continue;
        }
        let mut min_x = f64::INFINITY;
        let mut max_x = f64::NEG_INFINITY;
        let mut min_y = f64::INFINITY;
        let mut max_y = f64::NEG_INFINITY;
        for (x, y) in pts {
            if *x < min_x { min_x = *x; }
            if *x > max_x { max_x = *x; }
            if *y < min_y { min_y = *y; }
            if *y > max_y { max_y = *y; }
        }
        total += (max_x - min_x) + (max_y - min_y);
    }
    total
}

fn count_overlaps(components: &[BoardComponent], pos: &HashMap<String, (f64, f64)>) -> usize {
    let mut cnt = 0;
    for i in 0..components.len() {
        let (x1, y1) = pos[&components[i].designator];
        let (hw1, hh1) = half_size(&components[i]);
        for j in (i + 1)..components.len() {
            let (x2, y2) = pos[&components[j].designator];
            let (hw2, hh2) = half_size(&components[j]);
            if (x1 - x2).abs() < (hw1 + hw2 - 20.0) && (y1 - y2).abs() < (hh1 + hh2 - 20.0) {
                cnt += 1;
            }
        }
    }
    cnt
}

fn main() -> Result<()> {
    let args: Vec<String> = env::args().collect();
    if args.len() < 3 || args[1] != "optimize" {
        eprintln!("用法: rust-place optimize <example_dir>");
        std::process::exit(1);
    }

    let example_dir = Path::new(&args[2]);
    let board: BoardJson = serde_json::from_str(
        &fs::read_to_string(example_dir.join("pcb/out/board.json"))
            .context("读取 pcb/out/board.json 失败")?,
    )?;
    let rules: RulesFile = if example_dir.join("rules/rules.yaml").exists() {
        serde_yaml::from_str(&fs::read_to_string(example_dir.join("rules/rules.yaml"))?)?
    } else {
        RulesFile { custom: CustomRules::default() }
    };

    let grid = rules.custom.grid_mil.max(25.0);
    let outline = board.board_outline.unwrap_or(BBox {
        min_x: 0.0,
        min_y: 0.0,
        max_x: 1800.0,
        max_y: 1400.0,
    });
    let margin = 150.0;
    let bx0 = outline.min_x + margin;
    let by0 = outline.min_y + margin;
    let bx1 = outline.max_x - margin;
    let by1 = outline.max_y - margin;

    let orig_pos: HashMap<String, (f64, f64)> = board
        .components
        .iter()
        .map(|c| (c.designator.clone(), (c.x, c.y)))
        .collect();
    let hpwl_before = compute_hpwl(&board.components, &orig_pos);

    let mut placed_boxes: Vec<(String, f64, f64, f64, f64)> = Vec::new();
    let mut pos: HashMap<String, (f64, f64)> = HashMap::new();
    let mut stages: HashMap<String, String> = HashMap::new();
    let mut fixed: HashSet<String> = HashSet::new();

    // 阶段 1: 锚定主芯片（引脚最多的器件）在板框几何中心并对齐网格
    if let Some(anchor) = board.components.iter().max_by_key(|c| c.pads.len()) {
        let cx = snap((bx0 + bx1) / 2.0, grid);
        let cy = snap((by0 + by1) / 2.0, grid);
        let (hw, hh) = half_size(anchor);
        placed_boxes.push((anchor.designator.clone(), cx, cy, hw, hh));
        pos.insert(anchor.designator.clone(), (cx, cy));
        stages.insert(anchor.designator.clone(), "anchor".to_string());
        fixed.insert(anchor.designator.clone());
    }

    // 阶段 2: Pin-Projected Greedy（去耦电容及直接连接锚定芯片的关键外围件）
    let mut priority_des: Vec<(String, String)> = Vec::new();
    for dc in &rules.custom.decoupling_checks {
        priority_des.push((dc.cap.clone(), dc.net.clone()));
    }
    // 再加入其他直接与主芯片共享非地网络的器件
    let anchor_des = fixed.iter().next().cloned().unwrap_or_default();
    if let Some(anchor) = board.components.iter().find(|c| c.designator == anchor_des) {
        let anchor_nets: HashSet<&str> = anchor.pads.iter().map(|p| p.net.as_str()).collect();
        for c in &board.components {
            if fixed.contains(&c.designator)
                || priority_des.iter().any(|(d, _)| d == &c.designator)
            {
                continue;
            }
            if let Some(pad) = c
                .pads
                .iter()
                .find(|p| anchor_nets.contains(p.net.as_str()) && p.net != "AGND" && p.net != "GND")
            {
                priority_des.push((c.designator.clone(), pad.net.clone()));
            }
        }
    }

    for (des, target_net) in priority_des {
        let Some(comp) = board.components.iter().find(|c| c.designator == des) else { continue };
        let (hw, hh) = half_size(comp);
        // 找该网络在已放置器件上的目标焊盘平均坐标
        let mut tx = (bx0 + bx1) / 2.0;
        let mut ty = (by0 + by1) / 2.0;
        let mut cnt = 0.0;
        for pc in &board.components {
            if let Some(&(px, py)) = pos.get(&pc.designator) {
                let dx = px - pc.x;
                let dy = py - pc.y;
                for p in &pc.pads {
                    if p.net == target_net {
                        tx += p.x + dx;
                        ty += p.y + dy;
                        cnt += 1.0;
                    }
                }
            }
        }
        if cnt > 0.0 {
            tx = (tx - (bx0 + bx1) / 2.0) / cnt;
            ty = (ty - (by0 + by1) / 2.0) / cnt;
        }

        // 在网格螺旋搜索距离目标焊盘最近且无重叠的合法位置
        let mut best = (snap(tx, grid), snap(ty, grid));
        let mut best_dist = f64::INFINITY;
        let mut gx = snap(bx0, grid);
        while gx <= bx1 {
            let mut gy = snap(by0, grid);
            while gy <= by1 {
                if !overlaps_any(gx, gy, hw, hh, &placed_boxes, &des) {
                    let d = ((gx - tx).powi(2) + (gy - ty).powi(2)).sqrt();
                    if d < best_dist {
                        best_dist = d;
                        best = (gx, gy);
                    }
                }
                gy += grid;
            }
            gx += grid;
        }
        placed_boxes.push((des.clone(), best.0, best.1, hw, hh));
        pos.insert(des.clone(), best);
        stages.insert(des, "pin_projected_greedy".to_string());
    }

    // 阶段 3: Shelf Packing（其余器件按网络重心寻找最近网格行位，成行成列对齐）
    for comp in &board.components {
        if pos.contains_key(&comp.designator) {
            continue;
        }
        let (hw, hh) = half_size(comp);
        let mut sum_x = 0.0;
        let mut sum_y = 0.0;
        let mut cnt = 0.0;
        let my_nets: HashSet<&str> = comp.pads.iter().map(|p| p.net.as_str()).collect();
        for pc in &board.components {
            if let Some(&(px, py)) = pos.get(&pc.designator) {
                if pc.pads.iter().any(|p| my_nets.contains(p.net.as_str())) {
                    sum_x += px;
                    sum_y += py;
                    cnt += 1.0;
                }
            }
        }
        let (tx, ty) = if cnt > 0.0 {
            (sum_x / cnt, sum_y / cnt)
        } else {
            ((bx0 + bx1) / 2.0, (by0 + by1) / 2.0)
        };

        let mut best = (snap(bx0, grid), snap(by0, grid));
        let mut best_dist = f64::INFINITY;
        let mut gy = snap(by1, grid);
        while gy >= by0 {
            let mut gx = snap(bx0, grid);
            while gx <= bx1 {
                if !overlaps_any(gx, gy, hw, hh, &placed_boxes, &comp.designator) {
                    let d = ((gx - tx).powi(2) + (gy - ty).powi(2)).sqrt();
                    if d < best_dist {
                        best_dist = d;
                        best = (gx, gy);
                    }
                }
                gx += grid;
            }
            gy -= grid;
        }
        placed_boxes.push((comp.designator.clone(), best.0, best.1, hw, hh));
        pos.insert(comp.designator.clone(), best);
        stages.insert(comp.designator.clone(), "shelf_packing".to_string());
    }

    // 阶段 4: 确定性局部坐标下降 / 精修（在 50 mil 网格上进一步降低 HPWL 且保持 0 重叠）
    let mut cur_hpwl = compute_hpwl(&board.components, &pos);
    let dirs = [
        (grid, 0.0),
        (-grid, 0.0),
        (0.0, grid),
        (0.0, -grid),
        (grid, grid),
        (-grid, -grid),
        (grid, -grid),
        (-grid, grid),
    ];
    for _pass in 0..8 {
        let mut improved = false;
        for c in &board.components {
            if fixed.contains(&c.designator) {
                continue;
            }
            let (cx, cy) = pos[&c.designator];
            let (hw, hh) = half_size(c);
            let mut best_xy = (cx, cy);
            let mut best_h = cur_hpwl;

            for (dx, dy) in dirs {
                let nx = cx + dx;
                let ny = cy + dy;
                if nx < bx0 || nx > bx1 || ny < by0 || ny > by1 {
                    continue;
                }
                if overlaps_any(nx, ny, hw, hh, &placed_boxes, &c.designator) {
                    continue;
                }
                pos.insert(c.designator.clone(), (nx, ny));
                let h = compute_hpwl(&board.components, &pos);
                if h + 1e-3 < best_h {
                    best_h = h;
                    best_xy = (nx, ny);
                }
                pos.insert(c.designator.clone(), (cx, cy));
            }
            if best_xy != (cx, cy) {
                pos.insert(c.designator.clone(), best_xy);
                if let Some(b) = placed_boxes.iter_mut().find(|b| b.0 == c.designator) {
                    b.1 = best_xy.0;
                    b.2 = best_xy.1;
                }
                cur_hpwl = best_h;
                improved = true;
            }
        }
        if !improved {
            break;
        }
    }

    let overlaps = count_overlaps(&board.components, &pos);
    let reduction = if hpwl_before > 1e-6 {
        ((hpwl_before - cur_hpwl) / hpwl_before) * 100.0
    } else {
        0.0
    };

    let placements: Vec<PlacedComp> = board
        .components
        .iter()
        .map(|c| {
            let (x, y) = pos[&c.designator];
            PlacedComp {
                designator: c.designator.clone(),
                x,
                y,
                rotation: 0.0,
                layer: c.layer,
                stage: stages.get(&c.designator).cloned().unwrap_or_default(),
            }
        })
        .collect();

    let report = PlacementReport {
        grid_mil: grid,
        hpwl_before_mil: (hpwl_before * 10.0).round() / 10.0,
        hpwl_after_mil: (cur_hpwl * 10.0).round() / 10.0,
        hpwl_reduction_pct: (reduction * 10.0).round() / 10.0,
        overlaps,
        placements,
    };

    let out_path = example_dir.join("pcb/out/placement.json");
    let json_str = serde_json::to_string_pretty(&report)?;
    fs::write(&out_path, &json_str)?;
    println!("{}", json_str);
    Ok(())
}
