import { defineNets } from "../../../ts/src/core/index.tsx";

export const NETS = defineNets([
  // 电源与地（简洁命名）
  "P12V",
  "P5V",
  "N5V",
  "AGND",
  "GND",
  // 电荷泵飞跨电容节点
  "CP_P",
  "CP_N",
  // 信号输入/输出
  "IN1",
  "IN2",
  "MID",
  "OUT",
  // 运放引脚节点
  "INA_N",
  "INA_P",
  "INB_N",
  "INB_P",
] as const);
