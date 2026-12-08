import React from "react";
import { CircuitLayer, CircuitModule } from "../../../../ts/src/core/index.tsx";
import { NETS } from "../nets.ts";
import params from "../../params.json";

export const AnalogLayer: React.FC = () => {
  const adder = params.adder;
  const inv = params.inverter_amp;

  return (
    <CircuitLayer name="analog">
      {/* NE5532 双运放核心芯片 U1 */}
      <CircuitModule
        name="opamp_core"
        ports={{
          p5v: NETS.P5V,
          n5v: NETS.N5V,
          ina_n: NETS.INA_N,
          ina_p: NETS.INA_P,
          outa: NETS.MID,
          inb_n: NETS.INB_N,
          inb_p: NETS.INB_P,
          outb: NETS.OUT,
        }}
      >
        <chip
          name="U1"
          manufacturerPartNumber="NE5532"
          pinLabels={{
            pin1: "OUTA",
            pin2: "INA_N",
            pin3: "INA_P",
            pin4: "VEE",
            pin5: "INB_P",
            pin6: "INB_N",
            pin7: "OUTB",
            pin8: "VCC",
          }}
        />
        <trace from=".U1 > .pin1" to={NETS.MID} />
        <trace from=".U1 > .pin2" to={NETS.INA_N} />
        <trace from=".U1 > .pin3" to={NETS.INA_P} />
        <trace from=".U1 > .pin4" to={NETS.N5V} />
        <trace from=".U1 > .pin5" to={NETS.INB_P} />
        <trace from=".U1 > .pin6" to={NETS.INB_N} />
        <trace from=".U1 > .pin7" to={NETS.OUT} />
        <trace from=".U1 > .pin8" to={NETS.P5V} />
      </CircuitModule>

      {/* 前级模块：1:1 反相加法器 */}
      <CircuitModule
        name="adder"
        ports={{
          in1: NETS.IN1,
          in2: NETS.IN2,
          in_n: NETS.INA_N,
          in_p: NETS.INA_P,
          out: NETS.MID,
          agnd: NETS.AGND,
        }}
      >
        <resistor name="R1" resistance={adder.R1} />
        <trace from=".R1 > .pin1" to={NETS.IN1} />
        <trace from=".R1 > .pin2" to={NETS.INA_N} />

        <resistor name="R2" resistance={adder.R2} />
        <trace from=".R2 > .pin1" to={NETS.IN2} />
        <trace from=".R2 > .pin2" to={NETS.INA_N} />

        <resistor name="R3" resistance={adder.R3} />
        <trace from=".R3 > .pin1" to={NETS.INA_N} />
        <trace from=".R3 > .pin2" to={NETS.MID} />

        <resistor name="R_BAL1" resistance={adder.R_bal1} />
        <trace from=".R_BAL1 > .pin1" to={NETS.INA_P} />
        <trace from=".R_BAL1 > .pin2" to={NETS.AGND} />
      </CircuitModule>

      {/* 后级模块：5.1x 反相放大器 */}
      <CircuitModule
        name="inverter_amp"
        ports={{
          in_sig: NETS.MID,
          in_n: NETS.INB_N,
          in_p: NETS.INB_P,
          out: NETS.OUT,
          agnd: NETS.AGND,
        }}
      >
        <resistor name="R4" resistance={inv.R4} />
        <trace from=".R4 > .pin1" to={NETS.MID} />
        <trace from=".R4 > .pin2" to={NETS.INB_N} />

        <resistor name="R5" resistance={inv.R5} />
        <trace from=".R5 > .pin1" to={NETS.INB_N} />
        <trace from=".R5 > .pin2" to={NETS.OUT} />

        <capacitor name="C_COMP" capacitance={inv.C_comp} />
        <trace from=".C_COMP > .pin1" to={NETS.INB_N} />
        <trace from=".C_COMP > .pin2" to={NETS.OUT} />

        <resistor name="R_BAL2" resistance={inv.R_bal2} />
        <trace from=".R_BAL2 > .pin1" to={NETS.INB_P} />
        <trace from=".R_BAL2 > .pin2" to={NETS.AGND} />
      </CircuitModule>
    </CircuitLayer>
  );
};
