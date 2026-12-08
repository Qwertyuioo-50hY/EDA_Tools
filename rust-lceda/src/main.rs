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

fn active_session_id() -> Result<String> {
    let sess_env = run_lceda(&["session", "list"], None)?;
    let sessions: Vec<SessionInfo> = serde_json::from_value(sess_env.value)?;
    sessions
        .into_iter()
        .find(|s| s.status == "alive")
        .map(|s| s.session_id)
        .ok_or_else(|| anyhow!("未找到存活的嘉立创 EDA 会话，请先打开嘉立创 EDA 专业版"))
}

fn invoke_js(js: &str, payload: Option<&Value>, timeout_ms: &str) -> Result<Value> {
    let sid = active_session_id()?;
    let payload_str = payload.map(|v| v.to_string());
    let mut cli_args = vec![
        "invoke",
        "--session",
        &sid,
        "--code-file",
        "-",
        "--timeout",
        timeout_ms,
    ];
    if let Some(ref s) = payload_str {
        cli_args.push("--args");
        cli_args.push(s.as_str());
    }
    let env = run_lceda(&cli_args, Some(js))?;
    Ok(env.value)
}

/// 从 source.json + bom.resolved.json 构建器件放置与引脚网络映射计划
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
            bail!("BOM 料号 {} 的嘉立创 UUID 为空", lcsc_id);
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
const projUuid = await eda.dmt_Project.createProject(projectName, projectName);
if (!projUuid) throw new Error('createProject 失败: ' + projectName);
const opened = await eda.dmt_Project.openProject(projUuid);
if (!opened) throw new Error('openProject 失败: ' + projUuid);
await eda.dmt_Project.waitForReady();

const pcbUuid = await eda.dmt_Pcb.createPcb();
if (!pcbUuid) throw new Error('createPcb 失败');
await eda.dmt_Project.waitForReady();

const pcbTab = await eda.dmt_EditorControl.openDocument(pcbUuid);
if (!pcbTab) throw new Error('打开 PCB 文档失败');

const bx0 = 4000, by0 = 4000, bx1 = 5800, by1 = 5400;
let boardOutlineCreated = false;
try {
  const poly = eda.pcb_MathPolygon.createPolygon([bx0, by0, 'L', bx1, by0, bx1, by1, bx0, by1, bx0, by0]);
  if (poly) {
    await eda.pcb_PrimitivePolyline.create('', 11, poly, 10);
    boardOutlineCreated = true;
  }
} catch (_) {}

const layoutCoords = {
  C_BULK_POS:   [4350, 5150, 0],
  C_DEC_POS:    [4650, 5150, 0],
  C_BULK_NEG:   [5150, 5150, 0],
  C_DEC_NEG:    [5450, 5150, 0],
  R_GND_BRIDGE: [4900, 5150, 0],
  U1:           [4900, 4650, 0],
  R1:           [4300, 4800, 0],
  R2:           [4300, 4600, 0],
  R3:           [4550, 4700, 0],
  R_BAL1:       [4550, 4450, 0],
  R4:           [5250, 4750, 0],
  R5:           [5500, 4750, 0],
  C_COMP:       [5500, 4550, 0],
  R_BAL2:       [5250, 4450, 0],
};

const placedSummary = [];
let fallbackIdx = 0;

for (const c of components) {
  const devRef = { libraryUuid: c.library_uuid, uuid: c.device_uuid };
  const preset = layoutCoords[c.designator];
  const x = preset ? preset[0] : 4200 + (fallbackIdx % 5) * 300;
  const y = preset ? preset[1] : 4200 + Math.floor(fallbackIdx / 5) * 250;
  const rot = preset ? preset[2] : 0;
  fallbackIdx++;

  const comp = await eda.pcb_PrimitiveComponent.create(devRef, 1, x, y, rot);
  if (!comp) throw new Error('PCB 放置封装失败: ' + c.designator);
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
    x, y,
    pads_total: (pads || []).length,
    pads_bound: boundPads,
    expected_pins: Object.keys(c.pin_nets).length
  });
}

const allNets = await eda.pcb_Net.getAllNetsName();
const ratlines = await eda.pcb_Document.getRatlines();
const pcbCompIds = await eda.pcb_PrimitiveComponent.getAllPrimitiveId();
const pcbSaved = await eda.pcb_Document.save();

return {
  projectName,
  projectUuid: projUuid,
  pcbUuid,
  boardOutlineCreated,
  pcbComponentCount: Array.isArray(pcbCompIds) ? pcbCompIds.length : 0,
  netCount: Array.isArray(allNets) ? allNets.length : 0,
  nets: allNets,
  ratlineCount: ratlines?.total ?? (ratlines?.items?.length || 0),
  pcbSaved,
  placedSummary
};
"#;

const LCEDA_SYNC_PCB_JS: &str = r#"
const { components } = __CLI__.args;
const existing = (await eda.pcb_PrimitiveComponent.getAll()) || [];
const existingMap = new Map();
for (const c of existing) {
  existingMap.set(String(c.getState_Designator() || ''), c);
}

let addedCount = 0;
let updatedCount = 0;
let slot = 0;

let replacedCount = 0;

for (const c of components) {
  let comp = existingMap.get(c.designator);
  // 若已有器件的立创料号变更（如贴片电容换电解电容），自动删除旧封装并按原位置替换为新封装
  if (comp && String(comp.getState_SupplierId?.() || '') !== c.lcsc_id) {
    const ox = Number(comp.getState_X());
    const oy = Number(comp.getState_Y());
    await eda.pcb_PrimitiveComponent.delete(comp.getState_PrimitiveId());
    const devRef = { libraryUuid: c.library_uuid, uuid: c.device_uuid };
    comp = await eda.pcb_PrimitiveComponent.create(devRef, 1, ox, oy, 0);
    if (!comp) throw new Error('替换封装失败: ' + c.designator + ' (' + c.lcsc_id + ')');
    comp.setState_Designator(c.designator);
    await comp.done();
    replacedCount++;
  } else if (!comp) {
    const devRef = { libraryUuid: c.library_uuid, uuid: c.device_uuid };
    const x = 1400 + (slot % 4) * 250;
    const y = 200 + Math.floor(slot / 4) * 250;
    slot++;
    comp = await eda.pcb_PrimitiveComponent.create(devRef, 1, x, y, 0);
    if (!comp) throw new Error('增量放置封装失败: ' + c.designator + ' (' + c.lcsc_id + ')');
    comp.setState_Designator(c.designator);
    await comp.done();
    addedCount++;
  } else {
    updatedCount++;
  }

  // 刷新该器件全部焊盘的网表连接
  const pads = await eda.pcb_PrimitiveComponent.getAllPinsByPrimitiveId(comp.getState_PrimitiveId());
  for (const pad of pads || []) {
    const pNum = String(pad.getState_PadNumber());
    const netName = c.pin_nets[pNum];
    if (!netName) continue;
    pad.setState_Net(netName);
    await pad.done();
  }
}

const allNets = await eda.pcb_Net.getAllNetsName();
const ratlines = await eda.pcb_Document.getRatlines();
const pcbCompIds = await eda.pcb_PrimitiveComponent.getAllPrimitiveId();
const saved = await eda.pcb_Document.save();

return {
  addedCount,
  replacedCount,
  updatedCount,
  pcbComponentCount: Array.isArray(pcbCompIds) ? pcbCompIds.length : 0,
  netCount: Array.isArray(allNets) ? allNets.length : 0,
  nets: allNets,
  ratlineCount: ratlines?.total ?? (ratlines?.items?.length || 0),
  saved
};
"#;

const LCEDA_EXPORT_BOARD_JS: &str = r#"
const nets = (await eda.pcb_Net.getAllNetsName()) || [];
const compsRaw = (await eda.pcb_PrimitiveComponent.getAll()) || [];
const components = [];

for (const c of compsRaw) {
  const pid = c.getState_PrimitiveId();
  const padsRaw = (await eda.pcb_PrimitiveComponent.getAllPinsByPrimitiveId(pid)) || [];
  const pads = [];
  let minX = Infinity, minY = Infinity, maxX = -Infinity, maxY = -Infinity;
  for (const p of padsRaw) {
    const px = Number(p.getState_X());
    const py = Number(p.getState_Y());
    if (px < minX) minX = px;
    if (py < minY) minY = py;
    if (px > maxX) maxX = px;
    if (py > maxY) maxY = py;
    pads.push({
      pad_number: String(p.getState_PadNumber()),
      net: String(p.getState_Net() || ''),
      x: px,
      y: py
    });
  }
  const margin = 15;
  const bbox = pads.length > 0 ? {
    min_x: minX - margin,
    min_y: minY - margin,
    max_x: maxX + margin,
    max_y: maxY + margin
  } : null;

  components.push({
    designator: String(c.getState_Designator() || ''),
    x: Number(c.getState_X()),
    y: Number(c.getState_Y()),
    rotation: Number(c.getState_Rotation() || 0),
    layer: Number(c.getState_Layer() || 1),
    bbox,
    pads
  });
}

const linesRaw = (await eda.pcb_PrimitiveLine.getAll()) || [];
const tracks = [];
for (const l of linesRaw) {
  const layer = Number(l.getState_Layer() || 0);
  if (layer !== 1 && layer !== 2) continue;
  tracks.push({
    net: String(l.getState_Net() || ''),
    layer,
    x1: Number(l.getState_StartX()),
    y1: Number(l.getState_StartY()),
    x2: Number(l.getState_EndX()),
    y2: Number(l.getState_EndY()),
    width: Number(l.getState_LineWidth() || 10)
  });
}

const viasRaw = (await eda.pcb_PrimitiveVia.getAll()) || [];
const vias = viasRaw.map(v => ({
  net: String(v.getState_Net() || ''),
  x: Number(v.getState_X()),
  y: Number(v.getState_Y()),
  diameter: Number(v.getState_Diameter() || 24),
  drill: Number(v.getState_HoleDiameter() || 12)
}));

const poursRaw = (await eda.pcb_PrimitivePour.getAll()) || [];
const pours = poursRaw.map(p => ({
  net: String(p.getState_Net() || ''),
  layer: Number(p.getState_Layer() || 2),
  name: String(p.getState_PourName() || '')
}));

// 计算板框包络
let board_outline = { min_x: 4000, min_y: 4000, max_x: 5800, max_y: 5400 };
try {
  const polys = (await eda.pcb_PrimitivePolyline.getAll(undefined, 11)) || [];
  let ox0 = Infinity, oy0 = Infinity, ox1 = -Infinity, oy1 = -Infinity;
  for (const pl of polys) {
    const poly = pl.getState_Polygon();
    const src = poly?.getSource?.() || [];
    for (let i = 0; i < src.length; i++) {
      if (typeof src[i] === 'number' && typeof src[i + 1] === 'number') {
        const vx = src[i], vy = src[i + 1];
        if (vx < ox0) ox0 = vx;
        if (vy < oy0) oy0 = vy;
        if (vx > ox1) ox1 = vx;
        if (vy > oy1) oy1 = vy;
        i++;
      }
    }
  }
  if (isFinite(ox0) && isFinite(ox1)) {
    board_outline = { min_x: ox0, min_y: oy0, max_x: ox1, max_y: oy1 };
  }
} catch (_) {}

return {
  board_outline,
  nets,
  components,
  tracks,
  vias,
  pours
};
"#;

const LCEDA_APPLY_RULES_JS: &str = r#"
const { native } = __CLI__.args;
const existingClasses = (await eda.pcb_Drc.getAllNetClasses()) || [];
const appliedClasses = [];

for (const nc of native.net_classes || []) {
  try {
    await eda.pcb_Drc.deleteNetClass(nc.name);
  } catch (_) {}
  const ok = await eda.pcb_Drc.createNetClass(nc.name, nc.nets, null);
  appliedClasses.push({ name: nc.name, nets: nc.nets, created: !!ok });
}

const netClassesAfter = (await eda.pcb_Drc.getAllNetClasses()) || [];
const currentConfigName = await eda.pcb_Drc.getCurrentRuleConfigurationName();
const saved = await eda.pcb_Document.save();

return {
  currentConfigName,
  appliedClasses,
  totalNetClasses: netClassesAfter.length,
  saved
};
"#;

const LCEDA_APPLY_PLACEMENT_JS: &str = r#"
const { placements, board_outline } = __CLI__.args;
const map = new Map();
for (const p of placements || []) {
  map.set(p.designator, p);
}

try {
  await eda.pcb_Document.clearRouting();
  const oldLines = (await eda.pcb_PrimitiveLine.getAll()) || [];
  const delLineIds = oldLines
    .filter(l => { const ly = Number(l.getState_Layer()); return ly === 1 || ly === 2; })
    .map(l => l.getState_PrimitiveId());
  if (delLineIds.length > 0) await eda.pcb_PrimitiveLine.delete(delLineIds);
  const oldPours = (await eda.pcb_PrimitivePour.getAll()) || [];
  for (const op of oldPours) {
    await eda.pcb_PrimitivePour.delete(op.getState_PrimitiveId());
  }
} catch (_) {}

const comps = (await eda.pcb_PrimitiveComponent.getAll()) || [];
let moved = 0;
for (const c of comps) {
  const des = String(c.getState_Designator() || '');
  const target = map.get(des);
  if (!target) continue;
  c.setState_X(target.x);
  c.setState_Y(target.y);
  c.setState_Rotation(target.rotation || 0);
  await c.done();
  moved++;
}

// 若提供 board_outline，则删除旧板框并在左下角原点 (0,0) 绘制带小圆角的新板框（层 11）
let roundedOutlineCreated = false;
if (board_outline) {
  try {
    const oldOutlines = (await eda.pcb_PrimitivePolyline.getAll(undefined, 11)) || [];
    for (const ol of oldOutlines) {
      await eda.pcb_PrimitivePolyline.delete(ol.getState_PrimitiveId());
    }
    const x0 = Number(board_outline.origin_x || 0);
    const y0 = Number(board_outline.origin_y || 0);
    const x1 = x0 + Number(board_outline.width || 1600);
    const y1 = y0 + Number(board_outline.height || 1200);
    const r = Math.min(Number(board_outline.corner_radius_mil || 80), (x1 - x0) / 4, (y1 - y0) / 4);

    // 用分段圆弧点近似 4 个 90° 小圆角，确保闭合平滑且兼容所有版本
    const pts = [];
    const addCorner = (cx, cy, startDeg, endDeg) => {
      const steps = 6;
      for (let i = 0; i <= steps; i++) {
        const rad = (startDeg + (endDeg - startDeg) * (i / steps)) * Math.PI / 180;
        pts.push(Number((cx + r * Math.cos(rad)).toFixed(2)));
        pts.push(Number((cy + r * Math.sin(rad)).toFixed(2)));
      }
    };
    // 右下 -> 右上 -> 左上 -> 左下，最后闭合回起点
    addCorner(x1 - r, y0 + r, -90, 0);
    addCorner(x1 - r, y1 - r, 0, 90);
    addCorner(x0 + r, y1 - r, 90, 180);
    addCorner(x0 + r, y0 + r, 180, 270);
    pts.push(pts[0], pts[1]);

    const polySrc = [pts[0], pts[1], 'L', ...pts.slice(2)];
    const poly = eda.pcb_MathPolygon.createPolygon(polySrc);
    if (poly) {
      await eda.pcb_PrimitivePolyline.create('', 11, poly, 10);
      roundedOutlineCreated = true;
    }
  } catch (e) {
    roundedOutlineCreated = false;
  }
}

const saved = await eda.pcb_Document.save();
return { moved, total: comps.length, roundedOutlineCreated, board_outline, saved };
"#;

const LCEDA_ROUTE_JS: &str = r#"
const { router, preroutes } = __CLI__.args;

// 1. 清除所有旧走线与过孔（含之前锁定的预布线）
try {
  await eda.pcb_Document.clearRouting();
  const oldLines = (await eda.pcb_PrimitiveLine.getAll()) || [];
  const delIds = oldLines
    .filter(l => { const ly = Number(l.getState_Layer()); return ly === 1 || ly === 2; })
    .map(l => l.getState_PrimitiveId());
  if (delIds.length > 0) await eda.pcb_PrimitiveLine.delete(delIds);
} catch (_) {}

// 1.5 若存在特殊线预布方案（如去耦电源 20 mil 短线），先绘制并锁定
let preroutedCount = 0;
for (const seg of preroutes || []) {
  try {
    const line = await eda.pcb_PrimitiveLine.create(
      seg.net,
      seg.layer,
      seg.x1,
      seg.y1,
      seg.x2,
      seg.y2,
      seg.width,
      true
    );
    if (line) preroutedCount++;
  } catch (_) {}
}

const routeOk = await eda.pcb_Document.autoRouting();

// 2. 若配置了铺铜（如底层 AGND 地平面），动态读取实际板框（或器件包络）自动铺铜并重建铜区
let pourCreated = false;
let pourRebuilt = false;
if (router && router.pour_net && router.pour_layer) {
  const oldPours = (await eda.pcb_PrimitivePour.getAll()) || [];
  for (const op of oldPours) {
    if (op.getState_Net() === router.pour_net && Number(op.getState_Layer()) === Number(router.pour_layer)) {
      await eda.pcb_PrimitivePour.delete(op.getState_PrimitiveId());
    }
  }
  let bx0 = Infinity, by0 = Infinity, bx1 = -Infinity, by1 = -Infinity;
  try {
    const polys = (await eda.pcb_PrimitivePolyline.getAll(undefined, 11)) || [];
    for (const pl of polys) {
      const src = pl.getState_Polygon()?.getSource?.() || [];
      for (let i = 0; i < src.length; i++) {
        if (typeof src[i] === 'number' && typeof src[i + 1] === 'number') {
          if (src[i] < bx0) bx0 = src[i];
          if (src[i + 1] < by0) by0 = src[i + 1];
          if (src[i] > bx1) bx1 = src[i];
          if (src[i + 1] > by1) by1 = src[i + 1];
          i++;
        }
      }
    }
  } catch (_) {}
  if (!isFinite(bx0) || !isFinite(bx1)) {
    const comps = (await eda.pcb_PrimitiveComponent.getAll()) || [];
    for (const c of comps) {
      const cx = Number(c.getState_X()), cy = Number(c.getState_Y());
      if (cx < bx0) bx0 = cx;
      if (cy < by0) by0 = cy;
      if (cx > bx1) bx1 = cx;
      if (cy > by1) by1 = cy;
    }
    bx0 -= 120; by0 -= 120; bx1 += 120; by1 += 120;
  } else {
    bx0 += 20; by0 += 20; bx1 -= 20; by1 -= 20;
  }
  const poly = eda.pcb_MathPolygon.createPolygon([bx0, by0, 'L', bx1, by0, bx1, by1, bx0, by1, bx0, by0]);
  if (poly) {
    const pour = await eda.pcb_PrimitivePour.create(router.pour_net, router.pour_layer, poly);
    pourCreated = !!pour;
    if (pourCreated) {
      await eda.pcb_PrimitivePour.rebuildAllCopperRegions();
      pourRebuilt = true;
    }
  }
}

// 3. 保存 PCB 并运行完整 DRC 与 DFM 检查
const saved = await eda.pcb_Document.save();
const drcStrict = await eda.pcb_Drc.check(false, false, false);
let drcDetailed = null;
try {
  drcDetailed = await eda.pcb_Drc.checkDetailed({ includeGroups: true });
} catch (e) {
  drcDetailed = { error: String(e) };
}

let dfmResult = null;
try {
  const avail = await eda.pcb_Dfm.getDfmAvailability();
  if (avail) {
    dfmResult = await eda.pcb_Dfm.checkDfm();
  }
} catch (e) {
  dfmResult = { skipped: String(e) };
}

const ratlines = await eda.pcb_Document.getRatlines();
const tracks = (await eda.pcb_PrimitiveLine.getAll()) || [];
const vias = (await eda.pcb_PrimitiveVia.getAll()) || [];

return {
  preroutedCount,
  routeOk,
  pourCreated,
  pourRebuilt,
  saved,
  remainingRatlines: ratlines?.total ?? (ratlines?.items?.length || 0),
  trackCount: tracks.length,
  viaCount: vias.length,
  drcPassed: drcStrict,
  drcDetailed,
  dfmResult
};
"#;

fn main() -> Result<()> {
    let args: Vec<String> = env::args().collect();
    if args.len() < 3 {
        eprintln!("用法:");
        eprintln!("  rust-lceda build-pcb   <example_dir> [--project <name>]");
        eprintln!("  rust-lceda export      <example_dir>");
        eprintln!("  rust-lceda apply-rules <example_dir>");
        eprintln!("  rust-lceda route       <example_dir>");
        std::process::exit(1);
    }

    let example_dir = Path::new(&args[2]);
    let pcb_out = example_dir.join("pcb/out");
    fs::create_dir_all(&pcb_out)?;

    match args[1].as_str() {
        "build-pcb" => {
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

            let source_val: Value = serde_json::from_str(&fs::read_to_string(
                example_dir.join("schematic/out/source.json"),
            )?)?;
            let bom_val: Value = serde_json::from_str(&fs::read_to_string(
                example_dir.join("bom/out/bom.resolved.json"),
            )?)?;
            let plans = build_component_plans(&source_val, &bom_val)?;
            let payload = json!({ "projectName": project_name, "components": plans });
            let val = invoke_js(LCEDA_BUILD_JS, Some(&payload), "120000")?;
            let out_str = serde_json::to_string_pretty(&val)?;
            fs::write(pcb_out.join("lceda_build_report.json"), &out_str)?;
            println!("{}", out_str);
        }
        "sync-pcb" => {
            let source_val: Value = serde_json::from_str(&fs::read_to_string(
                example_dir.join("schematic/out/source.json"),
            )?)?;
            let bom_val: Value = serde_json::from_str(&fs::read_to_string(
                example_dir.join("bom/out/bom.resolved.json"),
            )?)?;
            let plans = build_component_plans(&source_val, &bom_val)?;
            let payload = json!({ "components": plans });
            let val = invoke_js(LCEDA_SYNC_PCB_JS, Some(&payload), "120000")?;
            let out_str = serde_json::to_string_pretty(&val)?;
            fs::write(pcb_out.join("lceda_sync_report.json"), &out_str)?;
            println!("{}", out_str);
        }
        "export" => {
            let val = invoke_js(LCEDA_EXPORT_BOARD_JS, None, "60000")?;
            let out_str = serde_json::to_string_pretty(&val)?;
            fs::write(pcb_out.join("board.json"), &out_str)?;
            println!(
                "已导出 board.json (components={}, tracks={}, vias={}, pours={})",
                val["components"].as_array().map(|a| a.len()).unwrap_or(0),
                val["tracks"].as_array().map(|a| a.len()).unwrap_or(0),
                val["vias"].as_array().map(|a| a.len()).unwrap_or(0),
                val["pours"].as_array().map(|a| a.len()).unwrap_or(0)
            );
        }
        "apply-rules" => {
            let rules_path = example_dir.join("rules/out/rules.native.json");
            let rules_val: Value = serde_json::from_str(
                &fs::read_to_string(&rules_path)
                    .with_context(|| format!("读取 {:?} 失败，请先运行 rust-rules compile", rules_path))?,
            )?;
            let val = invoke_js(LCEDA_APPLY_RULES_JS, Some(&rules_val), "60000")?;
            let out_str = serde_json::to_string_pretty(&val)?;
            fs::write(pcb_out.join("apply_rules_report.json"), &out_str)?;
            println!("{}", out_str);
        }
        "apply-placement" => {
            let p_path = pcb_out.join("placement.json");
            let p_val: Value = serde_json::from_str(
                &fs::read_to_string(&p_path)
                    .with_context(|| format!("读取 {:?} 失败，请先运行 rust-place optimize", p_path))?,
            )?;
            let val = invoke_js(LCEDA_APPLY_PLACEMENT_JS, Some(&p_val), "60000")?;
            let out_str = serde_json::to_string_pretty(&val)?;
            fs::write(pcb_out.join("apply_placement_report.json"), &out_str)?;
            println!("{}", out_str);
        }
        "route" => {
            let plan_path = pcb_out.join("route_plan.json");
            let rules_path = example_dir.join("rules/out/rules.native.json");
            let payload: Value = if plan_path.exists() {
                serde_json::from_str(&fs::read_to_string(&plan_path)?)?
            } else if rules_path.exists() {
                serde_json::from_str(&fs::read_to_string(&rules_path)?)?
            } else {
                json!({ "router": {}, "preroutes": [] })
            };
            let val = invoke_js(LCEDA_ROUTE_JS, Some(&payload), "300000")?;
            let out_str = serde_json::to_string_pretty(&val)?;
            fs::write(pcb_out.join("route_report.json"), &out_str)?;
            println!("{}", out_str);
        }
        other => bail!("未知子命令: {}", other),
    }

    Ok(())
}
