use serde::{Deserialize, Serialize};

#[derive(Debug, Deserialize, Serialize)]
pub struct RulesFile {
    pub board_name: String,
    pub native: NativeRules,
    #[serde(default)]
    pub router: RouterRules,
    #[serde(default)]
    pub custom: CustomRules,
}

#[derive(Debug, Deserialize, Serialize, Clone)]
pub struct NativeRules {
    pub default_track_width_mil: f64,
    pub default_clearance_mil: f64,
    pub via_diameter_mil: f64,
    pub via_drill_mil: f64,
    #[serde(default)]
    pub net_classes: Vec<NetClassRule>,
}

#[derive(Debug, Deserialize, Serialize, Clone)]
pub struct NetClassRule {
    pub name: String,
    pub nets: Vec<String>,
    pub track_width_mil: f64,
    #[serde(default)]
    pub clearance_mil: Option<f64>,
}

#[derive(Debug, Default, Deserialize, Serialize, Clone)]
pub struct RouterRules {
    #[serde(default)]
    pub layers: Vec<i32>,
    #[serde(default)]
    pub pour_net: Option<String>,
    #[serde(default)]
    pub pour_layer: Option<i32>,
}

#[derive(Debug, Default, Deserialize, Serialize, Clone)]
pub struct CustomRules {
    #[serde(default = "default_true")]
    pub enforce_45_90_angles: bool,
    #[serde(default = "default_true")]
    pub forbid_trace_under_component: bool,
    #[serde(default = "default_grid")]
    pub grid_mil: f64,
    #[serde(default = "default_max_vias")]
    pub max_vias_per_net: usize,
    #[serde(default)]
    pub decoupling_checks: Vec<DecouplingRule>,
}

fn default_true() -> bool {
    true
}
fn default_grid() -> f64 {
    50.0
}
fn default_max_vias() -> usize {
    4
}

#[derive(Debug, Deserialize, Serialize, Clone)]
pub struct DecouplingRule {
    pub cap: String,
    pub target_ic: String,
    pub net: String,
    pub max_dist_mil: f64,
}

// ===== 统一中间格式 board.json =====

#[derive(Debug, Deserialize, Serialize)]
pub struct BoardJson {
    #[serde(default)]
    pub project_name: Option<String>,
    #[serde(default)]
    pub pcb_uuid: Option<String>,
    #[serde(default)]
    pub board_outline: Option<BBox>,
    #[serde(default)]
    pub nets: Vec<String>,
    #[serde(default)]
    pub components: Vec<BoardComponent>,
    #[serde(default)]
    pub tracks: Vec<BoardTrack>,
    #[serde(default)]
    pub vias: Vec<BoardVia>,
    #[serde(default)]
    pub pours: Vec<BoardPour>,
}

#[derive(Debug, Deserialize, Serialize, Clone, Copy)]
pub struct BBox {
    pub min_x: f64,
    pub min_y: f64,
    pub max_x: f64,
    pub max_y: f64,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct BoardComponent {
    pub designator: String,
    pub x: f64,
    pub y: f64,
    pub rotation: f64,
    pub layer: i32,
    #[serde(default)]
    pub bbox: Option<BBox>,
    #[serde(default)]
    pub pads: Vec<BoardPad>,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct BoardPad {
    pub pad_number: String,
    pub net: String,
    pub x: f64,
    pub y: f64,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct BoardTrack {
    pub net: String,
    pub layer: i32,
    pub x1: f64,
    pub y1: f64,
    pub x2: f64,
    pub y2: f64,
    pub width: f64,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct BoardVia {
    pub net: String,
    pub x: f64,
    pub y: f64,
    pub diameter: f64,
    pub drill: f64,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct BoardPour {
    pub net: String,
    pub layer: i32,
    pub name: String,
}
