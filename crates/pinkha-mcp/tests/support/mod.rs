//! What the stdio tests share: a copy of the sample vault in a temporary
//! folder, and a small MCP client that drives the real binary over stdio,
//! as Claude Desktop does.

#![allow(dead_code)]

use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;

use serde_json::{Value, json};

pub const LEVAIN: &str = "3fd86dc0-0000-4980-9fd5-113652a3e16f";
pub const RECETTES: &str = "9cf40adb-cfe5-4883-b832-0b02d97529e6";
pub const LECTURES: &str = "a6bb40cb-0000-4db1-aa74-bb571c1fe1db";

pub struct TempDir(pub PathBuf);

impl TempDir {
    pub fn empty() -> Self {
        let dir = std::env::temp_dir().join(format!("pinkha-mcp-it-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).expect("temp dir");
        Self(dir)
    }

    pub fn sample_vault() -> Self {
        let dir = Self::empty();
        copy_dir(&samples(), &dir.0);
        dir
    }

    pub fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

pub fn samples() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../utilities/docs/vault-samples")
}

fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).expect("folder");
    for entry in std::fs::read_dir(from).expect("samples").flatten() {
        let target = to.join(entry.file_name());
        if entry.path().is_dir() {
            copy_dir(&entry.path(), &target);
        } else {
            std::fs::copy(entry.path(), &target).expect("copy");
        }
    }
}

/// The `pinkha-mcp` binary, started on a vault, spoken to in JSON-RPC.
pub struct McpClient {
    child: Child,
    stdin: Option<ChildStdin>,
    lines: Receiver<String>,
    next_id: u64,
    _cache: TempDir,
}

impl McpClient {
    /// Starts the server and completes the `initialize` handshake.
    pub fn start(vault: &Path, extra: &[&str]) -> Self {
        let mut client = Self::spawn(vault, extra);
        let init = client.request(
            "initialize",
            json!({
                "protocolVersion": "2025-11-25",
                "capabilities": {},
                "clientInfo": { "name": "pinkha-mcp-tests", "version": "0" }
            }),
        );
        assert_eq!(init["result"]["serverInfo"]["name"], "pinkha-mcp", "{init}");
        client.notify("notifications/initialized", json!({}));
        client
    }

    /// Starts the server without any handshake.
    pub fn spawn(vault: &Path, extra: &[&str]) -> Self {
        let cache = TempDir::empty();
        let mut child = Command::new(env!("CARGO_BIN_EXE_pinkha-mcp"))
            .arg(vault)
            .arg("--cache-dir")
            .arg(cache.path())
            .args(extra)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .expect("start pinkha-mcp");
        let stdin = child.stdin.take();
        let stdout: ChildStdout = child.stdout.take().expect("stdout");
        let (send, lines) = channel();
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                if send.send(line).is_err() {
                    break;
                }
            }
        });
        Self {
            child,
            stdin,
            lines,
            next_id: 1,
            _cache: cache,
        }
    }

    fn send(&mut self, message: &Value) {
        let stdin = self.stdin.as_mut().expect("stdin open");
        writeln!(stdin, "{message}").expect("write");
        stdin.flush().expect("flush");
    }

    pub fn notify(&mut self, method: &str, params: Value) {
        self.send(&json!({ "jsonrpc": "2.0", "method": method, "params": params }));
    }

    /// Sends a request and waits for the response with the same id. Every
    /// line on stdout must be JSON: the protocol allows nothing else there.
    pub fn request(&mut self, method: &str, params: Value) -> Value {
        let id = self.next_id;
        self.next_id += 1;
        self.send(&json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }));
        loop {
            let line = self
                .lines
                .recv_timeout(Duration::from_secs(60))
                .expect("a response in time");
            let message: Value = serde_json::from_str(&line)
                .unwrap_or_else(|e| panic!("stdout carried a non-JSON line ({e}): {line}"));
            if message["id"] == json!(id) {
                return message;
            }
        }
    }

    /// Calls a tool; gives `(structuredContent, isError, text)`.
    pub fn call(&mut self, tool: &str, arguments: Value) -> (Value, bool, String) {
        let response = self.request(
            "tools/call",
            json!({ "name": tool, "arguments": arguments }),
        );
        let result = &response["result"];
        assert!(
            response.get("error").is_none(),
            "protocol error: {response}"
        );
        let text = result["content"][0]["text"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        (
            result["structuredContent"].clone(),
            result["isError"] == json!(true),
            text,
        )
    }

    /// Calls a tool that must succeed; gives its structured output.
    pub fn ok(&mut self, tool: &str, arguments: Value) -> Value {
        let (output, is_error, text) = self.call(tool, arguments);
        assert!(!is_error, "{tool} failed: {text}");
        // The same JSON in text, for clients without structured content.
        assert_eq!(
            serde_json::from_str::<Value>(&text).expect("text is JSON"),
            output
        );
        output
    }

    pub fn tool_names(&mut self) -> Vec<String> {
        let listed = self.request("tools/list", json!({}));
        listed["result"]["tools"]
            .as_array()
            .expect("tools")
            .iter()
            .map(|t| t["name"].as_str().expect("name").to_string())
            .collect()
    }

    /// Closes stdin, as a client does to stop the server, and waits.
    pub fn shut_down(mut self) -> std::process::ExitStatus {
        drop(self.stdin.take());
        for _ in 0..100 {
            if let Some(status) = self.child.try_wait().expect("wait") {
                return status;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        let _ = self.child.kill();
        panic!("pinkha-mcp did not exit when its stdin closed");
    }
}

impl Drop for McpClient {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

pub fn titles(list: &Value) -> Vec<String> {
    list.as_array()
        .expect("list")
        .iter()
        .map(|l| l["title"].as_str().unwrap_or_default().to_string())
        .collect()
}
