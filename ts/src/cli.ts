import fs from "node:fs";
import path from "node:path";
import { pathToFileURL } from "node:url";
import { Circuit } from "tscircuit";
import type { CircuitExampleModule } from "./core/index.tsx";
import { validateDesignSpec } from "./core/spec-validator.ts";

function cmdValidateSpec(specPath: string) {
  const absPath = path.resolve(specPath);
  if (!fs.existsSync(absPath)) {
    console.error(JSON.stringify({ passed: false, errors: [`找不到规格文件: ${absPath}`] }, null, 2));
    process.exit(2);
  }
  const raw = JSON.parse(fs.readFileSync(absPath, "utf-8"));
  const res = validateDesignSpec(raw);
  console.log(JSON.stringify(res, null, 2));
  if (!res.passed) {
    process.exit(2);
  }
}

async function cmdBuild(exampleDir: string, strictSpec: boolean) {
  const absDir = path.resolve(exampleDir);
  const specPath = path.join(absDir, "design_spec.json");

  // Gate 0：若存在 design_spec.json 或启用 --strict-spec，则未通过校验禁止推进到 tscircuit
  if (strictSpec || fs.existsSync(specPath)) {
    if (!fs.existsSync(specPath)) {
      console.error(
        JSON.stringify(
          { passed: false, gate: "Gate0", errors: [`缺少必填前置规格文件: ${specPath}`] },
          null,
          2
        )
      );
      process.exit(2);
    }
    const specRaw = JSON.parse(fs.readFileSync(specPath, "utf-8"));
    const check = validateDesignSpec(specRaw);
    if (!check.passed) {
      console.error(
        JSON.stringify({ passed: false, gate: "Gate0", errors: check.errors }, null, 2)
      );
      process.exit(2);
    }
  }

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

const args = process.argv.slice(2);
const cmd = args[0];
const target = args[1];
const strictSpec = args.includes("--strict-spec");

if (!cmd || !target) {
  console.error("用法:");
  console.error("  bun run src/cli.ts validate-spec <design_spec.json>");
  console.error("  bun run src/cli.ts build <example_dir> [--strict-spec]");
  process.exit(1);
}

if (cmd === "validate-spec") {
  cmdValidateSpec(target);
} else if (cmd === "build") {
  await cmdBuild(target, strictSpec);
} else {
  console.error(`未知命令: ${cmd}`);
  process.exit(1);
}
