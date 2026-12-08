use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use std::time::Duration;

const BASE_URL: &str = "https://jlcsearch.tscircuit.com";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SelectedPart {
    pub lcsc_id: String,
    pub mfr: String,
    pub package: String,
    pub description: String,
    pub price_usd: f64,
    pub stock: i64,
    pub is_basic: bool,
    #[serde(default)]
    pub tolerance: Option<f64>,
    #[serde(default)]
    pub voltage_v: Option<f64>,
}

#[derive(Debug, Deserialize)]
struct ResistorResp {
    resistors: Vec<ResistorItem>,
}

#[derive(Debug, Deserialize)]
struct ResistorItem {
    lcsc: i64,
    mfr: Option<String>,
    description: Option<String>,
    stock: Option<i64>,
    price1: Option<f64>,
    in_stock: Option<bool>,
    tolerance_fraction: Option<f64>,
    package: Option<String>,
    is_basic: Option<bool>,
}

#[derive(Debug, Deserialize)]
struct CapacitorResp {
    capacitors: Vec<CapacitorItem>,
}

#[derive(Debug, Deserialize)]
struct CapacitorItem {
    lcsc: i64,
    mfr: Option<String>,
    description: Option<String>,
    stock: Option<i64>,
    price1: Option<f64>,
    in_stock: Option<bool>,
    tolerance_fraction: Option<f64>,
    voltage_rating: Option<f64>,
    package: Option<String>,
    capacitor_type: Option<String>,
    is_basic: Option<bool>,
}

#[derive(Debug, Deserialize)]
struct InductorResp {
    inductors: Vec<InductorItem>,
}

#[derive(Debug, Deserialize)]
struct InductorItem {
    lcsc: i64,
    mfr: Option<String>,
    description: Option<String>,
    stock: Option<i64>,
    price1: Option<f64>,
    in_stock: Option<bool>,
    package: Option<String>,
    is_basic: Option<bool>,
}

#[derive(Debug, Deserialize)]
struct SearchResp {
    components: Vec<SearchItem>,
}

#[derive(Debug, Deserialize)]
struct SearchItem {
    lcsc: i64,
    mfr: Option<String>,
    package: Option<String>,
    description: Option<String>,
    stock: Option<i64>,
    price: Option<f64>,
    is_basic: Option<bool>,
}

fn get_json_with_retry<T: for<'de> Deserialize<'de>>(url: &str) -> Result<T> {
    let mut last_err = None;
    for attempt in 1..=4 {
        let output = std::process::Command::new("curl.exe")
            .args([
                "-fsSL",
                "--connect-timeout",
                "10",
                "--max-time",
                "20",
                "-A",
                "EDA_Tools-rust-bom/0.1",
                url,
            ])
            .output();

        match output {
            Ok(out) if out.status.success() => {
                let parsed: T = serde_json::from_slice(&out.stdout)
                    .with_context(|| format!("解析 JSON 失败: {}", url))?;
                return Ok(parsed);
            }
            Ok(out) => {
                last_err = Some(String::from_utf8_lossy(&out.stderr).trim().to_string());
            }
            Err(e) => {
                last_err = Some(e.to_string());
            }
        }
        if attempt < 4 {
            std::thread::sleep(Duration::from_millis(300 * attempt));
        }
    }
    bail!("请求 jlcsearch 失败 ({}): {:?}", url, last_err)
}

/// 检索满足封装/精度/库存要求的电阻候选列表（优先基础库，再按价格从低到高）
pub fn search_resistor_candidates(
    ohms: f64,
    package: &str,
    max_tol: f64,
    min_stock: i64,
    limit: usize,
) -> Result<Vec<SelectedPart>> {
    // 0.01Ω 等极小桥接电阻按实际值查，若无结果自动回退 0Ω 跳线电阻
    let candidates_ohms = if ohms <= 0.05 {
        vec![ohms, 0.0]
    } else {
        vec![ohms]
    };

    for target_r in candidates_ohms {
        let r_str = if (target_r - target_r.round()).abs() < 1e-9 {
            format!("{}", target_r.round() as i64)
        } else {
            format!("{}", target_r)
        };
        let url = format!(
            "{}/resistors/list.json?package={}&resistance={}",
            BASE_URL, package, r_str
        );
        let resp: ResistorResp = get_json_with_retry(&url)?;

        let mut in_stock_valid: Vec<SelectedPart> = Vec::new();
        let mut fallback_valid: Vec<SelectedPart> = Vec::new();

        for item in resp.resistors {
            let Some(price) = item.price1 else { continue };
            if price <= 0.0 {
                continue;
            }
            let tol = item.tolerance_fraction;
            if target_r > 0.0 {
                if let Some(t) = tol {
                    if t > max_tol + 1e-9 {
                        continue;
                    }
                } else {
                    continue;
                }
            }
            let part = SelectedPart {
                lcsc_id: format!("C{}", item.lcsc),
                mfr: item.mfr.unwrap_or_default(),
                package: item.package.unwrap_or_else(|| package.to_string()),
                description: item.description.unwrap_or_default(),
                price_usd: price,
                stock: item.stock.unwrap_or(-1),
                is_basic: item.is_basic.unwrap_or(false),
                tolerance: tol,
                voltage_v: None,
            };
            if item.in_stock.unwrap_or(false) && item.stock.unwrap_or(0) >= min_stock {
                in_stock_valid.push(part);
            } else if item.stock.is_none() {
                fallback_valid.push(part);
            }
        }

        let mut valid = if !in_stock_valid.is_empty() {
            in_stock_valid
        } else {
            fallback_valid
        };

        // 优先立创基础库（100% 嘉立创自带器件），再按价格从低到高
        valid.sort_by(|a, b| {
            b.is_basic
                .cmp(&a.is_basic)
                .then_with(|| {
                    a.price_usd
                        .partial_cmp(&b.price_usd)
                        .unwrap_or(std::cmp::Ordering::Equal)
                })
                .then_with(|| b.stock.cmp(&a.stock))
        });

        if !valid.is_empty() {
            valid.truncate(limit);
            return Ok(valid);
        }
    }

    bail!(
        "未找到满足条件的电阻: {}Ω, 封装={}, 精度<={}%, 库存>={}",
        ohms,
        package,
        max_tol * 100.0,
        min_stock
    )
}

/// 检索满足封装/耐压/精度/库存要求的电容候选列表（支持大容量自动选电解电容，按最低价排序）
pub fn search_capacitor_candidates(
    farads: f64,
    package: &str,
    min_voltage: f64,
    max_tol: f64,
    min_stock: i64,
    prefer_electrolytic: bool,
    limit: usize,
) -> Result<Vec<SelectedPart>> {
    let url = if prefer_electrolytic {
        format!("{}/capacitors/list.json?capacitance={:e}", BASE_URL, farads)
    } else {
        format!(
            "{}/capacitors/list.json?package={}&capacitance={:e}",
            BASE_URL, package, farads
        )
    };
    let resp: CapacitorResp = get_json_with_retry(&url)?;

    let mut in_stock_valid: Vec<SelectedPart> = Vec::new();
    let mut fallback_valid: Vec<SelectedPart> = Vec::new();

    for item in resp.capacitors {
        let Some(price) = item.price1 else { continue };
        let volt = item.voltage_rating.unwrap_or(0.0);
        if price <= 0.0 || volt < min_voltage {
            continue;
        }
        if prefer_electrolytic {
            let ctype = item.capacitor_type.as_deref().unwrap_or("");
            if !ctype.eq_ignore_ascii_case("electrolytic") {
                continue;
            }
        } else if let Some(t) = item.tolerance_fraction {
            if t > max_tol + 1e-9 {
                continue;
            }
        }
        let part = SelectedPart {
            lcsc_id: format!("C{}", item.lcsc),
            mfr: item.mfr.unwrap_or_default(),
            package: item.package.unwrap_or_else(|| package.to_string()),
            description: item.description.unwrap_or_default(),
            price_usd: price,
            stock: item.stock.unwrap_or(-1),
            is_basic: item.is_basic.unwrap_or(false),
            tolerance: item.tolerance_fraction,
            voltage_v: Some(volt),
        };
        if item.in_stock.unwrap_or(false) && item.stock.unwrap_or(0) >= min_stock {
            in_stock_valid.push(part);
        } else if item.stock.is_none() {
            fallback_valid.push(part);
        }
    }

    let mut valid = if !in_stock_valid.is_empty() {
        in_stock_valid
    } else {
        fallback_valid
    };

    valid.sort_by(|a, b| {
        b.is_basic
            .cmp(&a.is_basic)
            .then_with(|| {
                a.price_usd
                    .partial_cmp(&b.price_usd)
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
            .then_with(|| b.stock.cmp(&a.stock))
    });

    if valid.is_empty() {
        bail!(
            "未找到满足条件的电容: {:e}F, electrolytic={}, 封装={}, 耐压>={}V",
            farads,
            prefer_electrolytic,
            package,
            min_voltage
        );
    }
    valid.truncate(limit);
    Ok(valid)
}

/// 检索电感候选列表：按封装优先级（优先 1206，最小 0805）且按最低价排序
pub fn search_inductor_candidates(
    henries: f64,
    preferred_packages: &[String],
    min_stock: i64,
    limit: usize,
) -> Result<Vec<SelectedPart>> {
    for pkg in preferred_packages {
        let url = format!(
            "{}/inductors/list.json?package={}&inductance={:e}",
            BASE_URL, pkg, henries
        );
        let Ok(resp) = get_json_with_retry::<InductorResp>(&url) else {
            continue;
        };
        let mut in_stock_valid: Vec<SelectedPart> = Vec::new();
        let mut fallback_valid: Vec<SelectedPart> = Vec::new();

        for item in resp.inductors {
            let Some(price) = item.price1 else { continue };
            if price <= 0.0 {
                continue;
            }
            let part = SelectedPart {
                lcsc_id: format!("C{}", item.lcsc),
                mfr: item.mfr.unwrap_or_default(),
                package: item.package.unwrap_or_else(|| pkg.clone()),
                description: item.description.unwrap_or_default(),
                price_usd: price,
                stock: item.stock.unwrap_or(-1),
                is_basic: item.is_basic.unwrap_or(false),
                tolerance: None,
                voltage_v: None,
            };
            if item.in_stock.unwrap_or(false) && item.stock.unwrap_or(0) >= min_stock {
                in_stock_valid.push(part);
            } else if item.stock.is_none() {
                fallback_valid.push(part);
            }
        }

        let mut valid = if !in_stock_valid.is_empty() {
            in_stock_valid
        } else {
            fallback_valid
        };

        if !valid.is_empty() {
            valid.sort_by(|a, b| {
                b.is_basic
                    .cmp(&a.is_basic)
                    .then_with(|| {
                        a.price_usd
                            .partial_cmp(&b.price_usd)
                            .unwrap_or(std::cmp::Ordering::Equal)
                    })
                    .then_with(|| b.stock.cmp(&a.stock))
            });
            valid.truncate(limit);
            return Ok(valid);
        }
    }
    bail!(
        "未找到满足条件的电感: {:e}H, 封装优先级={:?}",
        henries,
        preferred_packages
    )
}

/// 检索芯片（按指定 C 编号优先，否则按最低现货价格）
pub fn search_chip(
    query: &str,
    preferred_lcsc: Option<&str>,
    min_stock: i64,
) -> Result<SelectedPart> {
    let url = format!("{}/api/search?q={}&limit=20", BASE_URL, query);
    let resp: SearchResp = get_json_with_retry(&url)?;

    let mut valid: Vec<SelectedPart> = resp
        .components
        .into_iter()
        .filter_map(|item| {
            let stock = item.stock.unwrap_or(0);
            let price = item.price?;
            if stock < min_stock || price <= 0.0 {
                return None;
            }
            Some(SelectedPart {
                lcsc_id: format!("C{}", item.lcsc),
                mfr: item.mfr.unwrap_or_default(),
                package: item.package.unwrap_or_default(),
                description: item.description.unwrap_or_default(),
                price_usd: price,
                stock,
                is_basic: item.is_basic.unwrap_or(false),
                tolerance: None,
                voltage_v: None,
            })
        })
        .collect();

    if let Some(pref) = preferred_lcsc {
        if let Some(exact) = valid
            .iter()
            .find(|p| p.lcsc_id.eq_ignore_ascii_case(pref))
            .cloned()
        {
            return Ok(exact);
        }
        // 已明确指定 preferred_lcsc 时严格锁定该料号，交由嘉立创 CLI 绑定真实器件，禁止退化为无关搜索结果
        return Ok(SelectedPart {
            lcsc_id: pref.to_string(),
            mfr: query.to_string(),
            package: "THT/SMD".to_string(),
            description: format!("Direct LCSC part {} ({})", pref, query),
            price_usd: 0.0,
            stock: -1,
            is_basic: false,
            tolerance: None,
            voltage_v: None,
        });
    }

    valid.sort_by(|a, b| {
        a.price_usd
            .partial_cmp(&b.price_usd)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| b.stock.cmp(&a.stock))
    });

    valid
        .into_iter()
        .next()
        .with_context(|| format!("未找到芯片: query={}, preferred={:?}", query, preferred_lcsc))
}
