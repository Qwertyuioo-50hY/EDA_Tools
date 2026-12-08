use crate::config::SimConfig;
use anyhow::{bail, Context, Result};
use serde_json::Value;
use std::collections::HashMap;
use std::path::Path;

/// 从 Circuit JSON 扁平数组中一键过滤出 `source_*` 逻辑层对象
pub fn filter_source_layer(circuit_json: &Value) -> Result<Vec<Value>> {
    let arr = circuit_json
        .as_array()
        .context("Circuit JSON 根节点必须是数组")?;
    Ok(arr
        .iter()
        .filter(|item| {
            item.get("type")
                .and_then(|t| t.as_str())
                .map(|t| t.starts_with("source_"))
                .unwrap_or(false)
        })
        .cloned()
        .collect())
}

struct UnionFind {
    parent: HashMap<String, String>,
}

impl UnionFind {
    fn new() -> Self {
        Self {
            parent: HashMap::new(),
        }
    }

    fn find(&mut self, x: &str) -> String {
        if !self.parent.contains_key(x) {
            self.parent.insert(x.to_string(), x.to_string());
            return x.to_string();
        }
        let mut cur = x.to_string();
        while let Some(p) = self.parent.get(&cur) {
            if p == &cur {
                break;
            }
            cur = p.clone();
        }
        let root = cur;
        let mut node = x.to_string();
        while let Some(p) = self.parent.get(&node).cloned() {
            if p == root {
                break;
            }
            self.parent.insert(node, root.clone());
            node = p;
        }
        root
    }

    fn unite(&mut self, a: &str, b: &str) {
        let ra = self.find(a);
        let rb = self.find(b);
        if ra != rb {
            self.parent.insert(ra, rb);
        }
    }
}

fn sanitize_net(name: &str, primary_gnd: &str) -> String {
    if name.eq_ignore_ascii_case(primary_gnd) {
        return "0".to_string();
    }
    name.chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '_' { c } else { '_' })
        .collect()
}

fn format_spice_value(val: f64) -> String {
    if val == 0.0 {
        return "0".to_string();
    }
    format!("{:.6e}", val)
}

/// 将 `source_*` 逻辑层 + `SimConfig` 转换为标准 Ngspice `.cir` 网表
pub fn generate_spice_netlist(
    source_items: &[Value],
    cfg: &SimConfig,
    workspace_root: &Path,
) -> Result<String> {
    let mut uf = UnionFind::new();
    let mut net_name_by_id: HashMap<String, String> = HashMap::new();
    let mut ports_by_comp: HashMap<String, Vec<&Value>> = HashMap::new();
    let mut components: Vec<&Value> = Vec::new();

    for item in source_items {
        let typ = item.get("type").and_then(|v| v.as_str()).unwrap_or("");
        match typ {
            "source_net" => {
                if let (Some(id), Some(name)) = (
                    item.get("source_net_id").and_then(|v| v.as_str()),
                    item.get("name").and_then(|v| v.as_str()),
                ) {
                    net_name_by_id.insert(id.to_string(), name.to_string());
                }
            }
            "source_port" => {
                if let Some(cid) = item.get("source_component_id").and_then(|v| v.as_str()) {
                    ports_by_comp.entry(cid.to_string()).or_default().push(item);
                }
            }
            "source_component" => components.push(item),
            "source_trace" => {
                let mut nodes: Vec<String> = Vec::new();
                if let Some(arr) = item.get("connected_source_port_ids").and_then(|v| v.as_array()) {
                    for p in arr {
                        if let Some(s) = p.as_str() {
                            nodes.push(format!("port:{}", s));
                        }
                    }
                }
                if let Some(arr) = item.get("connected_source_net_ids").and_then(|v| v.as_array()) {
                    for n in arr {
                        if let Some(s) = n.as_str() {
                            nodes.push(format!("net:{}", s));
                        }
                    }
                }
                for w in nodes.windows(2) {
                    uf.unite(&w[0], &w[1]);
                }
            }
            _ => {}
        }
    }

    let primary_gnd = cfg
        .ground_nets
        .first()
        .map(|s| s.as_str())
        .unwrap_or("AGND");

    let mut root_to_net: HashMap<String, String> = HashMap::new();
    for (nid, name) in &net_name_by_id {
        let root = uf.find(&format!("net:{}", nid));
        let clean = sanitize_net(name, primary_gnd);
        // 优先保留参考地 "0"
        if clean == "0" || !root_to_net.contains_key(&root) {
            root_to_net.insert(root, clean);
        }
    }

    let mut next_anon = 1usize;
    let mut resolve_port_net = |port_id: &str| -> String {
        let root = uf.find(&format!("port:{}", port_id));
        if let Some(n) = root_to_net.get(&root) {
            return n.clone();
        }
        let anon = format!("N_AUTO_{}", next_anon);
        next_anon += 1;
        root_to_net.insert(root, anon.clone());
        anon
    };

    let mut lines: Vec<String> = Vec::new();
    lines.push(format!("* Auto-generated SPICE netlist for {}", cfg.circuit_name));

    for model_rel in &cfg.models {
        let full = workspace_root.join(model_rel);
        let full_str = full.to_string_lossy().replace('\\', "/");
        lines.push(format!(".include \"{}\"", full_str));
    }
    lines.push(String::new());

    // 器件实例化
    for comp in components {
        let cid = comp
            .get("source_component_id")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        let name = comp
            .get("name")
            .and_then(|v| v.as_str())
            .unwrap_or(cid);
        let ftype = comp.get("ftype").and_then(|v| v.as_str()).unwrap_or("");
        let comp_ports = ports_by_comp.get(cid).cloned().unwrap_or_default();

        match ftype {
            "simple_resistor" => {
                let p1 = find_port(&comp_ports, 1)?;
                let p2 = find_port(&comp_ports, 2)?;
                let n1 = resolve_port_net(p1);
                let n2 = resolve_port_net(p2);
                let r_val = comp
                    .get("resistance")
                    .and_then(|v| v.as_f64())
                    .context(format!("电阻 {} 缺少 resistance 数值", name))?;
                let spice_name = if name.starts_with('R') || name.starts_with('r') {
                    name.to_string()
                } else {
                    format!("R_{}", name)
                };
                lines.push(format!("{} {} {} {}", spice_name, n1, n2, format_spice_value(r_val)));
            }
            "simple_capacitor" => {
                let p1 = find_port(&comp_ports, 1)?;
                let p2 = find_port(&comp_ports, 2)?;
                let n1 = resolve_port_net(p1);
                let n2 = resolve_port_net(p2);
                let c_val = comp
                    .get("capacitance")
                    .and_then(|v| v.as_f64())
                    .context(format!("电容 {} 缺少 capacitance 数值", name))?;
                let spice_name = if name.starts_with('C') || name.starts_with('c') {
                    name.to_string()
                } else {
                    format!("C_{}", name)
                };
                lines.push(format!("{} {} {} {}", spice_name, n1, n2, format_spice_value(c_val)));
            }
            "simple_chip" => {
                if let Some(ic_cfg) = cfg.ic_models.get(name) {
                    let mut pin_nets = Vec::new();
                    for pin_key in &ic_cfg.pin_order {
                        let pin_num: i64 = pin_key.parse().with_context(|| {
                            format!("无效的 pin_order 编号: {}", pin_key)
                        })?;
                        let pid = find_port(&comp_ports, pin_num)?;
                        pin_nets.push(resolve_port_net(pid));
                    }
                    lines.push(format!("X{} {} {}", name, pin_nets.join(" "), ic_cfg.subckt));
                } else {
                    lines.push(format!("* [SKIP CONNECTOR/NO_MODEL] {}", name));
                }
            }
            other => {
                lines.push(format!("* [SKIP] {} (ftype={})", name, other));
            }
        }
    }

    lines.push(String::new());
    // 激励源（电源与信号源）
    for src in &cfg.sources {
        let pos = sanitize_net(&src.pos, primary_gnd);
        let neg = sanitize_net(&src.neg, primary_gnd);
        let mut parts = vec![format!("V_{}", src.name), pos, neg];
        if let Some(dc) = &src.dc {
            parts.push(format!("DC {}", dc));
        }
        if let Some(ac) = &src.ac {
            parts.push(format!("AC {}", ac));
        }
        if let Some(sin) = &src.sin {
            parts.push(format!("SIN({} {} {})", sin.offset, sin.amp, sin.freq));
        }
        lines.push(parts.join(" "));
    }

    let out_net = sanitize_net(&cfg.probes.output_net, primary_gnd);

    // Ngspice .control 自动测量块（DC / AC / Tran）
    lines.push(String::new());
    lines.push(".control".to_string());
    lines.push("set noaskquit".to_string());
    lines.push("op".to_string());
    lines.push(format!("let dc_vout = v({})", out_net));
    lines.push("echo \"METRIC dc_vout_v = $&dc_vout\"".to_string());

    lines.push("ac dec 50 10 10Meg".to_string());
    lines.push(format!("meas ac ac_gain_1k_db find vdb({}) at=1000", out_net));
    lines.push("echo \"METRIC ac_gain_1k_db = $&ac_gain_1k_db\"".to_string());

    lines.push("tran 10u 5m 0 10u".to_string());
    lines.push(format!("meas tran vout_max max v({}) from=1m to=5m", out_net));
    lines.push(format!("meas tran vout_min min v({}) from=1m to=5m", out_net));
    lines.push("let vout_pp = vout_max - vout_min".to_string());
    lines.push("let vout_peak = max(abs(vout_max), abs(vout_min))".to_string());
    lines.push("echo \"METRIC tran_vout_max_v = $&vout_max\"".to_string());
    lines.push("echo \"METRIC tran_vout_min_v = $&vout_min\"".to_string());
    lines.push("echo \"METRIC tran_vout_pp_v = $&vout_pp\"".to_string());
    lines.push("echo \"METRIC tran_vout_peak_v = $&vout_peak\"".to_string());
    lines.push("quit 0".to_string());
    lines.push(".endc".to_string());
    lines.push(".end".to_string());

    Ok(lines.join("\n"))
}

fn find_port<'a>(ports: &[&'a Value], pin_number: i64) -> Result<&'a str> {
    for p in ports {
        if p.get("pin_number").and_then(|v| v.as_i64()) == Some(pin_number) {
            if let Some(id) = p.get("source_port_id").and_then(|v| v.as_str()) {
                return Ok(id);
            }
        }
    }
    bail!("找不到引脚 pin_number={}", pin_number)
}
