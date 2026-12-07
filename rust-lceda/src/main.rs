use anyhow::{anyhow, bail, Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::env;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

#[derive(Debug, Deserialize)]
struct CliEnvelope {
    ok: bool,
    #[serde(default)]
    value: Value,
    #[serde(default)]
    error: Option<Value>,
}

#[derive(Debug, Deserialize)]
struct SessionInfo {
    #[serde(rename = "sessionId")]
    session_id: String,
    status: String,
}

#[derive(Debug, Serialize)]
struct ComponentPlan {
    designator: String,
    kind: String,
    value: String,
    lcsc_id: String,
    device_uuid: String,
    library_uuid: String,
    pin_nets: HashMap<String, String>,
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

fn run_lceda(args: &[&str], stdin_data: Option<&str>) -> Result<CliEnvelope> {
    let bin = env::var("LCEDA_PRO_BIN")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("lceda-pro"));

    let mut cmd = Command::new(&bin);
    cmd.args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if stdin_data.is_some() {
        cmd.stdin(Stdio::piped());
    }

    let mut child = cmd
        .spawn()
        .with_context(|| format!("无法启动 lceda-pro ({:?})", bin))?;

    if let Some(input) = stdin_data {
        if let Some(mut stdin) = child.stdin.take() {
            stdin.write_all(input.as_bytes())?;
        }
    }

    let out = child.wait_with_output()?;
    let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
    let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
    if stdout.is_empty() {
        bail!("lceda-pro 无标准输出 (stderr={})", stderr);
    }
    let env: CliEnvelope = serde_json::from_str(&stdout)
        .with_context(|| format!("解析 lceda-pro JSON 失败: {}", stdout))?;
    if !env.ok {
        bail!("lceda-pro 返回错误: {:?}", env.error);
    }
    Ok(env)
}

/// 从 source.json + bom.resolved.json 构建完整的器件放置与引脚网络映射计划
fn build_component_plans(source_val: &Value, bom_val: &Value) -> Result<Vec<ComponentPlan>> {
    let arr = source_val.as_array().context("source.json 必须是数组")?;
    let mut uf = UnionFind::new();
    let mut net_name_by_id: HashMap<String, String> = HashMap::new();
    let mut ports_by_comp: HashMap<String, Vec<&Value>> = HashMap::new();
    let mut components: Vec<&Value> = Vec::new();

    for item in arr {
        match item.get("type").and_then(|v| v.as_str()).unwrap_or("") {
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
                let mut nodes = Vec::new();
                if let Some(ps) = item.get("connected_source_port_ids").and_then(|v| v.as_array()) {
                    for p in ps {
                        if let Some(s) = p.as_str() {
                            nodes.push(format!("port:{}", s));
                        }
                    }
                }
                if let Some(ns) = item.get("connected_source_net_ids").and_then(|v| v.as_array()) {
                    for n in ns {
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

    let mut root_to_net: HashMap<String, String> = HashMap::new();
    for (nid, name) in &net_name_by_id {
        let root = uf.find(&format!("net:{}", nid));
        root_to_net.entry(root).or_insert_with(|| name.clone());
    }

    // 从 bom.resolved.json 构建 designator -> (lcsc_id, device_uuid, library_uuid, kind, value)
    let mut bom_by_des: HashMap<String, (String, String, String, String, String)> = HashMap::new();
    let bom_items = bom_val
        .get("items")
        .and_then(|v| v.as_array())
        .context("bom.resolved.json 缺少 items 数组")?;
    for bi in bom_items {
        let lcsc_id = bi.get("lcsc_id").and_then(|v| v.as_str()).unwrap_or("").to_string();
        let kind = bi.get("kind").and_then(|v| v.as_str()).unwrap_or("").to_string();
        let val = bi.get("value").and_then(|v| v.as_str()).unwrap_or("").to_string();
        let lceda = bi.get("lceda").context(format!("BOM 料号 {} 未绑定嘉立创 UUID", lcsc_id))?;
        let duuid = lceda.get("device_uuid").and_then(|v| v.as_str()).unwrap_or("").to_string();
        let luuid = lceda.get("library_uuid").and_then(|v| v.as_str()).unwrap_or("").to_string();
        if duuid.is_empty() || luuid.is_empty() {
            bail!("BOM 料号 {} 的嘉立创 device_uuid/library_uuid 为空", lcsc_id);
        }
        if let Some(des_arr) = bi.get("designators").and_then(|v| v.as_array()) {
            for d in des_arr {
                if let Some(ds) = d.as_str() {
                    bom_by_des.insert(
                        ds.to_string(),
                        (lcsc_id.clone(), duuid.clone(), luuid.clone(), kind.clone(), val.clone()),
                    );
                }
            }
        }
    }

    let mut plans = Vec::new();
    let mut anon_idx = 1usize;

    for comp in components {
        let cid = comp.get("source_component_id").and_then(|v| v.as_str()).unwrap_or("");
        let des = comp.get("name").and_then(|v| v.as_str()).unwrap_or(cid).to_string();
        let (lcsc_id, device_uuid, library_uuid, kind, value) = bom_by_des
            .get(&des)
            .cloned()
            .with_context(|| format!("器件 {} 在 bom.resolved.json 中未找到绑定信息", des))?;

        let mut pin_nets = HashMap::new();
        if let Some(cports) = ports_by_comp.get(cid) {
            for p in cports {
                let pin_num = p.get("pin_number").and_then(|v| v.as_i64()).unwrap_or(0);
                let pid = p.get("source_port_id").and_then(|v| v.as_str()).unwrap_or("");
                if pin_num > 0 && !pid.is_empty() {
                    let root = uf.find(&format!("port:{}", pid));
                    let net_name = root_to_net.entry(root).or_insert_with(|| {
                        let n = format!("NET_{}", anon_idx);
                        anon_idx += 1;
                        n
                    });
                    pin_nets.insert(pin_num.to_string(), net_name.clone());
                }
            }
        }

        plans.push(ComponentPlan {
            designator: des,
            kind,
            value,
            lcsc_id,
            device_uuid,
            library_uuid,
            pin_nets,
        });
    }

    Ok(plans)
}

const LCEDA_BUILD_JS: &str = r#"
const { projectName, components } = __CLI__.args;

// 1. 创建并打开新工程
const projUuid = await eda.dmt_Project.createProject(projectName, projectName);
if (!projUuid) throw new Error('createProject 失败: ' + projectName);
const opened = await eda.dmt_Project.openProject(projUuid);
if (!opened) throw new Error('openProject 失败: ' + projUuid);
await eda.dmt_Project.waitForReady();

// 2. 直接创建并打开 PCB 文档（完全跳过原理图）
const pcbUuid = await eda.dmt_Pcb.createPcb();
if (!pcbUuid) throw new Error('createPcb 失败');
await eda.dmt_Project.waitForReady();

const pcbTab = await eda.dmt_EditorControl.openDocument(pcbUuid);
if (!pcbTab) throw new Error('打开 PCB 文档失败');

// 3. 绘制规整矩形板框 (45mm x 35mm ≈ 1800 x 1400 mil，层 11 = BOARD_OUTLINE)
const bx0 = 4000, by0 = 4000, bx1 = 5800, by1 = 5400;
let boardOutlineCreated = false;
try {
  const poly = eda.pcb_MathPolygon.createPolygon([bx0, by0, 'L', bx1, by0, bx1, by1, bx0, by1, bx0, by0]);
  if (poly) {
    await eda.pcb_PrimitivePolyline.create('', 11, poly, 10);
    boardOutlineCreated = true;
  }
} catch (_) {
  boardOutlineCreated = false;
}

// 按功能模块分区预排初始坐标（单位: mil），方便在嘉立创内一眼看清模块结构
const layoutCoords = {
  // 上方电源滤波区
  C_BULK_POS:   [4350, 5150, 0],
  C_DEC_POS:    [4650, 5150, 0],
  C_BULK_NEG:   [5150, 5150, 0],
  C_DEC_NEG:    [5450, 5150, 0],
  R_GND_BRIDGE: [4900, 5150, 0],
  // 中央双运放核心
  U1:           [4900, 4650, 0],
  // 左侧前级反相加法器区
  R1:           [4300, 4800, 0],
  R2:           [4300, 4600, 0],
  R3:           [4550, 4700, 0],
  R_BAL1:       [4550, 4450, 0],
  // 右侧后级反相放大器区
  R4:           [5250, 4750, 0],
  R5:           [5500, 4750, 0],
  C_COMP:       [5500, 4550, 0],
  R_BAL2:       [5250, 4450, 0],
};

// 4. 直接放置全部嘉立创原生封装，并将逻辑网表直接写入每个焊盘
const placedSummary = [];
let fallbackIdx = 0;

for (const c of components) {
  const devRef = { libraryUuid: c.library_uuid, uuid: c.device_uuid };
  const preset = layoutCoords[c.designator];
  const x = preset ? preset[0] : 4200 + (fallbackIdx % 5) * 300;
  const y = preset ? preset[1] : 4200 + Math.floor(fallbackIdx / 5) * 250;
  const rot = preset ? preset[2] : 0;
  fallbackIdx++;

  // layer = 1 (EPCB_LayerId.TOP)
  const comp = await eda.pcb_PrimitiveComponent.create(devRef, 1, x, y, rot);
  if (!comp) throw new Error('PCB 放置封装失败: ' + c.designator + ' (' + c.lcsc_id + ')');
  comp.setState_Designator(c.designator);
  await comp.done();

  const pads = await eda.pcb_PrimitiveComponent.getAllPinsByPrimitiveId(comp.getState_PrimitiveId());
  let boundPads = 0;
  for (const pad of pads || []) {
    const pNum = String(pad.getState_PadNumber());
    const netName = c.pin_nets[pNum];
    if (!netName) continue;
    pad.setState_Net(netName);
    await pad.done();
    boundPads++;
  }

  placedSummary.push({
    designator: c.designator,
    lcsc_id: c.lcsc_id,
    x,
    y,
    pads_total: (pads || []).length,
    pads_bound: boundPads,
    expected_pins: Object.keys(c.pin_nets).length
  });
}

// 5. 获取网络列表、飞线与 PCB DRC 检查，并保存 PCB
const allNets = await eda.pcb_Net.getAllNetsName();
const ratlines = await eda.pcb_Document.getRatlines();
const pcbCompIds = await eda.pcb_PrimitiveComponent.getAllPrimitiveId();
const pcbDrcPassed = await eda.pcb_Drc.check(false, false, false);
const pcbSaved = await eda.pcb_Document.save();

return {
  projectName,
  projectUuid: projUuid,
  pcbUuid,
  boardOutlineCreated,
  pcbComponentCount: Array.isArray(pcbCompIds) ? pcbCompIds.length : 0,
  netCount: Array.isArray(allNets) ? allNets.length : 0,
  nets: allNets,
  ratlinesInfo: ratlines,
  pcbDrcPassed,
  pcbSaved,
  placedSummary
};
"#;

fn main() -> Result<()> {
    let args: Vec<String> = env::args().collect();
    if args.len() < 3 || args[1] != "build-pcb" {
        eprintln!("用法:");
        eprintln!("  rust-lceda build-pcb <example_dir> [--project <project_name>]");
        std::process::exit(1);
    }

    let example_dir = Path::new(&args[2]);
    let default_name = example_dir
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("eda_project");
    let ts = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)?
        .as_secs();
    let project_name = args
        .windows(2)
        .find(|w| w[0] == "--project")
        .map(|w| w[1].clone())
        .unwrap_or_else(|| format!("{}_{}", default_name, ts % 100000));

    let source_path = example_dir.join("schematic/out/source.json");
    let bom_path = example_dir.join("bom/out/bom.resolved.json");

    let source_val: Value = serde_json::from_str(
        &fs::read_to_string(&source_path)
            .with_context(|| format!("读取 {:?} 失败", source_path))?,
    )?;
    let bom_val: Value = serde_json::from_str(
        &fs::read_to_string(&bom_path)
            .with_context(|| format!("读取 {:?} 失败", bom_path))?,
    )?;

    let plans = build_component_plans(&source_val, &bom_val)?;

    // 获取存活的嘉立创 EDA 会话
    let sess_env = run_lceda(&["session", "list"], None)?;
    let sessions: Vec<SessionInfo> = serde_json::from_value(sess_env.value)?;
    let sid = sessions
        .into_iter()
        .find(|s| s.status == "alive")
        .map(|s| s.session_id)
        .ok_or_else(|| anyhow!("未找到存活的嘉立创 EDA 会话，请先打开嘉立创 EDA 专业版"))?;

    let payload = json!({
        "projectName": project_name,
        "components": plans,
    })
    .to_string();

    let env = run_lceda(
        &[
            "invoke",
            "--session",
            &sid,
            "--code-file",
            "-",
            "--args",
            &payload,
            "--timeout",
            "120000",
        ],
        Some(LCEDA_BUILD_JS),
    )?;

    let out_dir = example_dir.join("pcb/out");
    fs::create_dir_all(&out_dir)?;
    let report_path = out_dir.join("lceda_build_report.json");
    let report_str = serde_json::to_string_pretty(&env.value)?;
    fs::write(&report_path, &report_str)?;
    println!("{}", report_str);

    Ok(())
}
