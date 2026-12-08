import React from "react";
import { CircuitLayer, CircuitModule } from "../../../../ts/src/core/index.tsx";
import { NETS } from "../nets.ts";
import params from "../../params.json";

export const PowerLayer: React.FC = () => {
  const pg = params.power_gen;
  const p = params.power;
  return (
    <CircuitLayer name="power">
      {/* 1. DC 12V 电源输入与入口滤波模块 */}
      <CircuitModule
        name="dc_input"
        ports={{
          p12v: NETS.P12V,
          gnd: NETS.GND,
        }}
      >
        <chip
          name="J1"
          manufacturerPartNumber="DC-005-5A-2.0"
          pinLabels={{
            pin1: "VIN",
            pin2: "GND",
            pin3: "SHUNT",
          }}
        />
        <trace from=".J1 > .pin1" to={NETS.P12V} />
        <trace from=".J1 > .pin2" to={NETS.GND} />
        <trace from=".J1 > .pin3" to={NETS.GND} />

        <capacitor name="C_IN_12V" capacitance={pg.C_in_12v} />
        <trace from=".C_IN_12V > .pin1" to={NETS.P12V} />
        <trace from=".C_IN_12V > .pin2" to={NETS.GND} />

        <capacitor name="C_IN_DEC" capacitance={pg.C_in_dec} />
        <trace from=".C_IN_DEC > .pin1" to={NETS.P12V} />
        <trace from=".C_IN_DEC > .pin2" to={NETS.GND} />
      </CircuitModule>

      {/* 2. LM7805 线性稳压模块（+12V -> +5V） */}
      <CircuitModule
        name="ldo_7805"
        ports={{
          p12v: NETS.P12V,
          p5v: NETS.P5V,
          gnd: NETS.GND,
        }}
      >
        <chip
          name="U2"
          manufacturerPartNumber="L7805CDT"
          pinLabels={{
            pin1: "IN",
            pin2: "GND",
            pin3: "OUT",
          }}
        />
        <trace from=".U2 > .pin1" to={NETS.P12V} />
        <trace from=".U2 > .pin2" to={NETS.GND} />
        <trace from=".U2 > .pin3" to={NETS.P5V} />

        <capacitor name="C_5V_OUT" capacitance={pg.C_5v_out} />
        <trace from=".C_5V_OUT > .pin1" to={NETS.P5V} />
        <trace from=".C_5V_OUT > .pin2" to={NETS.GND} />
      </CircuitModule>

      {/* 3. TC7660 电荷泵反相模块（+5V -> -5V） */}
      <CircuitModule
        name="charge_pump_7660"
        ports={{
          p5v: NETS.P5V,
          n5v: NETS.N5V,
          gnd: NETS.GND,
          cp_p: NETS.CP_P,
          cp_n: NETS.CP_N,
        }}
      >
        <chip
          name="U3"
          manufacturerPartNumber="TC7660EOA713"
          pinLabels={{
            pin1: "NC",
            pin2: "CAP_P",
            pin3: "GND",
            pin4: "CAP_N",
            pin5: "VOUT",
            pin6: "LV",
            pin7: "OSC",
            pin8: "V_PLUS",
          }}
        />
        <trace from=".U3 > .pin2" to={NETS.CP_P} />
        <trace from=".U3 > .pin3" to={NETS.GND} />
        <trace from=".U3 > .pin4" to={NETS.CP_N} />
        <trace from=".U3 > .pin5" to={NETS.N5V} />
        <trace from=".U3 > .pin8" to={NETS.P5V} />

        <capacitor name="C_PUMP" capacitance={pg.C_pump} />
        <trace from=".C_PUMP > .pin1" to={NETS.CP_P} />
        <trace from=".C_PUMP > .pin2" to={NETS.CP_N} />

        <capacitor name="C_N5V_OUT" capacitance={pg.C_n5v_out} />
        <trace from=".C_N5V_OUT > .pin1" to={NETS.GND} />
        <trace from=".C_N5V_OUT > .pin2" to={NETS.N5V} />
      </CircuitModule>

      {/* 4. NE5532 模拟电源就近多级退耦滤波模块 */}
      <CircuitModule
        name="power_filter"
        ports={{
          p5v: NETS.P5V,
          n5v: NETS.N5V,
          agnd: NETS.AGND,
        }}
      >
        <capacitor name="C_BULK_POS" capacitance={p.C_bulk_pos} />
        <trace from=".C_BULK_POS > .pin1" to={NETS.P5V} />
        <trace from=".C_BULK_POS > .pin2" to={NETS.AGND} />

        <capacitor name="C_DEC_POS" capacitance={p.C_dec_pos} />
        <trace from=".C_DEC_POS > .pin1" to={NETS.P5V} />
        <trace from=".C_DEC_POS > .pin2" to={NETS.AGND} />

        <capacitor name="C_BULK_NEG" capacitance={p.C_bulk_neg} />
        <trace from=".C_BULK_NEG > .pin1" to={NETS.AGND} />
        <trace from=".C_BULK_NEG > .pin2" to={NETS.N5V} />

        <capacitor name="C_DEC_NEG" capacitance={p.C_dec_neg} />
        <trace from=".C_DEC_NEG > .pin1" to={NETS.AGND} />
        <trace from=".C_DEC_NEG > .pin2" to={NETS.N5V} />
      </CircuitModule>

      {/* 5. 模拟地 AGND 与系统地 GND 单点桥接模块 */}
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
