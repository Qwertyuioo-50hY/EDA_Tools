mod cache;
mod config;
mod jlcsearch;
mod lceda;

use anyhow::{bail, Context, Result};
use cache::BomCache;
use config::BomRules;
use jlcsearch::{
    search_capacitor_candidates, search_chip, search_resistor_candidates, SelectedPart,
};
use lceda::{batch_bind_lcsc_ids, LcedaBinding};
use serde::Serialize;
use serde_json::Value;
use std::collections::BTreeMap;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
struct BomGroup {
    key: String,
    kind: String, // resistor / capacitor / chip
    display_value: String,
    numeric_value: Option<f64>,
    designators: Vec<String>,
    chip_name: Option<String>,
}

#[derive(Debug, Serialize)]
struct BomLine {
    designators: Vec<String>,
    qty: usize,
    kind: String,
    value: String,
    lcsc_id: String,
    mfr: String,
    package: String,
    is_basic: bool,
    stock: i64,
    unit_price_usd: f64,
    unit_price_cny: f64,
    subtotal_usd: f64,
    subtotal_cny: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    lceda: Option<LcedaBinding>,
    description: String,
}

#[derive(Debug, Serialize)]
struct BomReport {
    example: String,
    usd_to_cny: f64,
    total_unique_parts: usize,
    total_components: usize,
    total_price_usd: f64,
    total_price_cny: f64,
    lceda_bound_count: usize,
    items: Vec<BomLine>,
}

fn aggregate_components(source_json: &Value) -> Result<Vec<BomGroup>> {
    let arr = source_json
        .as_array()
        .context("source.json 必须是数组")?;

    let mut groups: BTreeMap<String, BomGroup> = BTreeMap::new();

    for item in arr {
        if item.get("type").and_then(|v| v.as_str()) != Some("source_component") {
            continue;
        }
        let name = item
            .get("name")
            .and_then(|v| v.as_str())
            .unwrap_or("UNKNOWN")
            .to_string();
        let ftype = item.get("ftype").and_then(|v| v.as_str()).unwrap_or("");

        match ftype {
            "simple_resistor" => {
                let r = item
                    .get("resistance")
                    .and_then(|v| v.as_f64())
                    .context(format!("电阻 {} 缺少 resistance", name))?;
                let disp = item
                    .get("display_resistance")
                    .and_then(|v| v.as_str())
                    .map(|s| s.to_string())
                    .unwrap_or_else(|| format!("{}Ω", r));
                let key = format!("resistor:{:.6e}", r);
                groups
                    .entry(key.clone())
                    .or_insert_with(|| BomGroup {
                        key,
                        kind: "resistor".to_string(),
                        display_value: disp,
                        numeric_value: Some(r),
                        designators: Vec::new(),
                        chip_name: None,
                    })
                    .designators
                    .push(name);
            }
            "simple_capacitor" => {
                let c = item
                    .get("capacitance")
                    .and_then(|v| v.as_f64())
                    .context(format!("电容 {} 缺少 capacitance", name))?;
                let disp = item
                    .get("display_capacitance")
                    .and_then(|v| v.as_str())
                    .map(|s| s.to_string())
                    .unwrap_or_else(|| format!("{:e}F", c));
                let key = format!("capacitor:{:.6e}", c);
                groups
                    .entry(key.clone())
                    .or_insert_with(|| BomGroup {
                        key,
                        kind: "capacitor".to_string(),
                        display_value: disp,
                        numeric_value: Some(c),
                        designators: Vec::new(),
                        chip_name: None,
                    })
                    .designators
                    .push(name);
            }
            "simple_chip" => {
                let mpn = item
                    .get("manufacturer_part_number")
                    .and_then(|v| v.as_str())
                    .unwrap_or(&name)
                    .to_string();
                let key = format!("chip:{}:{}", name, mpn);
                groups
                    .entry(key.clone())
                    .or_insert_with(|| BomGroup {
                        key,
                        kind: "chip".to_string(),
                        display_value: mpn,
                        numeric_value: None,
                        designators: Vec::new(),
                        chip_name: Some(name.clone()),
                    })
                    .designators
                    .push(name);
            }
            _ => {}
        }
    }

    Ok(groups.into_values().collect())
}

fn round4(v: f64) -> f64 {
    (v * 10000.0).round() / 10000.0
}

fn main() -> Result<()> {
    let args: Vec<String> = env::args().collect();
    if args.len() < 3 || args[1] != "resolve" {
        eprintln!("用法:");
        eprintln!("  rust-bom resolve <example_dir> [--cache <bom_cache.json>] [--refresh] [--no-lceda]");
        std::process::exit(1);
    }

    let example_dir = Path::new(&args[2]);
    let refresh = args.iter().any(|a| a == "--refresh");
    let no_lceda = args.iter().any(|a| a == "--no-lceda");

    let workspace_root = example_dir
        .canonicalize()?
        .parent()
        .and_then(|p| p.parent())
        .map(|p| p.to_path_buf())
        .unwrap_or_else(|| PathBuf::from("."));

    let cache_path = args
        .windows(2)
        .find(|w| w[0] == "--cache")
        .map(|w| PathBuf::from(&w[1]))
        .unwrap_or_else(|| workspace_root.join("rust-bom/bom_cache.json"));

    let source_path = example_dir.join("schematic/out/source.json");
    let rules_path = example_dir.join("bom/bom.rules.json");

    let source_val: Value = serde_json::from_str(
        &fs::read_to_string(&source_path)
            .with_context(|| format!("读取 {:?} 失败", source_path))?,
    )?;
    let rules: BomRules = serde_json::from_str(
        &fs::read_to_string(&rules_path)
            .with_context(|| format!("读取 {:?} 失败", rules_path))?,
    )?;

    let groups = aggregate_components(&source_val)?;
    let mut cache = BomCache::load(&cache_path);

    let mut candidate_groups: Vec<(BomGroup, String, Vec<SelectedPart>)> = Vec::new();

    for grp in groups {
        let cache_key = match grp.kind.as_str() {
            "resistor" => format!(
                "{}|pkg={}|tol={}|lceda",
                grp.key, rules.resistor.package, rules.resistor.max_tolerance
            ),
            "capacitor" => format!(
                "{}|pkg={}|v={}|tol={}|lceda",
                grp.key,
                rules.capacitor.package,
                rules.capacitor.min_voltage,
                rules.capacitor.max_tolerance
            ),
            "chip" => format!("{}|chip|lceda", grp.key),
            _ => grp.key.clone(),
        };

        let cands = if !refresh && cache.entries.contains_key(&cache_key) {
            vec![cache.entries.get(&cache_key).unwrap().clone()]
        } else {
            match grp.kind.as_str() {
                "resistor" => {
                    let ohms = grp.numeric_value.unwrap();
                    let tol = if ohms <= 0.05 {
                        rules.resistor.low_ohm_max_tolerance
                    } else {
                        rules.resistor.max_tolerance
                    };
                    search_resistor_candidates(ohms, &rules.resistor.package, tol, rules.min_stock, 8)?
                }
                "capacitor" => {
                    let farads = grp.numeric_value.unwrap();
                    search_capacitor_candidates(
                        farads,
                        &rules.capacitor.package,
                        rules.capacitor.min_voltage,
                        rules.capacitor.max_tolerance,
                        rules.min_stock,
                        8,
                    )?
                }
                "chip" => {
                    let des = grp.chip_name.as_deref().unwrap_or("");
                    let found = if let Some(rule) = rules.chips.get(des) {
                        search_chip(&rule.query, rule.preferred_lcsc.as_deref(), rules.min_stock)?
                    } else {
                        search_chip(&grp.display_value, None, rules.min_stock)?
                    };
                    vec![found]
                }
                other => bail!("暂不支持的器件类型: {}", other),
            }
        };

        candidate_groups.push((grp, cache_key, cands));
    }

    // 批量调用嘉立创 CLI 校验候选列表，优先选用嘉立创系统库自带且价格最低的料号
    let lceda_map = if rules.bind_lceda && !no_lceda {
        let mut all_ids: Vec<String> = candidate_groups
            .iter()
            .flat_map(|(_, _, cands)| cands.iter().map(|c| c.lcsc_id.clone()))
            .collect();
        all_ids.sort();
        all_ids.dedup();
        match batch_bind_lcsc_ids(&all_ids) {
            Ok(m) => m,
            Err(e) => {
                eprintln!("[WARN] 嘉立创 CLI 绑定跳过: {}", e);
                std::collections::HashMap::new()
            }
        }
    } else {
        std::collections::HashMap::new()
    };

    let mut resolved_parts: Vec<(BomGroup, SelectedPart)> = Vec::new();
    for (grp, cache_key, cands) in candidate_groups {
        let chosen = cands
            .iter()
            .find(|c| lceda_map.contains_key(&c.lcsc_id))
            .cloned()
            .unwrap_or_else(|| cands[0].clone());
        cache.entries.insert(cache_key, chosen.clone());
        resolved_parts.push((grp, chosen));
    }

    cache.save(&cache_path)?;

    let mut items = Vec::new();
    let mut total_usd = 0.0;
    let mut total_components = 0usize;
    let mut lceda_bound_count = 0usize;

    for (grp, part) in resolved_parts {
        let qty = grp.designators.len();
        total_components += qty;
        let sub_usd = part.price_usd * qty as f64;
        let unit_cny = part.price_usd * rules.usd_to_cny;
        let sub_cny = sub_usd * rules.usd_to_cny;
        total_usd += sub_usd;

        let binding = lceda_map.get(&part.lcsc_id).cloned();
        if binding.is_some() {
            lceda_bound_count += 1;
        }

        items.push(BomLine {
            designators: grp.designators,
            qty,
            kind: grp.kind,
            value: grp.display_value,
            lcsc_id: part.lcsc_id,
            mfr: part.mfr,
            package: part.package,
            is_basic: part.is_basic,
            stock: part.stock,
            unit_price_usd: round4(part.price_usd),
            unit_price_cny: round4(unit_cny),
            subtotal_usd: round4(sub_usd),
            subtotal_cny: round4(sub_cny),
            lceda: binding,
            description: part.description,
        });
    }

    let total_cny = total_usd * rules.usd_to_cny;
    let example_name = example_dir
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("unknown")
        .to_string();

    let report = BomReport {
        example: example_name,
        usd_to_cny: rules.usd_to_cny,
        total_unique_parts: items.len(),
        total_components,
        total_price_usd: round4(total_usd),
        total_price_cny: round4(total_cny),
        lceda_bound_count,
        items,
    };

    let out_dir = example_dir.join("bom/out");
    fs::create_dir_all(&out_dir)?;
    let json_path = out_dir.join("bom.resolved.json");
    let csv_path = out_dir.join("bom.csv");

    let json_str = serde_json::to_string_pretty(&report)?;
    fs::write(&json_path, &json_str)?;

    // 导出标准 BOM CSV
    let mut csv = String::from(
        "Designator,Qty,Type,Value,LCSC,MFR,Package,Basic,Stock,UnitUSD,UnitCNY,SubtotalUSD,SubtotalCNY,DeviceUUID\n",
    );
    for it in &report.items {
        let des = it.designators.join(" ");
        let duuid = it
            .lceda
            .as_ref()
            .map(|b| b.device_uuid.as_str())
            .unwrap_or("");
        csv.push_str(&format!(
            "\"{}\",{},{},\"{}\",{},{},{},{},{},{:.4},{:.4},{:.4},{:.4},{}\n",
            des,
            it.qty,
            it.kind,
            it.value,
            it.lcsc_id,
            it.mfr,
            it.package,
            it.is_basic,
            it.stock,
            it.unit_price_usd,
            it.unit_price_cny,
            it.subtotal_usd,
            it.subtotal_cny,
            duuid
        ));
    }
    fs::write(&csv_path, csv)?;

    println!("{}", json_str);
    Ok(())
}
