import fs from "node:fs";
import path from "node:path";
import { pathToFileURL } from "node:url";
import { Circuit } from "tscircuit";
import type { CircuitExampleModule } from "./core/index.tsx";

async function cmdBuild(exampleDir: string) {
  const absDir = path.resolve(exampleDir);
  const entryPath = path.join(absDir, "schematic", "index.tsx");
  if (!fs.existsSync(entryPath)) {
    throw new Error(`找不到原理图入口文件: ${entryPath}`);
  }

  const mod = (await import(pathToFileURL(entryPath).href))
    .default as CircuitExampleModule;

  const circuit = new Circuit();
  circuit.add(mod.createBoard());
  await circuit.renderUntilSettled();

  const circuitJson: any[] = circuit.getCircuitJson();
  const sourceOnly = circuitJson.filter(
    (item) => typeof item.type === "string" && item.type.startsWith("source_")
  );

  // 静态 ERC 检查（仅拦截逻辑/原理图错误，忽略未绑定物理封装的 pcb_missing_footprint_error）
  const ercErrors = circuitJson.filter(
    (item) =>
      typeof item.type === "string" &&
      item.type.includes("error") &&
      !item.type.startsWith("pcb_")
  );

  const outDir = path.join(absDir, "schematic", "out");
  fs.mkdirSync(outDir, { recursive: true });
  const circuitPath = path.join(outDir, "circuit.json");
  const sourcePath = path.join(outDir, "source.json");

  fs.writeFileSync(circuitPath, JSON.stringify(circuitJson, null, 2), "utf-8");
  fs.writeFileSync(sourcePath, JSON.stringify(sourceOnly, null, 2), "utf-8");

  console.log(
    JSON.stringify(
      {
        example: mod.name,
        total_elements: circuitJson.length,
        source_elements: sourceOnly.length,
        erc_errors: ercErrors.length,
        outputs: { circuitPath, sourcePath },
      },
      null,
      2
    )
  );

  if (ercErrors.length > 0) {
    console.error("ERC Errors:", JSON.stringify(ercErrors, null, 2));
    process.exit(2);
  }
}

const [cmd, exampleDir] = process.argv.slice(2);
if (cmd !== "build" || !exampleDir) {
  console.error("用法: bun run src/cli.ts build <example_dir>");
  process.exit(1);
}

await cmdBuild(exampleDir);
