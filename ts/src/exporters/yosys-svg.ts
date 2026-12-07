import fs from "node:fs";
import path from "node:path";
import { execFileSync } from "node:child_process";

interface CircuitElement {
  type: string;
  [key: string]: any;
}

/**
 * 将 Circuit JSON (或已过滤的 source_* 数组) 转换为 Yosys JSON
 */
export function circuitJsonToYosys(
  circuitJson: CircuitElement[],
  moduleName = "top"
) {
  const sourceItems = circuitJson.filter(
    (e) => typeof e.type === "string" && e.type.startsWith("source_")
  );

  const components = sourceItems.filter((e) => e.type === "source_component");
  const ports = sourceItems.filter((e) => e.type === "source_port");
  const nets = sourceItems.filter((e) => e.type === "source_net");
  const traces = sourceItems.filter((e) => e.type === "source_trace");

  // 建立 net_id -> net_name
  const netNameById = new Map<string, string>();
  for (const n of nets) {
    if (n.source_net_id && n.name) {
      netNameById.set(n.source_net_id, n.name);
    }
  }

  // 并查集 / 映射：把相连的 source_port_id 和 source_net_id 合并为同一个逻辑网络
  const parent = new Map<string, string>();
  const find = (x: string): string => {
    if (!parent.has(x)) parent.set(x, x);
    let r = x;
    while (parent.get(r) !== r) r = parent.get(r)!;
    let cur = x;
    while (cur !== r) {
      const next = parent.get(cur)!;
      parent.set(cur, r);
      cur = next;
    }
    return r;
  };
  const unite = (a: string, b: string) => {
    const ra = find(a);
    const rb = find(b);
    if (ra !== rb) parent.set(ra, rb);
  };

  for (const t of traces) {
    const portIds: string[] = t.connected_source_port_ids ?? [];
    const netIds: string[] = t.connected_source_net_ids ?? [];
    const allNodes = [
      ...portIds.map((id) => `port:${id}`),
      ...netIds.map((id) => `net:${id}`),
    ];
    for (let i = 1; i < allNodes.length; i++) {
      unite(allNodes[0], allNodes[i]);
    }
  }

  // 为每个连通分量分配整数 bit ID（Yosys 要求从 2 开始）及友好名称
  const rootToBit = new Map<string, number>();
  const rootToName = new Map<string, string>();
  let nextBit = 2;

  for (const [netId, name] of netNameById.entries()) {
    const root = find(`net:${netId}`);
    if (!rootToName.has(root)) {
      rootToName.set(root, name);
    }
  }

  const getBit = (nodeKey: string): number => {
    const root = find(nodeKey);
    if (!rootToBit.has(root)) {
      rootToBit.set(root, nextBit++);
    }
    return rootToBit.get(root)!;
  };

  // 按器件分组端口
  const portsByComp = new Map<string, CircuitElement[]>();
  for (const p of ports) {
    const cid = p.source_component_id;
    if (!cid) continue;
    if (!portsByComp.has(cid)) portsByComp.set(cid, []);
    portsByComp.get(cid)!.push(p);
  }

  // 顶层端口（暴露主要电源/输入/输出网络，使图面左右有清晰的入口/出口）
  const topPorts: Record<string, { direction: string; bits: number[] }> = {};
  const inputHints = new Set(["VIN1", "VIN2", "VCC_5V", "VEE_N5V", "GND", "AGND"]);
  const outputHints = new Set(["VOUT"]);

  for (const [netId, name] of netNameById.entries()) {
    const bit = getBit(`net:${netId}`);
    if (inputHints.has(name)) {
      topPorts[name] = { direction: "input", bits: [bit] };
    } else if (outputHints.has(name)) {
      topPorts[name] = { direction: "output", bits: [bit] };
    }
  }

  // 转换器件为 Yosys cells
  const cells: Record<string, any> = {};
  for (const comp of components) {
    const name: string = comp.name || comp.source_component_id;
    const compPorts = portsByComp.get(comp.source_component_id) ?? [];
    const ftype: string = comp.ftype || "";

    if (ftype === "simple_resistor" && compPorts.length >= 2) {
      const p1 = compPorts.find((p) => p.pin_number === 1) ?? compPorts[0];
      const p2 = compPorts.find((p) => p.pin_number === 2) ?? compPorts[1];
      const val = comp.display_resistance || (comp.resistance ? `${comp.resistance}Ω` : "");
      cells[`${name} (${val})`] = {
        type: "r_h",
        port_directions: { A: "input", B: "output" },
        connections: {
          A: [getBit(`port:${p1.source_port_id}`)],
          B: [getBit(`port:${p2.source_port_id}`)],
        },
      };
    } else if (ftype === "simple_capacitor" && compPorts.length >= 2) {
      const p1 = compPorts.find((p) => p.pin_number === 1) ?? compPorts[0];
      const p2 = compPorts.find((p) => p.pin_number === 2) ?? compPorts[1];
      const val = comp.display_capacitance || (comp.capacitance ? `${comp.capacitance}F` : "");
      cells[`${name} (${val})`] = {
        type: "c_h",
        port_directions: { A: "input", B: "output" },
        connections: {
          A: [getBit(`port:${p1.source_port_id}`)],
          B: [getBit(`port:${p2.source_port_id}`)],
        },
      };
    } else {
      // 通用 IC / 芯片（保留全部引脚名称与方向）
      const port_directions: Record<string, string> = {};
      const connections: Record<string, number[]> = {};
      const sorted = [...compPorts].sort(
        (a, b) => (a.pin_number ?? 0) - (b.pin_number ?? 0)
      );
      for (const p of sorted) {
        const label: string = p.name || `pin${p.pin_number}`;
        const isOut = /OUT/i.test(label);
        port_directions[label] = isOut ? "output" : "input";
        connections[label] = [getBit(`port:${p.source_port_id}`)];
      }
      const mpn = comp.manufacturer_part_number ? ` ${comp.manufacturer_part_number}` : "";
      cells[`${name}${mpn}`] = {
        type: `$${comp.manufacturer_part_number || "IC"}`,
        port_directions,
        connections,
      };
    }
  }

  // 网络名称表
  const netnames: Record<string, { hide_name: number; bits: number[] }> = {};
  for (const [root, bit] of rootToBit.entries()) {
    const nName = rootToName.get(root) || `N_${bit}`;
    netnames[nName] = { hide_name: 0, bits: [bit] };
  }

  return {
    creator: "EDA_Tools CircuitJSON->Yosys Exporter",
    modules: {
      [moduleName]: {
        ports: topPorts,
        cells,
        netnames,
      },
    },
  };
}

/**
 * 渲染 Yosys JSON 为 SVG 并附带一个浏览器预览 HTML
 */
export async function renderYosysToSvg(
  yosysJsonPath: string,
  moduleName: string,
  outSvgPath: string,
  outHtmlPath: string
) {
  const skinPath = path.resolve(
    import.meta.dir,
    "../../node_modules/netlistsvg/lib/analog.svg"
  );
  const netlistsvgBin = path.resolve(
    import.meta.dir,
    "../../node_modules/netlistsvg/bin/netlistsvg.js"
  );

  fs.mkdirSync(path.dirname(outSvgPath), { recursive: true });
  execFileSync("node", [netlistsvgBin, yosysJsonPath, "--skin", skinPath, "-o", outSvgPath], {
    stdio: "inherit",
  });

  const svg = fs.readFileSync(outSvgPath, "utf-8");

  const html = `<!doctype html>
<html lang="zh-CN">
<head>
  <meta charset="utf-8" />
  <title>原理图预览 - ${moduleName}</title>
  <style>
    body { margin: 0; background: #fafafa; font-family: system-ui, sans-serif; display: flex; flex-direction: column; height: 100vh; }
    header { padding: 10px 16px; background: #1e293b; color: #f8fafc; font-size: 14px; display: flex; justify-content: space-between; }
    main { flex: 1; overflow: auto; display: flex; align-items: center; justify-content: center; padding: 24px; }
    svg { background: #fff; border: 1px solid #cbd5e1; border-radius: 8px; box-shadow: 0 2px 10px rgba(0,0,0,.06); max-width: 100%; height: auto; }
  </style>
</head>
<body>
  <header>
    <span>EDA_Tools 原理图人工核验视图 (Yosys JSON + netlistsvg)</span>
    <span>模块: ${moduleName}</span>
  </header>
  <main>${svg}</main>
</body>
</html>`;
  fs.writeFileSync(outHtmlPath, html, "utf-8");
}
