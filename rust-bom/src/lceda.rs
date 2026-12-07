use anyhow::{anyhow, bail, Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LcedaBinding {
    pub device_uuid: String,
    pub library_uuid: String,
    pub symbol_uuid: String,
    pub footprint_uuid: String,
    #[serde(default)]
    pub model_3d_uuid: Option<String>,
}

#[derive(Debug, Deserialize)]
struct CliEnvelope {
    ok: bool,
    #[serde(default)]
    value: Value,
    #[serde(default)]
    error: Option<Value>,
}

#[derive(Debug, Deserialize)]
struct SessionInfo {
    #[serde(rename = "sessionId")]
    session_id: String,
    status: String,
}

fn run_lceda(args: &[&str], stdin_data: Option<&str>) -> Result<CliEnvelope> {
    let bin = std::env::var("LCEDA_PRO_BIN")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("lceda-pro"));

    let mut cmd = Command::new(&bin);
    cmd.args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if stdin_data.is_some() {
        cmd.stdin(Stdio::piped());
    }

    let mut child = cmd
        .spawn()
        .with_context(|| format!("无法启动 lceda-pro ({:?})", bin))?;

    if let Some(input) = stdin_data {
        if let Some(mut stdin) = child.stdin.take() {
            stdin.write_all(input.as_bytes())?;
        }
    }

    let out = child.wait_with_output()?;
    let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if stdout.is_empty() {
        bail!("lceda-pro 无标准输出");
    }
    let env: CliEnvelope = serde_json::from_str(&stdout)?;
    if !env.ok {
        bail!("lceda-pro 返回错误: {:?}", env.error);
    }
    Ok(env)
}

/// 批量通过嘉立创 CLI 绑定 C 编号 -> deviceUuid / symbolUuid / footprintUuid
pub fn batch_bind_lcsc_ids(lcsc_ids: &[String]) -> Result<HashMap<String, LcedaBinding>> {
    let sess_env = run_lceda(&["session", "list"], None)?;
    let sessions: Vec<SessionInfo> = serde_json::from_value(sess_env.value)?;
    let sid = sessions
        .into_iter()
        .find(|s| s.status == "alive")
        .map(|s| s.session_id)
        .ok_or_else(|| anyhow!("无存活的嘉立创 EDA 会话"))?;

    let js = r#"
const ids = __CLI__.args.lcscIds || [];
const out = {};
for (const id of ids) {
  const item = await eda.lib_Device.getByLcscIds(id);
  if (item) {
    out[id] = {
      device_uuid: item.uuid || "",
      library_uuid: item.libraryUuid || "",
      symbol_uuid: item.symbolUuid || "",
      footprint_uuid: item.footprintUuid || "",
      model_3d_uuid: item.model3DUuid || null
    };
  }
}
return out;
"#;

    let args_str = json!({ "lcscIds": lcsc_ids }).to_string();
    let env = run_lceda(
        &[
            "invoke",
            "--session",
            &sid,
            "--code-file",
            "-",
            "--args",
            &args_str,
        ],
        Some(js),
    )?;

    let map: HashMap<String, LcedaBinding> = serde_json::from_value(env.value)?;
    Ok(map)
}
