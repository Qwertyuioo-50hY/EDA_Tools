use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Debug, Deserialize, Serialize)]
pub struct BomRules {
    #[serde(default = "default_rate")]
    pub usd_to_cny: f64,
    #[serde(default = "default_min_stock")]
    pub min_stock: i64,
    #[serde(default = "default_true")]
    pub bind_lceda: bool,
    pub resistor: ResistorRule,
    pub capacitor: CapacitorRule,
    #[serde(default)]
    pub chips: HashMap<String, ChipRule>,
}

fn default_rate() -> f64 {
    7.25
}
fn default_min_stock() -> i64 {
    100
}
fn default_true() -> bool {
    true
}

#[derive(Debug, Deserialize, Serialize)]
pub struct ResistorRule {
    pub package: String,
    /// 最大允许误差比例，如 0.01 表示 <= 1%
    pub max_tolerance: f64,
    /// 对小阻值（如 0Ω / 0.01Ω 桥接电阻）允许放宽误差
    #[serde(default = "default_low_r_tol")]
    pub low_ohm_max_tolerance: f64,
}

fn default_low_r_tol() -> f64 {
    0.05
}

#[derive(Debug, Deserialize, Serialize)]
pub struct CapacitorRule {
    pub package: String,
    /// 最低耐压 (V)
    pub min_voltage: f64,
    /// 最大允许误差比例，如 0.20 表示 <= 20%
    #[serde(default = "default_cap_tol")]
    pub max_tolerance: f64,
}

fn default_cap_tol() -> f64 {
    0.20
}

#[derive(Debug, Deserialize, Serialize)]
pub struct ChipRule {
    pub query: String,
    #[serde(default)]
    pub preferred_lcsc: Option<String>,
}
