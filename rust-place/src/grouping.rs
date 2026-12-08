use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};

#[derive(Debug, Deserialize, Serialize, Clone, Copy)]
pub struct BBox {
    pub min_x: f64,
    pub min_y: f64,
    pub max_x: f64,
    pub max_y: f64,
}

#[derive(Debug, Deserialize, Clone)]
pub struct BoardPad {
    #[allow(dead_code)]
    pub pad_number: String,
    pub net: String,
    pub x: f64,
    pub y: f64,
}

#[derive(Debug, Deserialize, Clone)]
pub struct BoardComponent {
    pub designator: String,
    pub x: f64,
    pub y: f64,
    #[allow(dead_code)]
    pub rotation: f64,
    pub layer: i32,
    pub bbox: Option<BBox>,
    pub pads: Vec<BoardPad>,
}

#[derive(Debug, Deserialize, Serialize, Clone)]
pub struct BoardOutlineConfig {
    #[serde(default = "default_origin")]
    pub origin: [f64; 2],
    #[serde(default = "default_corner_radius")]
    pub corner_radius_mil: f64,
    #[serde(default = "default_margin")]
    pub margin_mil: f64,
}

impl Default for BoardOutlineConfig {
    fn default() -> Self {
        Self {
            origin: default_origin(),
            corner_radius_mil: default_corner_radius(),
            margin_mil: default_margin(),
        }
    }
}

fn default_origin() -> [f64; 2] {
    [0.0, 0.0]
}
fn default_corner_radius() -> f64 {
    80.0
}
fn default_margin() -> f64 {
    120.0
}

#[derive(Debug, Deserialize, Serialize, Clone)]
pub struct GroupingConfig {
    #[serde(default = "default_ignore_nets")]
    pub ignore_nets: Vec<String>,
    #[serde(default = "default_ic_min_pins")]
    pub ic_min_pins: usize,
    #[serde(default = "default_pitch_x")]
    pub pitch_x_mil: f64,
    #[serde(default = "default_pitch_y")]
    pub pitch_y_mil: f64,
    #[serde(default = "default_group_gap")]
    pub group_gap_mil: f64,
    #[serde(default = "default_grid")]
    pub grid_mil: f64,
}

impl Default for GroupingConfig {
    fn default() -> Self {
        Self {
            ignore_nets: default_ignore_nets(),
            ic_min_pins: default_ic_min_pins(),
            pitch_x_mil: default_pitch_x(),
            pitch_y_mil: default_pitch_y(),
            group_gap_mil: default_group_gap(),
            grid_mil: default_grid(),
        }
    }
}

fn default_ignore_nets() -> Vec<String> {
    vec![
        "GND".to_string(),
        "AGND".to_string(),
        "DGND".to_string(),
        "PGND".to_string(),
    ]
}
fn default_ic_min_pins() -> usize {
    4
}
fn default_pitch_x() -> f64 {
    150.0
}
fn default_pitch_y() -> f64 {
    120.0
}
fn default_group_gap() -> f64 {
    180.0
}
fn default_grid() -> f64 {
    50.0
}

#[derive(Debug, Serialize, Clone)]
pub struct MacroMember {
    pub designator: String,
    pub rel_x: f64,
    pub rel_y: f64,
    pub rotation: f64,
    pub layer: i32,
    pub half_w: f64,
    pub half_h: f64,
}

#[derive(Debug, Serialize, Clone)]
pub struct MacroBlock {
    pub block_id: String,
    pub group_net: String,
    pub is_core_ic: bool,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub members: Vec<MacroMember>,
}

#[derive(Debug, Serialize, Clone)]
pub struct BoardOutlineSpec {
    pub origin_x: f64,
    pub origin_y: f64,
    pub width: f64,
    pub height: f64,
    pub corner_radius_mil: f64,
}

#[derive(Debug, Serialize, Clone)]
pub struct PlacedComp {
    pub designator: String,
    pub x: f64,
    pub y: f64,
    pub rotation: f64,
    pub layer: i32,
    pub group: String,
}

#[derive(Debug, Serialize)]
pub struct GroupAlignResult {
    pub grid_mil: f64,
    pub group_count: usize,
    pub board_outline: BoardOutlineSpec,
    pub macro_blocks: Vec<MacroBlock>,
    pub placements: Vec<PlacedComp>,
}

fn snap(v: f64, grid: f64) -> f64 {
    if grid <= 0.0 {
        return v;
    }
    (v / grid).round() * grid
}

fn comp_half_size(c: &BoardComponent) -> (f64, f64) {
    if let Some(b) = c.bbox {
        ((b.max_x - b.min_x) / 2.0, (b.max_y - b.min_y) / 2.0)
    } else {
        (55.0, 25.0)
    }
}

/// 可复用筛选分组函数：
/// 1. 忽略配置中的地网络（如 GND/AGND）；
/// 2. 识别核心芯片（引脚数 >= ic_min_pins），独立成核；
/// 3. 对无源器件按连接的非地引脚关系筛选归组（含跨多引脚器件的智能归属），无法归组的放入 UNGROUPED；
/// 4. 组内按固定步距对齐排列，封装为 MacroBlock 整体。
pub fn filter_and_group_components(
    components: &[BoardComponent],
    cfg: &GroupingConfig,
) -> Vec<MacroBlock> {
    let ignore: HashSet<String> = cfg
        .ignore_nets
        .iter()
        .map(|s| s.to_ascii_uppercase())
        .collect();

    // 1. 收集核心芯片及其非地引脚网络
    let mut core_ics: Vec<&BoardComponent> = Vec::new();
    let mut ic_nets: HashSet<String> = HashSet::new();
    for c in components {
        if c.pads.len() >= cfg.ic_min_pins {
            core_ics.push(c);
            for p in &c.pads {
                if !p.net.is_empty() && !ignore.contains(&p.net.to_ascii_uppercase()) {
                    ic_nets.insert(p.net.clone());
                }
            }
        }
    }

    // 统计每个非地网络连接的无源器件数（用于多引脚器件归属择优）
    let mut net_passive_deg: HashMap<String, usize> = HashMap::new();
    for c in components {
        if c.pads.len() >= cfg.ic_min_pins {
            continue;
        }
        let unique_nets: HashSet<&str> = c
            .pads
            .iter()
            .map(|p| p.net.as_str())
            .filter(|n| !n.is_empty() && !ignore.contains(&n.to_ascii_uppercase()))
            .collect();
        for n in unique_nets {
            *net_passive_deg.entry(n.to_string()).or_insert(0) += 1;
        }
    }

    // 2. 筛选分组
    let mut grouped: BTreeMap<String, Vec<&BoardComponent>> = BTreeMap::new();
    for c in components {
        if c.pads.len() >= cfg.ic_min_pins {
            continue;
        }
        let mut non_gnd: Vec<String> = c
            .pads
            .iter()
            .map(|p| p.net.clone())
            .filter(|n| !n.is_empty() && !ignore.contains(&n.to_ascii_uppercase()))
            .collect();
        non_gnd.sort();
        non_gnd.dedup();

        let group_key = if non_gnd.is_empty() {
            "UNGROUPED".to_string()
        } else if non_gnd.len() == 1 {
            // 仅连接单一非地网络（如 P5V / N5V / INA_P / INB_P）
            format!("GRP_{}", non_gnd[0])
        } else {
            // 跨多个非地引脚：优先筛选连接到核心芯片引脚的网络
            let on_ic: Vec<String> = non_gnd
                .iter()
                .filter(|n| ic_nets.contains(*n))
                .cloned()
                .collect();
            if on_ic.len() == 1 {
                format!("GRP_{}", on_ic[0])
            } else if on_ic.len() >= 2 {
                // 同时跨连芯片两脚（如反馈阻容连 INA_N + MID 或 INB_N + OUT）：
                // 选择在无源器件中连接度更高的核心汇聚节点，使同一功能节点阻容自动聚组
                let best = on_ic
                    .into_iter()
                    .max_by(|a, b| {
                        let da = net_passive_deg.get(a).copied().unwrap_or(0);
                        let db = net_passive_deg.get(b).copied().unwrap_or(0);
                        da.cmp(&db).then_with(|| b.cmp(a))
                    })
                    .unwrap();
                format!("GRP_{}", best)
            } else {
                "UNGROUPED".to_string()
            }
        };

        grouped.entry(group_key).or_default().push(c);
    }

    // 3. 封装为 MacroBlock：核心芯片块 + 各整齐排列的分组宏块
    let mut blocks: Vec<MacroBlock> = Vec::new();

    for ic in core_ics {
        let (hw, hh) = comp_half_size(ic);
        blocks.push(MacroBlock {
            block_id: format!("CORE_{}", ic.designator),
            group_net: ic.designator.clone(),
            is_core_ic: true,
            x: 0.0,
            y: 0.0,
            width: (hw * 2.0).max(160.0),
            height: (hh * 2.0).max(160.0),
            members: vec![MacroMember {
                designator: ic.designator.clone(),
                rel_x: 0.0,
                rel_y: 0.0,
                rotation: 0.0,
                layer: ic.layer,
                half_w: hw,
                half_h: hh,
            }],
        });
    }

    for (gid, mut comps) in grouped {
        comps.sort_by(|a, b| a.designator.cmp(&b.designator));
        let cols = if comps.len() <= 2 { comps.len() } else { 2 };
        let rows = (comps.len() + cols - 1) / cols;

        let mut members = Vec::new();
        let mut max_hw = 55.0_f64;
        let mut max_hh = 25.0_f64;
        for (idx, c) in comps.iter().enumerate() {
            let (hw, hh) = comp_half_size(c);
            max_hw = max_hw.max(hw);
            max_hh = max_hh.max(hh);
            let col = idx % cols;
            let row = idx / cols;
            members.push(MacroMember {
                designator: c.designator.clone(),
                rel_x: col as f64 * cfg.pitch_x_mil,
                rel_y: -(row as f64 * cfg.pitch_y_mil),
                rotation: 0.0,
                layer: c.layer,
                half_w: hw,
                half_h: hh,
            });
        }

        let span_x = if cols > 1 {
            (cols - 1) as f64 * cfg.pitch_x_mil
        } else {
            0.0
        };
        let span_y = if rows > 1 {
            (rows - 1) as f64 * cfg.pitch_y_mil
        } else {
            0.0
        };
        // 将组内相对坐标居中，使 block.x/y 为组几何中心
        for m in &mut members {
            m.rel_x -= span_x / 2.0;
            m.rel_y += span_y / 2.0;
        }

        let group_net = gid.strip_prefix("GRP_").unwrap_or(&gid).to_string();
        blocks.push(MacroBlock {
            block_id: gid,
            group_net,
            is_core_ic: false,
            x: 0.0,
            y: 0.0,
            width: span_x + max_hw * 2.0,
            height: span_y + max_hh * 2.0,
            members,
        });
    }

    blocks
}

/// 将筛选出的所有 MacroBlock 整齐排布到原点附近，并生成左下角在原点 (0,0) 的圆角板框参数
pub fn pack_blocks_near_origin(
    mut blocks: Vec<MacroBlock>,
    board_cfg: &BoardOutlineConfig,
    cfg: &GroupingConfig,
) -> GroupAlignResult {
    let grid = cfg.grid_mil.max(10.0);
    let gap = cfg.group_gap_mil;
    let max_row_width = 1100.0;

    // 按整齐的货架行排列各宏块（核心 IC 在首行首位，后续各组依次排齐）
    let mut cur_x = 0.0;
    let mut cur_y = 0.0;
    let mut row_height = 0.0_f64;

    for b in &mut blocks {
        if cur_x > 0.0 && cur_x + b.width > max_row_width {
            cur_x = 0.0;
            cur_y += row_height + gap;
            row_height = 0.0;
        }
        b.x = snap(cur_x + b.width / 2.0, grid);
        b.y = snap(cur_y + b.height / 2.0, grid);
        cur_x += b.width + gap;
        row_height = row_height.max(b.height);
    }

    // 计算全部成员的实际外包络，整体平移使板框左下角精准落在 origin (0, 0)
    let mut min_x = f64::INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    for b in &blocks {
        for m in &b.members {
            let ax = b.x + m.rel_x;
            let ay = b.y + m.rel_y;
            min_x = min_x.min(ax - m.half_w);
            min_y = min_y.min(ay - m.half_h);
            max_x = max_x.max(ax + m.half_w);
            max_y = max_y.max(ay + m.half_h);
        }
    }

    let ox = board_cfg.origin[0];
    let oy = board_cfg.origin[1];
    let margin = board_cfg.margin_mil;
    let shift_x = snap(ox + margin - min_x, grid);
    let shift_y = snap(oy + margin - min_y, grid);

    let mut placements = Vec::new();
    let mut final_max_x = ox;
    let mut final_max_y = oy;

    for b in &mut blocks {
        b.x += shift_x;
        b.y += shift_y;
        for m in &b.members {
            let px = b.x + m.rel_x;
            let py = b.y + m.rel_y;
            final_max_x = final_max_x.max(px + m.half_w);
            final_max_y = final_max_y.max(py + m.half_h);
            placements.push(PlacedComp {
                designator: m.designator.clone(),
                x: (px * 10.0).round() / 10.0,
                y: (py * 10.0).round() / 10.0,
                rotation: m.rotation,
                layer: m.layer,
                group: b.block_id.clone(),
            });
        }
    }

    let board_w = snap((final_max_x + margin) - ox, grid);
    let board_h = snap((final_max_y + margin) - oy, grid);

    GroupAlignResult {
        grid_mil: grid,
        group_count: blocks.len(),
        board_outline: BoardOutlineSpec {
            origin_x: ox,
            origin_y: oy,
            width: board_w,
            height: board_h,
            corner_radius_mil: board_cfg.corner_radius_mil,
        },
        macro_blocks: blocks,
        placements,
    }
}
