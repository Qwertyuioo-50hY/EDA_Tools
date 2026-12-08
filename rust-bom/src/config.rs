use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Debug, Deserialize, Serialize)]
pub struct BomRules {
    #[serde(default = "default_min_stock")]
    pub min_stock: i64,
    #[serde(default = "default_true")]
    pub bind_lceda: bool,
    pub resistor: ResistorRule,
    pub capacitor: CapacitorRule,
    #[serde(default)]
    pub inductor: InductorRule,
    #[serde(default)]
    pub chips: HashMap<String, ChipRule>,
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
    pub max_tolerance: f64,
    #[serde(default = "default_low_r_tol")]
    pub low_ohm_max_tolerance: f64,
}

fn default_low_r_tol() -> f64 {
    0.05
}

#[derive(Debug, Deserialize, Serialize)]
pub struct CapacitorRule {
    pub package: String,
    pub min_voltage: f64,
    #[serde(default = "default_cap_tol")]
    pub max_tolerance: f64,
    /// 达到该容值阈值 (uF) 的电源大容量电容自动选用电解电容
    #[serde(default = "default_elec_uf")]
    pub electrolytic_threshold_uf: f64,
    /// 电解电容最低耐压 (V)
    #[serde(default = "default_elec_volt")]
    pub electrolytic_min_voltage: f64,
}

fn default_cap_tol() -> f64 {
    0.20
}
fn default_elec_uf() -> f64 {
    47.0
}
fn default_elec_volt() -> f64 {
    25.0
}

#[derive(Debug, Deserialize, Serialize)]
pub struct InductorRule {
    /// 电感封装优先级：最小 0805，优先 1206
    #[serde(default = "default_inductor_pkgs")]
    pub preferred_packages: Vec<String>,
}

impl Default for InductorRule {
    fn default() -> Self {
        Self {
            preferred_packages: default_inductor_pkgs(),
        }
    }
}

fn default_inductor_pkgs() -> Vec<String> {
    vec!["1206".to_string(), "0805".to_string()]
}

#[derive(Debug, Deserialize, Serialize)]
pub struct ChipRule {
    pub query: String,
    #[serde(default)]
    pub preferred_lcsc: Option<String>,
}
