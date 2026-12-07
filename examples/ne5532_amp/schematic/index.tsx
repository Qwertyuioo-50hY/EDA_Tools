import React from "react";
import type { CircuitExampleModule } from "../../../ts/src/core/index.tsx";
import { PowerLayer } from "./layers/PowerLayer.tsx";
import { AnalogLayer } from "./layers/AnalogLayer.tsx";

const example: CircuitExampleModule = {
  name: "ne5532_amp",
  createBoard: () => (
    <board routingDisabled>
      <PowerLayer />
      <AnalogLayer />
    </board>
  ),
};

export default example;
