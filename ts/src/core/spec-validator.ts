export interface ChipSpec {
  designator: string;
  part: string;
  lcsc_id: string;
  datasheet: string;
}

export interface ModuleSpec {
  id: string;
  core_circuit: {
    description: string;
    chips: ChipSpec[];
  };
  auxiliary_circuit: {
    protection: string[];
    indicators: string[];
  };
  api: {
    inputs: string[];
    outputs: string[];
    internal_nets?: string[];
  };
  pcb_rules: {
    trace_width_mil: number;
    power_width_mil: number;
    clearance_mil: number;
    differential_pairs?: string[][];
    align_strategy?: string;
  };
  bom_rules: {
    resistor_pkg: string;
    capacitor_pkg: string;
    power_bulk_cap_type?: string;
    inductor_pkg_priority?: string[];
    require_lceda_hit?: boolean;
  };
}

export interface DesignSpec {
  project: string;
  modules: ModuleSpec[];
}

export interface SpecValidationResult {
  passed: boolean;
  errors: string[];
}

function isNonEmptyStr(v: unknown): v is string {
  return typeof v === "string" && v.trim().length > 0;
}

/**
 * Gate 0 强约束校验器：
 * 在调用 tscircuit 前校验多模块 design_spec.json，任一必填属性缺失即禁止推进。
 */
export function validateDesignSpec(spec: any): SpecValidationResult {
  const errors: string[] = [];

  if (!spec || typeof spec !== "object") {
    return { passed: false, errors: ["根节点必须是合法 JSON 对象"] };
  }
  if (!isNonEmptyStr(spec.project)) {
    errors.push("缺少必填字段: project");
  }
  if (!Array.isArray(spec.modules) || spec.modules.length === 0) {
    errors.push("缺少必填字段: modules（至少包含 1 个功能模块）");
    return { passed: false, errors };
  }

  spec.modules.forEach((m: any, idx: number) => {
    const prefix = `modules[${idx}]${isNonEmptyStr(m?.id) ? `(${m.id})` : ""}`;

    if (!isNonEmptyStr(m?.id)) {
      errors.push(`${prefix}: 缺少模块 id`);
    }

    // 1. 核心电路及其芯片与使用手册
    if (!m?.core_circuit || typeof m.core_circuit !== "object") {
      errors.push(`${prefix}: 缺少 core_circuit`);
    } else {
      if (!isNonEmptyStr(m.core_circuit.description)) {
        errors.push(`${prefix}.core_circuit: 缺少 description`);
      }
      if (!Array.isArray(m.core_circuit.chips) || m.core_circuit.chips.length === 0) {
        errors.push(`${prefix}.core_circuit: 缺少 chips（至少声明 1 颗核心芯片/器件）`);
      } else {
        m.core_circuit.chips.forEach((c: any, ci: number) => {
          const cp = `${prefix}.core_circuit.chips[${ci}]`;
          if (!isNonEmptyStr(c?.designator)) errors.push(`${cp}: 缺少 designator`);
          if (!isNonEmptyStr(c?.part)) errors.push(`${cp}: 缺少 part 型号`);
          if (!isNonEmptyStr(c?.lcsc_id)) errors.push(`${cp}: 缺少 lcsc_id（立创编号）`);
          if (!isNonEmptyStr(c?.datasheet)) errors.push(`${cp}: 缺少 datasheet（使用手册链接或路径）`);
        });
      }
    }

    // 2. 附属保护或指示电路
    if (!m?.auxiliary_circuit || typeof m.auxiliary_circuit !== "object") {
      errors.push(`${prefix}: 缺少 auxiliary_circuit（保护/指示电路）`);
    } else {
      const hasProt = Array.isArray(m.auxiliary_circuit.protection) && m.auxiliary_circuit.protection.length > 0;
      const hasInd = Array.isArray(m.auxiliary_circuit.indicators) && m.auxiliary_circuit.indicators.length > 0;
      if (!hasProt && !hasInd) {
        errors.push(`${prefix}.auxiliary_circuit: protection 与 indicators 至少需填写一项`);
      }
    }

    // 3. 模块对外 API
    if (!m?.api || typeof m.api !== "object") {
      errors.push(`${prefix}: 缺少 api（对外网络接口契约）`);
    } else {
      const hasIn = Array.isArray(m.api.inputs) && m.api.inputs.length > 0;
      const hasOut = Array.isArray(m.api.outputs) && m.api.outputs.length > 0;
      if (!hasIn && !hasOut) {
        errors.push(`${prefix}.api: inputs 与 outputs 不能同时为空`);
      }
    }

    // 4. PCB 规则
    if (!m?.pcb_rules || typeof m.pcb_rules !== "object") {
      errors.push(`${prefix}: 缺少 pcb_rules`);
    } else {
      if (typeof m.pcb_rules.trace_width_mil !== "number" || m.pcb_rules.trace_width_mil <= 0) {
        errors.push(`${prefix}.pcb_rules: 缺少合法的 trace_width_mil`);
      }
      if (typeof m.pcb_rules.power_width_mil !== "number" || m.pcb_rules.power_width_mil <= 0) {
        errors.push(`${prefix}.pcb_rules: 缺少合法的 power_width_mil`);
      }
      if (typeof m.pcb_rules.clearance_mil !== "number" || m.pcb_rules.clearance_mil <= 0) {
        errors.push(`${prefix}.pcb_rules: 缺少合法的 clearance_mil`);
      }
    }

    // 5. BOM 选型规则
    if (!m?.bom_rules || typeof m.bom_rules !== "object") {
      errors.push(`${prefix}: 缺少 bom_rules`);
    } else {
      if (!isNonEmptyStr(m.bom_rules.resistor_pkg)) {
        errors.push(`${prefix}.bom_rules: 缺少 resistor_pkg`);
      }
      if (!isNonEmptyStr(m.bom_rules.capacitor_pkg)) {
        errors.push(`${prefix}.bom_rules: 缺少 capacitor_pkg`);
      }
    }
  });

  return { passed: errors.length === 0, errors };
}
