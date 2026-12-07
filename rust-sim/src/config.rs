use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Debug, Deserialize, Serialize)]
pub struct SimConfig {
    pub circuit_name: String,
    #[serde(default)]
    pub ground_nets: Vec<String>,
    #[serde(default)]
    pub models: Vec<String>,
    #[serde(default)]
    pub ic_models: HashMap<String, IcModelMap>,
    #[serde(default)]
    pub sources: Vec<SourceSpec>,
    pub probes: ProbeSpec,
    pub checks: CheckSpec,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct IcModelMap {
    pub subckt: String,
    pub pin_order: Vec<String>,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct SourceSpec {
    pub name: String,
    pub pos: String,
    pub neg: String,
    #[serde(default)]
    pub dc: Option<String>,
    #[serde(default)]
    pub ac: Option<String>,
    #[serde(default)]
    pub sin: Option<SinSpec>,
    #[serde(default)]
    pub ripple_sin: Option<SinSpec>,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct SinSpec {
    pub offset: f64,
    pub amp: f64,
    pub freq: f64,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct ProbeSpec {
    pub output_net: String,
    #[serde(default)]
    pub mid_net: Option<String>,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct CheckSpec {
    pub dc_offset_max_v: f64,
    pub ac_gain_1k_db_min: f64,
    pub ac_gain_1k_db_max: f64,
    pub tran_vout_peak_max_v: f64,
    pub tran_vout_pp_min_v: f64,
    pub tran_vout_pp_max_v: f64,
}
