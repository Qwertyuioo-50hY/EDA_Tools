import React from "react";

/**
 * 定义受控网络标签集合，保证模块间仅通过强类型网络标签互联，避免拼写错误。
 */
export function defineNets<const T extends readonly string[]>(names: T) {
  const map = {} as { [K in T[number]]: `net.${K}` };
  for (const name of names) {
    (map as Record<string, string>)[name] = `net.${name}`;
  }
  return map;
}

export interface CircuitLayerProps {
  /** 层级名称，如 power / analog / mcu */
  name: string;
  children?: React.ReactNode;
}

/**
 * 顶层功能层级容器（如电源层、模拟信号层、主控层）。
 * 底层映射到 tscircuit <group>，导出时保留层级元数据。
 */
export const CircuitLayer: React.FC<CircuitLayerProps> = ({ name, children }) => {
  return <group name={`layer_${name}`}>{children}</group>;
};

export interface CircuitModuleProps {
  /** 模块名称，如 power_filter / adder / inverter_amp */
  name: string;
  /** 模块暴露或依赖的网络标签清单（用于文档化与静态契约） */
  ports?: Record<string, `net.${string}`>;
  children?: React.ReactNode;
}

/**
 * 层级内部的子模块容器。模块间通过网络标签互联，禁止直接引用其他模块内部元件引脚。
 */
export const CircuitModule: React.FC<CircuitModuleProps> = ({ name, children }) => {
  return <group name={`mod_${name}`}>{children}</group>;
};

export interface CircuitExampleModule {
  name: string;
  createBoard: () => React.ReactElement;
}
