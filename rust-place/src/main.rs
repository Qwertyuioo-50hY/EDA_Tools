use anyhow::{bail, Context, Result};
use rust_place::grouping::{
    filter_and_group_components, pack_blocks_near_origin, BoardComponent, BoardOutlineConfig,
    GroupingConfig,
};
use serde::Deserialize;
use std::env;
use std::fs;
use std::path::Path;

#[derive(Debug, Deserialize)]
struct BoardJson {
    components: Vec<BoardComponent>,
}

#[derive(Debug, Default, Deserialize)]
struct RulesFile {
    #[serde(default)]
    board: BoardOutlineConfig,
    #[serde(default)]
    grouping: GroupingConfig,
}

fn main() -> Result<()> {
    let args: Vec<String> = env::args().collect();
    if args.len() < 3 {
        eprintln!("用法:");
        eprintln!("  rust-place group-align <example_dir>   # 忽略地网按芯片引脚筛选分组，移至原点附近整齐排列并生成圆角板框");
        std::process::exit(1);
    }

    let example_dir = Path::new(&args[2]);
    let board: BoardJson = serde_json::from_str(
        &fs::read_to_string(example_dir.join("pcb/out/board.json"))
            .context("读取 pcb/out/board.json 失败，请先运行 rust-lceda export")?,
    )?;
    let rules: RulesFile = if example_dir.join("rules/rules.yaml").exists() {
        serde_yaml::from_str(&fs::read_to_string(example_dir.join("rules/rules.yaml"))?)?
    } else {
        RulesFile::default()
    };

    match args[1].as_str() {
        "group-align" | "optimize" => {
            let blocks = filter_and_group_components(&board.components, &rules.grouping);
            let result = pack_blocks_near_origin(blocks, &rules.board, &rules.grouping);

            let out_dir = example_dir.join("pcb/out");
            fs::create_dir_all(&out_dir)?;
            let blocks_str = serde_json::to_string_pretty(&result.macro_blocks)?;
            let placement_str = serde_json::to_string_pretty(&result)?;
            fs::write(out_dir.join("macro_blocks.json"), &blocks_str)?;
            fs::write(out_dir.join("placement.json"), &placement_str)?;
            println!("{}", placement_str);
        }
        other => bail!("未知子命令: {}", other),
    }

    Ok(())
}
