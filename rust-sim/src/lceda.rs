use anyhow::{anyhow, bail, Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};

#[derive(Debug, Deserialize, Serialize)]
pub struct CliEnvelope {
    pub ok: bool,
    #[serde(default)]
    pub value: Value,
    #[serde(default)]
    pub logs: Vec<Value>,
    #[serde(rename = "durationMs", default)]
    pub duration_ms: Option<u64>,
    #[serde(default)]
    pub error: Option<Value>,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct SessionInfo {
    #[serde(rename = "sessionId")]
    pub session_id: String,
    pub status: String,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub path: Option<String>,
}

pub struct LcedaClient {
    bin: PathBuf,
}

impl LcedaClient {
    pub fn new() -> Self {
        let bin = std::env::var("LCEDA_PRO_BIN")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("lceda-pro"));
        Self { bin }
    }

    fn run_cli(&self, args: &[&str], stdin_data: Option<&str>) -> Result<CliEnvelope> {
        let mut cmd = Command::new(&self.bin);
        cmd.args(args)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());

        if stdin_data.is_some() {
            cmd.stdin(Stdio::piped());
        }

        let mut child = cmd
            .spawn()
            .with_context(|| format!("无法启动嘉立创 CLI ({:?})，请确认已安装并在 PATH 中", self.bin))?;

        if let Some(input) = stdin_data {
            if let Some(mut stdin) = child.stdin.take() {
                stdin.write_all(input.as_bytes())?;
            }
        }

        let output = child.wait_with_output()?;
        let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();

        if stdout.is_empty() {
            bail!(
                "lceda-pro 无标准输出 (exit={:?}, stderr={})",
                output.status.code(),
                stderr
            );
        }

        let env: CliEnvelope = serde_json::from_str(&stdout).with_context(|| {
            format!("解析 lceda-pro JSON 失败:\nstdout={}\nstderr={}", stdout, stderr)
        })?;

        if !env.ok {
            bail!("lceda-pro 返回错误: {}", env.error.unwrap_or(Value::Null));
        }
        Ok(env)
    }

    /// 探活检查本地桥接端点状态
    pub fn doctor(&self) -> Result<Value> {
        let env = self.run_cli(&["doctor"], None)?;
        Ok(env.value)
    }

    /// 列出所有编辑器会话
    pub fn list_sessions(&self) -> Result<Vec<SessionInfo>> {
        let env = self.run_cli(&["session", "list"], None)?;
        let sessions: Vec<SessionInfo> = serde_json::from_value(env.value)?;
        Ok(sessions)
    }

    /// 获取第一个存活（alive）的编辑器会话 ID
    pub fn active_session_id(&self) -> Result<String> {
        let sessions = self.list_sessions()?;
        sessions
            .into_iter()
            .find(|s| s.status == "alive")
            .map(|s| s.session_id)
            .ok_or_else(|| anyhow!("未找到存活的嘉立创 EDA 会话，请先打开嘉立创 EDA 专业版窗口"))
    }

    /// 在指定会话内执行 JS 片段（通过 stdin --code-file - 传递，规避命令行长度限制）
    pub fn invoke(&self, session_id: &str, js_code: &str, args: Option<&Value>) -> Result<Value> {
        let args_str = args.map(|v| v.to_string());
        let mut cli_args = vec!["invoke", "--session", session_id, "--code-file", "-"];
        if let Some(ref a) = args_str {
            cli_args.push("--args");
            cli_args.push(a.as_str());
        }
        let env = self.run_cli(&cli_args, Some(js_code))?;
        Ok(env.value)
    }

    /// 查询编辑器环境信息（验证 invoke 端到端链路）
    pub fn env_info(&self, session_id: &str) -> Result<Value> {
        let js = r#"
return {
  isClient: eda.sys_Environment.isClient(),
  isHalfOfflineMode: eda.sys_Environment.isHalfOfflineMode(),
  version: eda.sys_Environment.getEditorCurrentVersion()
};
"#;
        self.invoke(session_id, js, None)
    }

    /// 批量按立创 C 编号查询器件元数据（UUID / 符号 / 封装 / 属性）
    pub fn lookup_lcsc_ids(&self, session_id: &str, lcsc_ids: &[String]) -> Result<Value> {
        let js = r#"
const ids = __CLI__.args.lcscIds || [];
const results = [];
for (const id of ids) {
  const item = await eda.lib_Device.getByLcscIds(id);
  results.push({ lcscId: id, found: !!item, item: item || null });
}
return results;
"#;
        let args = json!({ "lcscIds": lcsc_ids });
        self.invoke(session_id, js, Some(&args))
    }
}
