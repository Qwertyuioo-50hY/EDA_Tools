import { defineNets } from "../../../ts/src/core/index.tsx";

export const NETS = defineNets([
  // 电源与地
  "VCC_5V",
  "VEE_N5V",
  "AGND",
  "GND",
  // 信号输入/输出
  "VIN1",
  "VIN2",
  "VMID",
  "VOUT",
  // 运放内部连接节点（模块间通过网络标签解耦）
  "U1A_IN_N",
  "U1A_IN_P",
  "U1B_IN_N",
  "U1B_IN_P",
] as const);
