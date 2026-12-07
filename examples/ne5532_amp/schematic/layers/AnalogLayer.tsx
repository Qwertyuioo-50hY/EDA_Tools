import React from "react";
import { CircuitLayer, CircuitModule } from "../../../../ts/src/core/index.tsx";
import { NETS } from "../nets.ts";
import params from "../../params.json";

export const AnalogLayer: React.FC = () => {
  const adder = params.adder;
  const inv = params.inverter_amp;

  return (
    <CircuitLayer name="analog">
      {/* NE5532 双运放核心芯片 U1（U1A 与 U1B 归属同一芯片，共用 Pin 4/8 电源） */}
      <CircuitModule
        name="opamp_core"
        ports={{
          vcc: NETS.VCC_5V,
          vee: NETS.VEE_N5V,
          ina_n: NETS.U1A_IN_N,
          ina_p: NETS.U1A_IN_P,
          outa: NETS.VMID,
          inb_n: NETS.U1B_IN_N,
          inb_p: NETS.U1B_IN_P,
          outb: NETS.VOUT,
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
        <trace from=".U1 > .pin1" to={NETS.VMID} />
        <trace from=".U1 > .pin2" to={NETS.U1A_IN_N} />
        <trace from=".U1 > .pin3" to={NETS.U1A_IN_P} />
        <trace from=".U1 > .pin4" to={NETS.VEE_N5V} />
        <trace from=".U1 > .pin5" to={NETS.U1B_IN_P} />
        <trace from=".U1 > .pin6" to={NETS.U1B_IN_N} />
        <trace from=".U1 > .pin7" to={NETS.VOUT} />
        <trace from=".U1 > .pin8" to={NETS.VCC_5V} />
      </CircuitModule>

      {/* 前级模块：1:1 反相加法器（U1A 外围） */}
      <CircuitModule
        name="adder"
        ports={{
          vin1: NETS.VIN1,
          vin2: NETS.VIN2,
          in_n: NETS.U1A_IN_N,
          in_p: NETS.U1A_IN_P,
          out: NETS.VMID,
          agnd: NETS.AGND,
        }}
      >
        <resistor name="R1" resistance={adder.R1} />
        <trace from=".R1 > .pin1" to={NETS.VIN1} />
        <trace from=".R1 > .pin2" to={NETS.U1A_IN_N} />

        <resistor name="R2" resistance={adder.R2} />
        <trace from=".R2 > .pin1" to={NETS.VIN2} />
        <trace from=".R2 > .pin2" to={NETS.U1A_IN_N} />

        <resistor name="R3" resistance={adder.R3} />
        <trace from=".R3 > .pin1" to={NETS.U1A_IN_N} />
        <trace from=".R3 > .pin2" to={NETS.VMID} />

        <resistor name="R_BAL1" resistance={adder.R_bal1} />
        <trace from=".R_BAL1 > .pin1" to={NETS.U1A_IN_P} />
        <trace from=".R_BAL1 > .pin2" to={NETS.AGND} />
      </CircuitModule>

      {/* 后级模块：5.1x 反相放大器（U1B 外围，两级反相后总输出同相） */}
      <CircuitModule
        name="inverter_amp"
        ports={{
          in_sig: NETS.VMID,
          in_n: NETS.U1B_IN_N,
          in_p: NETS.U1B_IN_P,
          out: NETS.VOUT,
          agnd: NETS.AGND,
        }}
      >
        <resistor name="R4" resistance={inv.R4} />
        <trace from=".R4 > .pin1" to={NETS.VMID} />
        <trace from=".R4 > .pin2" to={NETS.U1B_IN_N} />

        <resistor name="R5" resistance={inv.R5} />
        <trace from=".R5 > .pin1" to={NETS.U1B_IN_N} />
        <trace from=".R5 > .pin2" to={NETS.VOUT} />

        <capacitor name="C_COMP" capacitance={inv.C_comp} />
        <trace from=".C_COMP > .pin1" to={NETS.U1B_IN_N} />
        <trace from=".C_COMP > .pin2" to={NETS.VOUT} />

        <resistor name="R_BAL2" resistance={inv.R_bal2} />
        <trace from=".R_BAL2 > .pin1" to={NETS.U1B_IN_P} />
        <trace from=".R_BAL2 > .pin2" to={NETS.AGND} />
      </CircuitModule>
    </CircuitLayer>
  );
};
