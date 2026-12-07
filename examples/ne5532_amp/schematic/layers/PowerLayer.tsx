import React from "react";
import { CircuitLayer, CircuitModule } from "../../../../ts/src/core/index.tsx";
import { NETS } from "../nets.ts";
import params from "../../params.json";

export const PowerLayer: React.FC = () => {
  const p = params.power;
  return (
    <CircuitLayer name="power">
      {/* ±5V 电源储能与就近退耦滤波模块 */}
      <CircuitModule
        name="power_filter"
        ports={{
          vcc: NETS.VCC_5V,
          vee: NETS.VEE_N5V,
          agnd: NETS.AGND,
        }}
      >
        <capacitor name="C_BULK_POS" capacitance={p.C_bulk_pos} />
        <trace from=".C_BULK_POS > .pin1" to={NETS.VCC_5V} />
        <trace from=".C_BULK_POS > .pin2" to={NETS.AGND} />

        <capacitor name="C_DEC_POS" capacitance={p.C_dec_pos} />
        <trace from=".C_DEC_POS > .pin1" to={NETS.VCC_5V} />
        <trace from=".C_DEC_POS > .pin2" to={NETS.AGND} />

        <capacitor name="C_BULK_NEG" capacitance={p.C_bulk_neg} />
        <trace from=".C_BULK_NEG > .pin1" to={NETS.AGND} />
        <trace from=".C_BULK_NEG > .pin2" to={NETS.VEE_N5V} />

        <capacitor name="C_DEC_NEG" capacitance={p.C_dec_neg} />
        <trace from=".C_DEC_NEG > .pin1" to={NETS.AGND} />
        <trace from=".C_DEC_NEG > .pin2" to={NETS.VEE_N5V} />
      </CircuitModule>

      {/* 模拟地 AGND 与系统地 GND 单点桥接模块 */}
      <CircuitModule
        name="agnd_bridge"
        ports={{
          agnd: NETS.AGND,
          gnd: NETS.GND,
        }}
      >
        <resistor name="R_GND_BRIDGE" resistance={p.R_gnd_bridge} />
        <trace from=".R_GND_BRIDGE > .pin1" to={NETS.AGND} />
        <trace from=".R_GND_BRIDGE > .pin2" to={NETS.GND} />
      </CircuitModule>
    </CircuitLayer>
  );
};
