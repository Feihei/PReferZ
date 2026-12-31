//! `--mcp` stdio 端到端集成测试：拉起 `preferz-cli --mcp` 子进程，
//! 按真实客户端行为走一遍双栈协议（旧栈握手 → 工具调用 → undo/redo；
//! 新栈 discover → _meta 校验 → -32022 拒绝）。
//!
//! 另覆盖代理桥（GUI 内嵌监听）：
//! - 假 GUI（本地 TCP + token 验活）→ `--mcp` 进入纯转发模式；
//! - 握手文件缺失 / 端口不可达 → 降级 headless。
//!
//! 所有 headless 测试用 `PREFERZ_MCP_ENDPOINT` 指向不存在的路径强制降级，
//! 与开发机上真实运行的 GUI 实例隔离。

use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};

use serde_json::{json, Value};

/// 强制 headless 的隔离环境变量：指向一个必定不存在的文件。
fn isolated_endpoint_env() -> String {
    std::env::temp_dir()
        .join(format!(
            "preferz-cli-no-such-endpoint-{}-{}.json",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ))
        .to_string_lossy()
        .into_owned()
}

struct McpProc {
    child: Child,
    reader: BufReader<std::process::ChildStdout>,
}

impl McpProc {
    /// spawn 并注入 `PREFERZ_MCP_ENDPOINT`（None = 隔离到不存在的路径，
    /// 保证 headless 降级，不受开发机上真实 GUI 影响）。
    fn spawn_env(args: &[&str], endpoint: Option<String>) -> Self {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_preferz"));
        cmd.args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        match endpoint {
            Some(p) => cmd.env("PREFERZ_MCP_ENDPOINT", p),
            None => cmd.env("PREFERZ_MCP_ENDPOINT", isolated_endpoint_env()),
        };
        let mut child = cmd.spawn().expect("spawn preferz-cli --mcp");
        let reader = BufReader::new(child.stdout.take().expect("stdout piped"));
        Self { child, reader }
    }

    fn spawn(args: &[&str]) -> Self {
        Self::spawn_env(args, None)
    }

    fn send(&mut self, v: &Value) {
        let stdin = self.child.stdin.as_mut().expect("stdin piped");
        writeln!(stdin, "{v}").expect("write request");
        stdin.flush().expect("flush request");
    }

    fn send_raw(&mut self, line: &str) {
        let stdin = self.child.stdin.as_mut().expect("stdin piped");
        writeln!(stdin, "{line}").expect("write raw request");
        stdin.flush().expect("flush raw request");
    }

    fn read(&mut self) -> Value {
        let mut line = String::new();
        let n = self
            .reader
            .read_line(&mut line)
            .expect("read response line");
        assert!(n > 0, "server closed stdout before responding");
        serde_json::from_str(&line).expect("response is valid JSON")
    }

    fn close_stdin(&mut self) {
        self.child.stdin.take().expect("stdin piped");
    }
}

impl Drop for McpProc {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn rpc(id: i64, method: &str, params: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params })
}

fn error_code(resp: &Value) -> i64 {
    resp["error"]["code"]
        .as_i64()
        .unwrap_or_else(|| panic!("error frame: {resp}"))
}

#[test]
fn legacy_stack_full_session() {
    let mut p = McpProc::spawn(&["--mcp"]);

    // 1) 旧栈握手
    p.send(&rpc(
        1,
        "initialize",
        json!({"protocolVersion": "2025-06-18"}),
    ));
    let resp = p.read();
    assert_eq!(resp["id"], 1);
    assert_eq!(resp["result"]["protocolVersion"], "2025-06-18");
    assert_eq!(resp["result"]["serverInfo"]["name"], "preferz");
    assert!(resp["result"]["capabilities"]["tools"].is_object());

    // 2) notifications/initialized：不回包。下一个响应必须是 ping 的，
    //    借此隐式验证通知被静默消费。
    p.send(&json!({"jsonrpc": "2.0", "method": "notifications/initialized"}));
    p.send(&rpc(2, "ping", json!({})));
    let resp = p.read();
    assert_eq!(resp["id"], 2);
    // 旧栈 ping 无业务字段，但统一附带结果 _meta（serverInfo SHOULD 项）
    let result = resp["result"].as_object().expect("ping result object");
    assert_eq!(result.len(), 1, "{resp}");
    assert_eq!(
        resp["result"]["_meta"]["io.modelcontextprotocol/serverInfo"]["name"],
        "preferz"
    );

    // 3) tools/list：26 个工具 + 缓存元数据
    p.send(&rpc(3, "tools/list", json!({})));
    let resp = p.read();
    let tools = resp["result"]["tools"].as_array().unwrap();
    assert_eq!(tools.len(), 26);
    assert!(tools.iter().any(|t| t["name"] == "add"));
    assert!(tools.iter().any(|t| t["name"] == "add_raw"));
    assert!(tools.iter().any(|t| t["name"] == "arrange"));
    for op in [
        "rotate",
        "scale",
        "flip",
        "normalize",
        "frame_preset",
        "frame_renumber",
        "move",
        "export",
        "viewport",
        "present",
        "copy",
        "paste",
    ] {
        assert!(
            tools.iter().any(|t| t["name"] == op),
            "注册表操作 {op} 应出现在 tools/list"
        );
    }
    assert!(tools.iter().any(|t| t["name"] == "screenshot"));
    assert!(tools.iter().any(|t| t["name"] == "update"));

    // 4) tools/call add(kind=shape) → 成功 result
    p.send(&rpc(
        4,
        "tools/call",
        json!({"name": "add", "arguments": {"kind": "shape", "shape": "rectangle", "w": 100, "h": 50}}),
    ));
    let resp = p.read();
    assert_eq!(resp["result"]["isError"], false);
    let inner: Value =
        serde_json::from_str(resp["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(inner["ok"], true);
    let shape_id = inner["id"].as_str().unwrap().to_string();

    // 5) tools/call add_mermaid → 杀手锏工具走通
    p.send(&rpc(
        5,
        "tools/call",
        json!({"name": "add", "arguments": {"kind": "mermaid", "mermaid": "flowchart TD\n a[开始] --> b[结束]"}}),
    ));
    let resp = p.read();
    assert_eq!(resp["result"]["isError"], false, "{}", resp);
    let inner: Value =
        serde_json::from_str(resp["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(inner["ok"], true);
    assert_eq!(inner["nodes"], 2);
    assert_eq!(inner["edges"], 1);

    // 6) tools/call add_chart
    p.send(&rpc(
        6,
        "tools/call",
        json!({"name": "add", "arguments": {"kind": "chart", "labels": ["a", "b"], "values": [1, 2]}}),
    ));
    let resp = p.read();
    let inner: Value =
        serde_json::from_str(resp["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(inner["ok"], true);
    assert_eq!(inner["points"], 2);

    // 7) list 确认状态（7 = 1 形状 + 5 流程图元素 + 1 图表）
    p.send(&rpc(
        7,
        "tools/call",
        json!({"name": "list", "arguments": {}}),
    ));
    let resp = p.read();
    let inner: Value =
        serde_json::from_str(resp["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(inner["items"].as_array().unwrap().len(), 7, "{inner}");

    // 8) undo（撤掉 add_chart）→ 6；add_shape 的 id 仍在
    p.send(&rpc(
        8,
        "tools/call",
        json!({"name": "undo", "arguments": {}}),
    ));
    let resp = p.read();
    let inner: Value =
        serde_json::from_str(resp["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(inner["performed"], true);
    p.send(&rpc(
        9,
        "tools/call",
        json!({"name": "list", "arguments": {"ids": [shape_id], "full": true}}),
    ));
    let resp = p.read();
    let inner: Value =
        serde_json::from_str(resp["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(inner["items"].as_array().unwrap().len(), 1);
    // 撤掉的图表不再出现
    p.send(&rpc(
        10,
        "tools/call",
        json!({"name": "stats", "arguments": {}}),
    ));
    let resp = p.read();
    let inner: Value =
        serde_json::from_str(resp["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(inner["items"], 6, "{inner}");

    // 9) 工具级失败 → isError result，会话不死
    p.send(&rpc(
        11,
        "tools/call",
        json!({"name": "add", "arguments": {"kind": "shape", "shape": "hexagon", "w": 1, "h": 1}}),
    ));
    let resp = p.read();
    assert_eq!(resp["result"]["isError"], true);

    // 10) EOF 退出
    p.close_stdin();
    let status = p.child.wait().expect("wait after EOF");
    assert!(status.success(), "exit code after EOF should be 0");
}

#[test]
fn new_stack_discover_and_meta_validation() {
    let mut p = McpProc::spawn(&["--mcp"]);
    let pv = json!({
        "io.modelcontextprotocol/protocolVersion": "2026-07-28",
        "io.modelcontextprotocol/clientCapabilities": {}
    });

    // discover（新栈入口，无需握手；必须带现代 _meta）
    p.send(&rpc(1, "server/discover", json!({"_meta": pv.clone()})));
    let resp = p.read();
    assert_eq!(resp["result"]["supportedVersions"], json!(["2026-07-28"]));
    assert_eq!(resp["result"]["resultType"], "complete");
    // 身份在 result._meta（2026-07-28 DiscoverResult 无顶层 serverInfo）
    assert!(resp["result"].get("serverInfo").is_none(), "{resp}");
    assert_eq!(
        resp["result"]["_meta"]["io.modelcontextprotocol/serverInfo"]["name"],
        "preferz"
    );

    // 缺 _meta 的 discover → -32602（现代专属方法）
    p.send(&rpc(2, "server/discover", json!({})));
    let resp = p.read();
    assert_eq!(error_code(&resp), -32602);

    // 新栈 tools/call（带完整 _meta）成功
    p.send(&rpc(
        3,
        "tools/call",
        json!({"_meta": pv.clone(), "name": "add", "arguments": {"kind": "shape", "shape": "ellipse", "w": 40, "h": 40}}),
    ));
    let resp = p.read();
    assert_eq!(resp["result"]["isError"], false, "{}", resp);
    assert_eq!(resp["result"]["resultType"], "complete");
    assert_eq!(
        resp["result"]["_meta"]["io.modelcontextprotocol/serverInfo"]["name"],
        "preferz"
    );

    // 不认识的 _meta 版本 → -32022，且 error.data 带 supported/requested
    p.send(&rpc(
        4,
        "tools/call",
        json!({"_meta": {"io.modelcontextprotocol/protocolVersion": "2025-11-25"}, "name": "stats", "arguments": {}}),
    ));
    let resp = p.read();
    assert_eq!(error_code(&resp), -32022);
    assert_eq!(
        resp["error"]["data"],
        json!({"supported": ["2026-07-28"], "requested": "2025-11-25"})
    );

    // 新栈 ping 已移除 → -32601
    p.send(&rpc(5, "ping", json!({"_meta": pv.clone()})));
    let resp = p.read();
    assert_eq!(error_code(&resp), -32601);

    // 未知工具是协议错误 -32602，而非 isError result
    p.send(&rpc(
        6,
        "tools/call",
        json!({"_meta": pv.clone(), "name": "nope", "arguments": {}}),
    ));
    let resp = p.read();
    assert_eq!(error_code(&resp), -32602);

    // 未知 method → -32601
    p.send(&rpc(7, "resources/list", json!({"_meta": pv.clone()})));
    let resp = p.read();
    assert_eq!(error_code(&resp), -32601);
}

#[test]
fn robustness_parse_error_and_batch_reject() {
    let mut p = McpProc::spawn(&["--mcp"]);
    p.send_raw("this is not json");
    let resp = p.read();
    assert_eq!(error_code(&resp), -32700);

    p.send_raw(r#"[{"jsonrpc":"2.0","id":1,"method":"ping"}]"#);
    let resp = p.read();
    assert_eq!(error_code(&resp), -32600);

    // 坏帧后服务器仍活着
    p.send(&rpc(1, "ping", json!({})));
    let resp = p.read();
    assert_eq!(
        resp["result"]["_meta"]["io.modelcontextprotocol/serverInfo"]["name"],
        "preferz"
    );
}

// ─────────────────────────── 代理桥（GUI 内嵌监听）───────────────────────────

/// 假 GUI：accept 一条连接，验 token，回 ok，之后把每个 JSON-RPC 请求原样
/// 回一个带 `fake_gui: true` 的 result（模拟"协议处理发生在 GUI 进程"）。
/// listener 移入线程持有；`--mcp` 总是按握手文件里的 token 发送，token 恒匹配，
/// "denied" 分支是防御性代码，端到端测不到。
struct FakeGui {
    endpoint: PathBuf,
}

impl FakeGui {
    fn start() -> Self {
        let listener = TcpListener::bind(("127.0.0.1", 0)).expect("bind fake gui");
        let port = listener.local_addr().unwrap().port();
        let token = "abcdef01".repeat(4);
        let dir = std::env::temp_dir().join(format!(
            "preferz-cli-proxy-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).expect("create temp dir");
        let endpoint = dir.join("mcp-endpoint.json");
        std::fs::write(
            &endpoint,
            json!({ "port": port, "token": token, "pid": 0 }).to_string(),
        )
        .expect("write endpoint file");
        std::thread::spawn(move || {
            let Ok((stream, _)) = listener.accept() else {
                return;
            };
            let mut reader = BufReader::new(stream.try_clone().expect("clone stream"));
            let mut line = String::new();
            if reader.read_line(&mut line).unwrap_or(0) == 0 {
                return;
            }
            let auth: Value = serde_json::from_str(line.trim()).unwrap_or(Value::Null);
            let authorized = auth.get("token").and_then(Value::as_str) == Some(token.as_str());
            let mut stream = stream;
            let _ = writeln!(stream, "{}", if authorized { "ok" } else { "denied" });
            if !authorized {
                return;
            }
            loop {
                line.clear();
                match reader.read_line(&mut line) {
                    Ok(0) | Err(_) => break,
                    Ok(_) => {}
                }
                let Ok(req) = serde_json::from_str::<Value>(line.trim()) else {
                    break;
                };
                let resp = json!({
                    "jsonrpc": "2.0",
                    "id": req.get("id").cloned().unwrap_or(Value::Null),
                    "result": {
                        "fake_gui": true,
                        "method": req.get("method").cloned().unwrap_or(Value::Null),
                    },
                });
                if writeln!(stream, "{resp}").is_err() {
                    break;
                }
            }
        });
        FakeGui { endpoint }
    }
}

impl Drop for FakeGui {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.endpoint);
        if let Some(parent) = self.endpoint.parent() {
            let _ = std::fs::remove_dir(parent);
        }
    }
}

#[test]
fn proxy_forwards_requests_to_gui() {
    let gui = FakeGui::start();
    let mut p = McpProc::spawn_env(
        &["--mcp"],
        Some(gui.endpoint.to_string_lossy().into_owned()),
    );

    // 请求被原样转发：响应由假 GUI 生成（fake_gui 标记），CLI 纯管道。
    p.send(&rpc(
        1,
        "initialize",
        json!({"protocolVersion": "2025-11-25"}),
    ));
    let resp = p.read();
    assert_eq!(resp["result"]["fake_gui"], true, "{resp}");
    assert_eq!(resp["result"]["method"], "initialize");

    p.send(&rpc(
        2,
        "tools/call",
        json!({"name": "stats", "arguments": {}}),
    ));
    let resp = p.read();
    assert_eq!(resp["result"]["fake_gui"], true);
    assert_eq!(resp["result"]["method"], "tools/call");

    // EOF：stdin 半关后 CLI 退出码 0
    p.close_stdin();
    let status = p.child.wait().expect("wait after EOF");
    assert!(status.success(), "proxy exit after EOF should be 0");
}

#[test]
fn proxy_unreachable_port_falls_back_to_headless() {
    // 握手文件有效，但端口没人听 → connect 失败 → headless
    let listener = TcpListener::bind(("127.0.0.1", 0)).expect("bind to reserve port");
    let port = listener.local_addr().unwrap().port();
    drop(listener); // 释放端口但保留地址值

    let dir = std::env::temp_dir().join(format!(
        "preferz-cli-fallback-test-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).expect("create temp dir");
    let endpoint = dir.join("mcp-endpoint.json");
    std::fs::write(
        &endpoint,
        json!({ "port": port, "token": "ff00ff00ff00ff00ff00ff00ff00ff00", "pid": 0 }).to_string(),
    )
    .expect("write endpoint file");

    let mut p = McpProc::spawn_env(&["--mcp"], Some(endpoint.to_string_lossy().into_owned()));
    // 降级后是 headless：协议处理在 CLI 自身，响应不带 fake_gui
    p.send(&rpc(
        1,
        "initialize",
        json!({"protocolVersion": "2025-11-25"}),
    ));
    let resp = p.read();
    assert_eq!(resp["result"]["protocolVersion"], "2025-11-25", "{resp}");
    assert!(resp["result"]["fake_gui"].is_null());
    p.close_stdin();
    let _ = p.child.wait();
    let _ = std::fs::remove_file(&endpoint);
    let _ = std::fs::remove_dir(dir);
}

#[test]
fn proxy_denied_token_falls_back_to_headless() {
    // 握手文件指向的端口接受连接但验活失败（回 denied）→ CLI 视为不可用 → headless。
    // CLI 发送的是文件里的 token，正常 GUI 不会拒绝；这里手动写一个错位 token
    // 无法构造（CLI 读同一文件）——该路径由假 GUI 防御分支覆盖，端到端仅保证
    // "验活失败 → 降级" 的读侧行为：让假 GUI 的 accept 线程直接关闭连接。
    // 构造方式：握手文件指向一个 accept 后立即关闭的端口。
    let listener = TcpListener::bind(("127.0.0.1", 0)).expect("bind");
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        // accept 后立即 drop 连接（不回 ok），CLI 验活读超时/EOF → 降级。
        let _ = listener.accept();
    });

    let dir = std::env::temp_dir().join(format!(
        "preferz-cli-denied-test-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).expect("create temp dir");
    let endpoint = dir.join("mcp-endpoint.json");
    std::fs::write(
        &endpoint,
        json!({ "port": port, "token": "11223344112233441122334411223344", "pid": 0 }).to_string(),
    )
    .expect("write endpoint file");

    let mut p = McpProc::spawn_env(&["--mcp"], Some(endpoint.to_string_lossy().into_owned()));
    p.send(&rpc(
        1,
        "initialize",
        json!({"protocolVersion": "2025-11-25"}),
    ));
    let resp = p.read();
    assert_eq!(resp["result"]["protocolVersion"], "2025-11-25", "{resp}");
    assert!(resp["result"]["fake_gui"].is_null());
    p.close_stdin();
    let _ = p.child.wait();
    let _ = std::fs::remove_file(&endpoint);
    let _ = std::fs::remove_dir(dir);
}

#[test]
fn stale_endpoint_file_cleaned_on_connect_failure() {
    // 握手文件指向死端口（GUI 崩溃残留）→ --mcp 降级 headless，且顺手删除
    // 陈旧文件：仍有存活的待命 GUI 实例会在 1s 内自动认领（GUI 侧 tick，
    // 由 mcp_serve 单测覆盖），下次 --mcp 即可连上，无需人工清理。
    let listener = TcpListener::bind(("127.0.0.1", 0)).expect("bind to reserve port");
    let port = listener.local_addr().unwrap().port();
    drop(listener);

    let dir = std::env::temp_dir().join(format!(
        "preferz-cli-stale-test-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).expect("create temp dir");
    let endpoint = dir.join("mcp-endpoint.json");
    std::fs::write(
        &endpoint,
        json!({ "port": port, "token": "aa00aa00aa00aa00aa00aa00aa00aa00", "pid": 0 }).to_string(),
    )
    .expect("write endpoint file");

    let mut p = McpProc::spawn_env(&["--mcp"], Some(endpoint.to_string_lossy().into_owned()));
    p.send(&rpc(
        1,
        "initialize",
        json!({"protocolVersion": "2025-11-25"}),
    ));
    let resp = p.read();
    assert_eq!(resp["result"]["protocolVersion"], "2025-11-25", "{resp}");
    assert!(resp["result"]["fake_gui"].is_null());
    // 响应已回（try_connect_gui 必然已跑完）→ 陈旧文件应已被清理
    assert!(
        !endpoint.exists(),
        "stale endpoint file should be removed by --mcp fallback"
    );
    p.close_stdin();
    let _ = p.child.wait();
    let _ = std::fs::remove_dir(dir);
}

/// add_image headless 往返：临时 PNG → tools/call add_image（w-only 宽高比）
/// → save 落盘 → 新会话 open + list 确认 Pixmap 项与 sqlar 资产保真。
#[test]
fn headless_add_image_roundtrip_via_prz() {
    let dir = std::env::temp_dir().join(format!(
        "preferz-add-image-test-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).expect("create temp dir");
    let png_path = dir.join("pic.png");
    let prz_path = dir.join("board.prz");

    // 64×32 红色 PNG
    let img = image::RgbaImage::from_pixel(64, 32, image::Rgba([255, 0, 0, 255]));
    img.save(&png_path).expect("write temp png");

    let tools_call = |id: i64, name: &str, args: Value| {
        rpc(id, "tools/call", json!({ "name": name, "arguments": args }))
    };
    // 握手 + 通知（旧栈）
    let handshake = |p: &mut McpProc| {
        p.send(&rpc(
            1,
            "initialize",
            json!({"protocolVersion": "2025-06-18"}),
        ));
        let resp = p.read();
        assert_eq!(resp["result"]["protocolVersion"], "2025-06-18");
        p.send(&json!({"jsonrpc": "2.0", "method": "notifications/initialized"}));
    };
    // tools/call → 解出内层 JSONL 响应
    let call = |p: &mut McpProc, v: Value| -> Value {
        p.send(&v);
        let resp = p.read();
        assert_eq!(resp["result"]["isError"], false, "{resp}");
        serde_json::from_str(resp["result"]["content"][0]["text"].as_str().unwrap())
            .expect("inner JSONL response")
    };

    // 会话 1：导入（只给 w → 宽高比推 h）+ 保存
    let mut p = McpProc::spawn(&["--mcp"]);
    handshake(&mut p);
    let inner = call(
        &mut p,
        tools_call(
            2,
            "add",
            json!({"kind": "image", "path": png_path.to_string_lossy(), "x": 5.0, "y": 6.0, "w": 128.0}),
        ),
    );
    assert_eq!(inner["ok"], true, "{inner}");
    assert_eq!(inner["width"], 64);
    assert_eq!(inner["height"], 32);
    assert_eq!(inner["w"], 128.0);
    assert_eq!(inner["h"], 64.0, "h 应按 2:1 宽高比推出");
    let inner = call(
        &mut p,
        tools_call(3, "save", json!({"path": prz_path.to_string_lossy()})),
    );
    assert_eq!(inner["ok"], true, "{inner}");
    p.close_stdin();
    let _ = p.child.wait();
    assert!(prz_path.exists(), "save 应落盘");

    // 会话 2：重新打开 → Pixmap 项仍在（sqlar 资产保真由 load 成功佐证）
    let mut p2 = McpProc::spawn(&["--mcp"]);
    handshake(&mut p2);
    let inner = call(
        &mut p2,
        tools_call(2, "open", json!({"path": prz_path.to_string_lossy()})),
    );
    assert_eq!(inner["ok"], true, "{inner}");
    assert_eq!(inner["items"], 1);
    let inner = call(&mut p2, tools_call(3, "list", json!({"full": true})));
    let items = inner["items"].as_array().unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["kind"]["Pixmap"]["original_size"], json!([64, 32]));
    p2.close_stdin();
    let _ = p2.child.wait();

    let _ = std::fs::remove_file(&png_path);
    let _ = std::fs::remove_file(&prz_path);
    let _ = std::fs::remove_dir(dir);
}

/// `update` 工具端到端：link + 样式批量更新一条 undo，未知字段回 isError。
#[test]
fn update_tool_end_to_end() {
    let mut p = McpProc::spawn(&["--mcp"]);
    p.send(&rpc(
        1,
        "initialize",
        json!({"protocolVersion": "2025-06-18"}),
    ));
    let resp = p.read();
    assert_eq!(resp["result"]["protocolVersion"], "2025-06-18");
    p.send(&json!({"jsonrpc": "2.0", "method": "notifications/initialized"}));

    let call = |p: &mut McpProc, id: i64, name: &str, args: Value| -> Value {
        p.send(&rpc(
            id,
            "tools/call",
            json!({ "name": name, "arguments": args }),
        ));
        let resp = p.read();
        assert_eq!(resp["result"]["isError"], false, "{resp}");
        serde_json::from_str(resp["result"]["content"][0]["text"].as_str().unwrap())
            .expect("inner JSONL response")
    };

    let inner = call(
        &mut p,
        2,
        "add",
        json!({"kind": "shape", "shape": "rectangle", "x": 10, "y": 20, "w": 100, "h": 50}),
    );
    assert_eq!(inner["ok"], true, "{inner}");
    let shape_id = inner["id"].as_str().unwrap().to_string();

    let inner = call(
        &mut p,
        3,
        "update",
        json!({
            "ids": [shape_id],
            "link": "https://example.com/board",
            "color": "#ff0000",
            "stroke_width": 6,
            "fill": "#00ff00",
            "fill_style": "dots",
            "roundness": 0.25,
            "x": 25.0,
            "y": 35.0,
            "rotation": 30.0
        }),
    );
    assert_eq!(inner["ok"], true, "{inner}");
    assert_eq!(inner["updated"], 1);
    assert_eq!(inner["changed"], true);

    // 摘要里的 x/y 是未旋转外框左上角，rotation 为度数
    let summary = call(&mut p, 40, "list", json!({"ids": [shape_id]}));
    let s_item = &summary["items"][0];
    assert!(
        (s_item["x"].as_f64().unwrap() - 25.0).abs() < 1e-3,
        "{s_item}"
    );
    assert!(
        (s_item["y"].as_f64().unwrap() - 35.0).abs() < 1e-3,
        "{s_item}"
    );
    assert!(
        (s_item["rotation"].as_f64().unwrap() - 30.0).abs() < 1e-3,
        "{s_item}"
    );

    let inner = call(&mut p, 4, "list", json!({"ids": [shape_id], "full": true}));
    let item = &inner["items"][0];
    assert_eq!(item["link"], "https://example.com/board", "{item}");
    let rot_deg = item["transform"]["rotation"].as_f64().unwrap().to_degrees();
    assert!((rot_deg - 30.0).abs() < 1e-3, "{item}");
    let shape = &item["kind"]["Shape"];
    assert_eq!(shape["stroke"]["color"], json!([255, 0, 0, 255]));
    assert_eq!(shape["stroke"]["width"], 6.0);
    assert_eq!(shape["fill"], json!([0, 255, 0, 255]));
    assert_eq!(shape["fill_style"], "dots");
    assert_eq!(shape["fill_follow_stroke"], false);
    assert_eq!(shape["roundness"], 0.25);

    // 未知字段 → 工具级 isError（内层 ok:false），会话不死
    p.send(&rpc(
        5,
        "tools/call",
        json!({
            "name": "update",
            "arguments": {"ids": [shape_id], "bogus_field": 1}
        }),
    ));
    let resp = p.read();
    assert_eq!(resp["result"]["isError"], true, "{resp}");
    let inner: Value =
        serde_json::from_str(resp["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(inner["ok"], false);
    assert!(inner["error"]
        .as_str()
        .unwrap_or_default()
        .contains("unknown update field"));

    // 一条 undo 回滚整次 update
    let inner = call(&mut p, 6, "undo", json!({}));
    assert_eq!(inner["performed"], true, "{inner}");
    let inner = call(&mut p, 7, "list", json!({"ids": [shape_id], "full": true}));
    let item = &inner["items"][0];
    assert!(item["link"].is_null(), "{item}");
    let shape = &item["kind"]["Shape"];
    assert_ne!(shape["stroke"]["color"], json!([255, 0, 0, 255]));
    assert!(shape["fill"].is_null());
    assert!(item["transform"]["rotation"].as_f64().unwrap().abs() < 1e-6);
    let summary = call(&mut p, 8, "list", json!({"ids": [shape_id]}));
    let s_item = &summary["items"][0];
    assert!(
        (s_item["x"].as_f64().unwrap() - 10.0).abs() < 1e-3,
        "{s_item}"
    );
    assert!(
        (s_item["y"].as_f64().unwrap() - 20.0).abs() < 1e-3,
        "{s_item}"
    );

    p.close_stdin();
    let status = p.child.wait().expect("wait after EOF");
    assert!(status.success());
}

/// ops 注册表工具端到端：rotate 与 `update` 的 crop / z_order 字段经 `tools/call`
/// 落到同一 undo 通道（spec §7.3）。
#[test]
fn ops_registry_tools_end_to_end() {
    let dir = std::env::temp_dir().join(format!(
        "preferz-ops-test-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).expect("create temp dir");
    let png_path = dir.join("pic.png");
    let img = image::RgbaImage::from_pixel(64, 32, image::Rgba([0, 128, 255, 255]));
    img.save(&png_path).expect("write temp png");

    let mut p = McpProc::spawn(&["--mcp"]);
    p.send(&rpc(
        1,
        "initialize",
        json!({"protocolVersion": "2025-06-18"}),
    ));
    let resp = p.read();
    assert_eq!(resp["result"]["protocolVersion"], "2025-06-18");
    p.send(&json!({"jsonrpc": "2.0", "method": "notifications/initialized"}));

    let call = |p: &mut McpProc, id: i64, name: &str, args: Value| -> Value {
        p.send(&rpc(
            id,
            "tools/call",
            json!({ "name": name, "arguments": args }),
        ));
        let resp = p.read();
        assert_eq!(resp["result"]["isError"], false, "{resp}");
        serde_json::from_str(resp["result"]["content"][0]["text"].as_str().unwrap())
            .expect("inner JSONL response")
    };

    let inner = call(
        &mut p,
        2,
        "add",
        json!({"kind": "shape", "shape": "rectangle", "x": 0.0, "y": 0.0, "w": 100.0, "h": 50.0}),
    );
    assert_eq!(inner["ok"], true, "{inner}");
    let s1 = inner["id"].as_str().unwrap().to_string();
    let inner = call(
        &mut p,
        3,
        "add",
        json!({"kind": "shape", "shape": "ellipse", "x": 200.0, "y": 0.0, "w": 100.0, "h": 50.0}),
    );
    assert_eq!(inner["ok"], true, "{inner}");
    let s2 = inner["id"].as_str().unwrap().to_string();
    let inner = call(
        &mut p,
        4,
        "add",
        json!({"kind": "image", "path": png_path.to_string_lossy(), "x": 0.0, "y": 200.0}),
    );
    assert_eq!(inner["ok"], true, "{inner}");
    let pix = inner["id"].as_str().unwrap().to_string();

    // rotate：两个形状绕公共外框中心刚体旋转 90°
    let inner = call(&mut p, 5, "rotate", json!({"ids": [s1, s2], "angle": 90.0}));
    assert_eq!(inner["ok"], true, "{inner}");
    assert_eq!(inner["rotated"], 2);
    assert!(
        (inner["angle"].as_f64().unwrap() - 90.0).abs() < 1e-3,
        "{inner}"
    );
    let full = call(&mut p, 6, "list", json!({"ids": [s1], "full": true}));
    let rot = full["items"][0]["transform"]["rotation"]
        .as_f64()
        .unwrap()
        .to_degrees();
    assert!((rot - 90.0).abs() < 1e-3, "{full}");

    // 一条 undo 回滚整次 rotate
    let inner = call(&mut p, 7, "undo", json!({}));
    assert_eq!(inner["performed"], true, "{inner}");
    let full = call(&mut p, 8, "list", json!({"ids": [s1], "full": true}));
    assert!(
        full["items"][0]["transform"]["rotation"]
            .as_f64()
            .unwrap()
            .abs()
            < 1e-4,
        "{full}"
    );

    // crop（`update` 字段；原独立 `crop` 工具已移除）：对导入图片裁切 → full list 可见 crop 字段
    let inner = call(
        &mut p,
        9,
        "update",
        json!({"ids": [pix], "crop": {"x": 8.0, "y": 4.0, "width": 32.0, "height": 16.0}}),
    );
    assert_eq!(inner["ok"], true, "{inner}");
    assert_eq!(inner["updated"], 1);
    assert_eq!(inner["changed"], true);
    let full = call(&mut p, 10, "list", json!({"ids": [pix], "full": true}));
    let crop = &full["items"][0]["kind"]["Pixmap"]["crop"];
    assert_eq!(crop["x"], 8.0, "{full}");
    assert_eq!(crop["y"], 4.0, "{full}");
    assert_eq!(crop["width"], 32.0, "{full}");
    assert_eq!(crop["height"], 16.0, "{full}");

    // z_order（`update` 字段；原独立 `z_order` 工具已移除）：把 s1 提到最前，s1.z > s2.z
    let inner = call(
        &mut p,
        11,
        "update",
        json!({"ids": [s1], "z_order": "front"}),
    );
    assert_eq!(inner["ok"], true, "{inner}");
    assert_eq!(inner["updated"], 1);
    assert_eq!(inner["changed"], true);
    let summary = call(&mut p, 12, "list", json!({"ids": [s1, s2]}));
    let z1 = summary["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|it| it["id"] == s1.as_str())
        .unwrap()["z"]
        .as_i64()
        .unwrap();
    let z2 = summary["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|it| it["id"] == s2.as_str())
        .unwrap()["z"]
        .as_i64()
        .unwrap();
    assert!(z1 > z2, "{summary}");

    // 工具级失败（update.crop 越界）→ isError result，会话不死
    p.send(&rpc(
        13,
        "tools/call",
        json!({
            "name": "update",
            "arguments": {
                "ids": [pix],
                "crop": {"x": 60.0, "y": 0.0, "width": 32.0, "height": 16.0}
            }
        }),
    ));
    let resp = p.read();
    assert_eq!(resp["result"]["isError"], true, "{resp}");
    let inner: Value =
        serde_json::from_str(resp["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(inner["ok"], false);
    assert!(inner["error"]
        .as_str()
        .unwrap_or_default()
        .contains("exceeds image bounds"));
    // 失败不入 undo，文档未变；同值再 crop 是 no-op
    let stats = call(&mut p, 14, "stats", json!({}));
    assert_eq!(stats["items"], 3, "{stats}");
    let inner = call(
        &mut p,
        15,
        "update",
        json!({"ids": [pix], "crop": {"x": 8.0, "y": 4.0, "width": 32.0, "height": 16.0}}),
    );
    assert_eq!(inner["ok"], true, "{inner}");
    assert_eq!(inner["changed"], false);

    p.close_stdin();
    let status = p.child.wait().expect("wait after EOF");
    assert!(status.success());
    let _ = std::fs::remove_file(&png_path);
    let _ = std::fs::remove_dir(dir);
}

/// `update` 的 Chart / Frame 字段端到端（V2/V3）：经 `tools/call` 改图表数据与样式、
/// 改画框名称与尺寸（左上角锚定 + 解除跟随全局），undo 回滚，校验失败会话不死。
#[test]
fn update_chart_and_frame_end_to_end() {
    let mut p = McpProc::spawn(&["--mcp"]);
    p.send(&rpc(
        1,
        "initialize",
        json!({"protocolVersion": "2025-06-18"}),
    ));
    let resp = p.read();
    assert_eq!(resp["result"]["protocolVersion"], "2025-06-18");
    p.send(&json!({"jsonrpc": "2.0", "method": "notifications/initialized"}));

    let call = |p: &mut McpProc, id: i64, name: &str, args: Value| -> Value {
        p.send(&rpc(
            id,
            "tools/call",
            json!({ "name": name, "arguments": args }),
        ));
        let resp = p.read();
        assert_eq!(resp["result"]["isError"], false, "{resp}");
        serde_json::from_str(resp["result"]["content"][0]["text"].as_str().unwrap())
            .expect("inner JSONL response")
    };

    // 建图表（add_chart）与画框（add_item 原始 ItemKind）
    let inner = call(
        &mut p,
        2,
        "add",
        json!({"kind": "chart", "labels": ["a", "b"], "values": [1, 2]}),
    );
    assert_eq!(inner["ok"], true, "{inner}");
    let chart = inner["id"].as_str().unwrap().to_string();
    let inner = call(
        &mut p,
        3,
        "add_raw",
        json!({"item": {
                "Frame": {
                    "base_size": [200.0, 100.0],
                    "number": 1,
                    "name": null,
                    "follow_global_ratio": true
                }
            },
            "x": 0.0,
            "y": 0.0
        }),
    );
    assert_eq!(inner["ok"], true, "{inner}");
    let frame = inner["id"].as_str().unwrap().to_string();

    // 图表：类型 + 数据（改点数）+ 样式，一条 undo
    let inner = call(
        &mut p,
        4,
        "update",
        json!({
            "ids": [chart],
            "chart_type": "line",
            "labels": ["x", "y", "z"],
            "values": [3.0, -1.5, 4.0],
            "color": "#ff0000",
            "stroke_width": 4.0,
            "sloppiness": "artist"
        }),
    );
    assert_eq!(inner["ok"], true, "{inner}");
    assert_eq!(inner["updated"], 1);
    assert_eq!(inner["changed"], true);
    let full = call(&mut p, 5, "list", json!({"ids": [chart], "full": true}));
    let chart_kind = &full["items"][0]["kind"]["Chart"];
    assert_eq!(chart_kind["chart_type"], "Line", "{full}");
    assert_eq!(chart_kind["labels"], json!(["x", "y", "z"]));
    assert_eq!(chart_kind["values"], json!([3.0, -1.5, 4.0]));
    assert_eq!(chart_kind["color"], json!([255, 0, 0, 255]));
    assert_eq!(chart_kind["stroke_width"], 4.0);
    assert_eq!(chart_kind["sloppiness"], "artist");

    // 画框：名称 + 宽高（左上角保持、scale 归 1、follow_global_ratio 解除）
    let inner = call(
        &mut p,
        6,
        "update",
        json!({"ids": [frame], "name": " Intro ", "width": 400.0, "height": 300.0}),
    );
    assert_eq!(inner["ok"], true, "{inner}");
    assert_eq!(inner["updated"], 1);
    let summary = call(&mut p, 7, "list", json!({"ids": [frame]}));
    assert_eq!(summary["items"][0]["name"], "Intro", "{summary}");
    assert_eq!(summary["items"][0]["w"], 400.0);
    assert_eq!(summary["items"][0]["h"], 300.0);
    let full = call(&mut p, 8, "list", json!({"ids": [frame], "full": true}));
    let frame_item = &full["items"][0];
    assert_eq!(frame_item["kind"]["Frame"]["follow_global_ratio"], false);
    assert_eq!(frame_item["transform"]["scale"], json!([1.0, 1.0]));
    assert_eq!(frame_item["transform"]["pos"], json!([0.0, 0.0]));

    // 一条 undo 只回滚本次画框更新（图表更新仍在）
    let inner = call(&mut p, 9, "undo", json!({}));
    assert_eq!(inner["performed"], true, "{inner}");
    let summary = call(&mut p, 10, "list", json!({"ids": [frame]}));
    assert!(summary["items"][0]["name"].is_null(), "{summary}");
    assert_eq!(summary["items"][0]["w"], 200.0);
    assert_eq!(summary["items"][0]["h"], 100.0);
    let full = call(&mut p, 11, "list", json!({"ids": [frame], "full": true}));
    assert_eq!(
        full["items"][0]["kind"]["Frame"]["follow_global_ratio"],
        true
    );
    let full = call(&mut p, 12, "list", json!({"ids": [chart], "full": true}));
    assert_eq!(
        full["items"][0]["kind"]["Chart"]["chart_type"], "Line",
        "图表更新不应被画框 undo 回滚"
    );

    // 图表数据不变量失败 → isError，会话不死、文档不变
    p.send(&rpc(
        13,
        "tools/call",
        json!({
            "name": "update",
            "arguments": {"ids": [chart], "labels": ["only"]}
        }),
    ));
    let resp = p.read();
    assert_eq!(resp["result"]["isError"], true, "{resp}");
    let inner: Value =
        serde_json::from_str(resp["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(inner["ok"], false);
    assert!(inner["error"]
        .as_str()
        .unwrap_or_default()
        .contains("lengths differ"));
    let stats = call(&mut p, 14, "stats", json!({}));
    assert_eq!(stats["items"], 2, "{stats}");

    p.close_stdin();
    let status = p.child.wait().expect("wait after EOF");
    assert!(status.success());
}

/// C1 创建类工具端到端：add_line / add_polygon / add_elbow / add_freedraw 经
/// `tools/call` 落到同一 undo 通道；非法点列报 isError 且会话存活（spec §7.3/7.4）。
#[test]
fn creation_ops_end_to_end() {
    let mut p = McpProc::spawn(&["--mcp"]);
    p.send(&rpc(
        1,
        "initialize",
        json!({"protocolVersion": "2025-06-18"}),
    ));
    let resp = p.read();
    assert_eq!(resp["result"]["protocolVersion"], "2025-06-18");
    p.send(&json!({"jsonrpc": "2.0", "method": "notifications/initialized"}));

    let call = |p: &mut McpProc, id: i64, name: &str, args: Value| -> Value {
        p.send(&rpc(
            id,
            "tools/call",
            json!({ "name": name, "arguments": args }),
        ));
        let resp = p.read();
        assert_eq!(resp["result"]["isError"], false, "{resp}");
        serde_json::from_str(resp["result"]["content"][0]["text"].as_str().unwrap())
            .expect("inner JSONL response")
    };

    let inner = call(
        &mut p,
        2,
        "add",
        json!({"kind": "line",
            "points": [[10.0, 10.0], [60.0, 10.0], [60.0, 40.0]],
            "closed": true,
            "fill": "#00ff00",
            "stroke_width": 6.0
        }),
    );
    assert_eq!(inner["ok"], true, "{inner}");
    let line = inner["id"].as_str().unwrap().to_string();

    let inner = call(
        &mut p,
        3,
        "add",
        json!({"kind": "freedraw", "points": [[0.0, 0.0], [10.0, 5.0], [20.0, 0.0]], "stroke_width": 6.0}),
    );
    assert_eq!(inner["ok"], true, "{inner}");
    let ink = inner["id"].as_str().unwrap().to_string();

    let inner = call(
        &mut p,
        4,
        "add",
        json!({"kind": "elbow", "points": [[0.0, 0.0], [100.0, 60.0]], "end_arrow": null}),
    );
    assert_eq!(inner["ok"], true, "{inner}");
    let elbow = inner["id"].as_str().unwrap().to_string();

    let inner = call(
        &mut p,
        5,
        "add",
        json!({"kind": "polygon", "points": [[0.0, 0.0], [30.0, 0.0], [15.0, 25.0]]}),
    );
    assert_eq!(inner["ok"], true, "{inner}");
    let poly = inner["id"].as_str().unwrap().to_string();

    // 线类几何归一化与样式
    let full = call(&mut p, 6, "list", json!({"ids": [line], "full": true}));
    let item = &full["items"][0];
    assert_eq!(item["transform"]["pos"], json!([10.0, 10.0]));
    let kind = &item["kind"]["Shape"];
    assert_eq!(kind["shape_type"], "Polyline");
    assert_eq!(kind["base_size"], json!([50.0, 30.0]));
    assert_eq!(kind["closed"], true);
    assert_eq!(kind["fill"], json!([0, 255, 0, 255]));
    let full = call(&mut p, 7, "list", json!({"ids": [ink], "full": true}));
    assert_eq!(
        full["items"][0]["kind"]["Freedraw"]["pressures"],
        json!([1.0, 1.0, 1.0])
    );
    let full = call(&mut p, 8, "list", json!({"ids": [elbow], "full": true}));
    assert_eq!(full["items"][0]["kind"]["Shape"]["end_arrow"], Value::Null);

    // 非法点列 → isError，会话存活、文档不变
    p.send(&rpc(
        9,
        "tools/call",
        json!({"name": "add", "arguments": {"kind": "line", "points": [[0.0, 0.0]]}}),
    ));
    let resp = p.read();
    assert_eq!(resp["result"]["isError"], true, "{resp}");
    let inner: Value =
        serde_json::from_str(resp["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(inner["ok"], false);
    assert!(inner["error"]
        .as_str()
        .unwrap_or_default()
        .contains("at least 2 points"));
    let stats = call(&mut p, 10, "stats", json!({}));
    assert_eq!(stats["items"], 4, "{stats}");

    // 一条 undo 只回滚最后一个多边形
    let inner = call(&mut p, 11, "undo", json!({}));
    assert_eq!(inner["performed"], true, "{inner}");
    let stats = call(&mut p, 12, "stats", json!({}));
    assert_eq!(stats["items"], 3, "{stats}");
    p.send(&rpc(
        13,
        "tools/call",
        json!({"name": "list", "arguments": {"ids": [poly]}}),
    ));
    let resp = p.read();
    assert_eq!(resp["result"]["isError"], true, "{resp}");

    p.close_stdin();
    let status = p.child.wait().expect("wait after EOF");
    assert!(status.success());
}

/// X1 `export`：headless 无渲染器时，空画布先报 `nothing to export`；有 item 时
/// 通过 core 校验后由 headless 宿主返回结构化 isError（指引 GUI）；参数校验仍先于
/// 宿主执行；失败不杀会话。
#[test]
fn export_headless_reports_structured_error() {
    let mut p = McpProc::spawn(&["--mcp"]);
    p.send(&rpc(
        1,
        "initialize",
        json!({"protocolVersion": "2025-06-18"}),
    ));
    let resp = p.read();
    assert_eq!(resp["result"]["protocolVersion"], "2025-06-18");
    p.send(&json!({"jsonrpc": "2.0", "method": "notifications/initialized"}));

    let fail = |p: &mut McpProc, id: i64, args: Value| -> Value {
        p.send(&rpc(
            id,
            "tools/call",
            json!({"name": "export", "arguments": args}),
        ));
        let resp = p.read();
        assert_eq!(resp["result"]["isError"], true, "{resp}");
        serde_json::from_str(resp["result"]["content"][0]["text"].as_str().unwrap()).unwrap()
    };

    // 1) 空画布 → 校验错误（宿主未被调用）
    let inner = fail(&mut p, 2, json!({"format": "png", "path": "out.png"}));
    assert_eq!(inner["ok"], false, "{inner}");
    assert!(inner["error"]
        .as_str()
        .unwrap_or_default()
        .contains("nothing to export (the canvas is empty)"));

    // 2) 建一个形状后导出 → core 校验通过，headless 宿主返回 GUI 指引
    p.send(&rpc(
        3,
        "tools/call",
        json!({"name": "add", "arguments": {"kind": "shape", "shape": "rectangle", "w": 10, "h": 10}}),
    ));
    let resp = p.read();
    assert_eq!(resp["result"]["isError"], false, "{resp}");
    let inner = fail(&mut p, 4, json!({"format": "svg", "path": "out.svg"}));
    assert_eq!(inner["ok"], false, "{inner}");
    let err = inner["error"].as_str().unwrap_or_default();
    assert!(
        err.contains("export requires a running GUI instance"),
        "{err}"
    );

    // 3) 非法参数在宿主前拒绝
    let inner = fail(&mut p, 5, json!({"format": "jpg", "path": "out.png"}));
    assert!(inner["error"]
        .as_str()
        .unwrap_or_default()
        .contains("invalid 'format'"));

    // 会话存活
    p.send(&rpc(
        6,
        "tools/call",
        json!({"name": "stats", "arguments": {}}),
    ));
    let resp = p.read();
    assert_eq!(resp["result"]["isError"], false, "{resp}");
    let stats: Value =
        serde_json::from_str(resp["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(stats["items"], 1, "{stats}");

    p.close_stdin();
    let status = p.child.wait().expect("wait after EOF");
    assert!(status.success());
}

/// X2 `viewport`：headless 也直接改会话视口（view state，不走 undo、不改 items），
/// 与 `stats.viewport` 同口径；参数 / 空内容校验先于任何写入。
#[test]
fn viewport_tool_controls_session_view() {
    let mut p = McpProc::spawn(&["--mcp"]);
    p.send(&rpc(
        1,
        "initialize",
        json!({"protocolVersion": "2025-06-18"}),
    ));
    assert_eq!(p.read()["result"]["protocolVersion"], "2025-06-18");
    p.send(&json!({"jsonrpc": "2.0", "method": "notifications/initialized"}));

    let call = |p: &mut McpProc, id: i64, name: &str, args: Value| -> Value {
        p.send(&rpc(
            id,
            "tools/call",
            json!({"name": name, "arguments": args}),
        ));
        let resp = p.read();
        assert_eq!(resp["result"]["isError"], false, "{name}: {resp}");
        serde_json::from_str(resp["result"]["content"][0]["text"].as_str().unwrap()).unwrap()
    };

    // 空画布 fit → 校验错误
    p.send(&rpc(
        2,
        "tools/call",
        json!({"name": "viewport", "arguments": {"action": "fit"}}),
    ));
    let resp = p.read();
    assert_eq!(resp["result"]["isError"], true, "{resp}");
    assert!(resp["result"]["content"][0]["text"]
        .as_str()
        .unwrap()
        .contains("nothing to fit"));

    // 两个形状（undo_depth = 2，viewport 不应再增加）
    call(
        &mut p,
        3,
        "add",
        json!({"kind": "shape", "shape": "rectangle", "x": 0, "y": 0, "w": 100, "h": 100}),
    );
    call(
        &mut p,
        4,
        "add",
        json!({"kind": "shape", "shape": "rectangle", "x": 300, "y": 100, "w": 100, "h": 100}),
    );

    // zoom：绝对缩放（100% = 1），返回生效值
    let out = call(
        &mut p,
        5,
        "viewport",
        json!({"action": "zoom", "zoom": 2.0}),
    );
    assert_eq!(out["action"], "zoom");
    assert_eq!(out["zoom"], 2.0, "{out}");

    // center：改视口中心
    let out = call(
        &mut p,
        6,
        "viewport",
        json!({"action": "center", "x": 120, "y": -80}),
    );
    assert_eq!(out["pan_x"], 120.0, "{out}");
    assert_eq!(out["pan_y"], -80.0, "{out}");

    // fit 全部 → 视口变化，且与 stats 同口径
    let fitted = call(&mut p, 7, "viewport", json!({"action": "fit"}));
    let stats = call(&mut p, 8, "stats", json!({}));
    assert_eq!(
        stats["viewport"]["zoom"], fitted["zoom"],
        "{stats} {fitted}"
    );
    assert_eq!(
        stats["viewport"]["pan_x"], fitted["pan_x"],
        "{stats} {fitted}"
    );
    // view state 不入 undo：仍是两条 add_shape
    assert_eq!(stats["undo_depth"], 2, "{stats}");

    // reset → 100% / 原点
    let out = call(&mut p, 9, "viewport", json!({"action": "reset"}));
    assert_eq!(out["zoom"], 1.0, "{out}");
    assert_eq!(out["pan_x"], 0.0, "{out}");

    // 非法参数在 core 拒绝（不杀会话）
    p.send(&rpc(
        10,
        "tools/call",
        json!({"name": "viewport", "arguments": {"action": "pan"}}),
    ));
    assert_eq!(p.read()["result"]["isError"], true);

    p.close_stdin();
    let status = p.child.wait().expect("wait after EOF");
    assert!(status.success());
}

/// X2 `present`：headless 无窗口 → 任何动作都由默认宿主返回结构化 isError（GUI 指引）；
/// 参数错误更早被 core 拒绝；会话存活。
#[test]
fn present_headless_reports_structured_error() {
    let mut p = McpProc::spawn(&["--mcp"]);
    p.send(&rpc(
        1,
        "initialize",
        json!({"protocolVersion": "2025-06-18"}),
    ));
    assert_eq!(p.read()["result"]["protocolVersion"], "2025-06-18");
    p.send(&json!({"jsonrpc": "2.0", "method": "notifications/initialized"}));

    let fail = |p: &mut McpProc, id: i64, args: Value| -> String {
        p.send(&rpc(
            id,
            "tools/call",
            json!({"name": "present", "arguments": args}),
        ));
        let resp = p.read();
        assert_eq!(resp["result"]["isError"], true, "{resp}");
        let inner: Value =
            serde_json::from_str(resp["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
        inner["error"].as_str().unwrap_or_default().to_string()
    };

    // status 也走宿主（headless 无 AppMode）→ GUI 指引
    let err = fail(&mut p, 2, json!({"action": "status"}));
    assert!(
        err.contains("presentation requires a running GUI instance"),
        "{err}"
    );

    // 非法 action / 缺页码 / 页码 < 1 更早被 core 拒绝
    let err = fail(&mut p, 3, json!({"action": "pause"}));
    assert!(err.contains("invalid 'action'"), "{err}");
    let err = fail(&mut p, 4, json!({"action": "goto"}));
    assert!(err.contains("missing 'index'"), "{err}");
    let err = fail(&mut p, 5, json!({"action": "goto", "index": 0}));
    assert!(err.contains("must be an integer >= 1"), "{err}");

    // 会话存活
    p.send(&rpc(
        6,
        "tools/call",
        json!({"name": "stats", "arguments": {}}),
    ));
    let resp = p.read();
    assert_eq!(resp["result"]["isError"], false, "{resp}");

    p.close_stdin();
    let status = p.child.wait().expect("wait after EOF");
    assert!(status.success());
}

/// 调用 `tools/call` 并解析 content 文本中的内部 JSONL 响应，返回 `(isError, inner)`。
fn tool_call(p: &mut McpProc, id: i64, name: &str, args: Value) -> (bool, Value) {
    p.send(&rpc(
        id,
        "tools/call",
        json!({ "name": name, "arguments": args }),
    ));
    let resp = p.read();
    let is_err = resp["result"]["isError"].as_bool().unwrap_or(false);
    let inner: Value =
        serde_json::from_str(resp["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    (is_err, inner)
}

/// X3 / S4：`copy`/`paste`/`select` 模式 headless 端到端、缓冲跨 open/new 保留、
/// `save` 入 ops 后 `document_busy` 结构化错误码经 MCP `tools/call` 原样透传。
#[test]
fn clipboard_and_select_modes_end_to_end() {
    let dir = std::env::temp_dir().join(format!(
        "preferz-mcp-x3-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let shared_prz = dir.join("shared.prz");
    let other_prz = dir.join("other.prz");

    let mut p = McpProc::spawn(&["--mcp"]);
    p.send(&rpc(
        1,
        "initialize",
        json!({"protocolVersion": "2025-06-18"}),
    ));
    assert_eq!(p.read()["result"]["protocolVersion"], "2025-06-18");
    p.send(&json!({"jsonrpc": "2.0", "method": "notifications/initialized"}));

    p.send(&rpc(2, "tools/list", json!({})));
    let tools = p.read()["result"]["tools"].as_array().unwrap().clone();
    let sel_def = tools.iter().find(|t| t["name"] == "select").unwrap();
    assert!(sel_def["inputSchema"]["properties"]["additive"].is_object());
    assert!(sel_def["inputSchema"]["properties"]["mode"]["enum"].is_array());
    let list_def = tools.iter().find(|t| t["name"] == "list").unwrap();
    assert_eq!(list_def["annotations"]["readOnlyHint"], true);

    let (e, r1) = tool_call(
        &mut p,
        3,
        "add",
        json!({"kind": "shape", "shape": "rectangle", "x": 0, "y": 0, "w": 100, "h": 60}),
    );
    assert!(!e, "{r1}");
    let a_id = r1["id"].as_str().unwrap().to_string();
    let (e, r2) = tool_call(
        &mut p,
        4,
        "add",
        json!({"kind": "shape", "shape": "rectangle", "x": 300, "y": 0, "w": 80, "h": 40}),
    );
    assert!(!e, "{r2}");
    let b_id = r2["id"].as_str().unwrap().to_string();

    assert_eq!(
        tool_call(&mut p, 5, "select", json!({"ids": [a_id]})).1["selected"],
        1
    );
    assert_eq!(
        tool_call(
            &mut p,
            6,
            "select",
            json!({"additive": true, "ids": [b_id]})
        )
        .1["selected"],
        2
    );
    assert_eq!(
        tool_call(
            &mut p,
            7,
            "select",
            json!({"mode": "remove", "ids": [b_id]})
        )
        .1["selected"],
        1
    );
    assert_eq!(
        tool_call(&mut p, 8, "select", json!({"mode": "all"})).1["selected"],
        2
    );
    assert_eq!(
        tool_call(&mut p, 9, "select", json!({"mode": "none"})).1["selected"],
        0
    );

    // 空选区 copy 报错（isError=true）
    let (e, _) = tool_call(&mut p, 10, "copy", json!({}));
    assert!(e);

    // 显式 copy A → 默认偏移 paste 与 x/y 定位 paste 各一条；undo 一次撤一条
    let (e, r) = tool_call(&mut p, 11, "copy", json!({"ids": [a_id]}));
    assert!(!e && r["copied"] == 1, "{r}");
    let (e, r) = tool_call(&mut p, 12, "paste", json!({"x": 500, "y": 400}));
    assert!(!e && r["pasted"] == 1, "{r}");
    let pasted_id = r["ids"][0].as_str().unwrap().to_string();
    assert_ne!(pasted_id, a_id);

    let (e, r) = tool_call(&mut p, 13, "paste", json!({}));
    assert!(!e && r["pasted"] == 1, "{r}");
    let (e, r) = tool_call(&mut p, 14, "undo", json!({}));
    assert!(!e && r["performed"] == true, "{r}");
    let (_, listed) = tool_call(&mut p, 15, "list", json!({}));
    assert_eq!(listed["items"].as_array().unwrap().len(), 3);

    // 另存到 shared.prz（p 持写锁），再 new 后仍能粘贴同一缓冲（跨 new 保留）
    let (e, r) = tool_call(
        &mut p,
        16,
        "save",
        json!({"path": shared_prz.to_string_lossy()}),
    );
    assert!(!e, "{r}");
    assert!(shared_prz.exists());
    let (e, r) = tool_call(&mut p, 17, "new", json!({}));
    assert!(!e && r["cleared"] == true, "{r}");
    let (e, r) = tool_call(&mut p, 18, "paste", json!({}));
    assert!(!e && r["pasted"] == 1, "缓冲跨 new 保留: {r}");
    let (e, r) = tool_call(
        &mut p,
        19,
        "save",
        json!({"path": other_prz.to_string_lossy()}),
    );
    assert!(!e, "{r}");

    // p 先改存回 other_prz？另存后当前文件为 other_prz，p 仍占用 other_prz 写锁而非 shared。
    // 重新 open shared_prz 让 p 认领 shared 写锁（p2 以只读打开后 save 应拿 busy code）。
    let (e, _) = tool_call(
        &mut p,
        20,
        "open",
        json!({"path": shared_prz.to_string_lossy()}),
    );
    assert!(!e);
    let mut p2 = McpProc::spawn(&["--mcp"]);
    p2.send(&rpc(
        1,
        "initialize",
        json!({"protocolVersion": "2025-06-18"}),
    ));
    let _ = p2.read();
    p2.send(&json!({"jsonrpc": "2.0", "method": "notifications/initialized"}));
    let (e, r) = tool_call(
        &mut p2,
        2,
        "open",
        json!({"path": shared_prz.to_string_lossy()}),
    );
    assert!(!e, "{r}");
    let (e, r) = tool_call(&mut p2, 3, "save", json!({}));
    assert!(e, "只读持有者 save 必须 isError: {r}");
    assert_eq!(r["code"], "document_busy", "{r}");

    p2.close_stdin();
    let _ = p2.child.wait();
    p.close_stdin();
    let _ = p.child.wait();
    let _ = std::fs::remove_dir_all(&dir);
}

/// V4：`update` 的 `label` / `start_binding` / `end_binding` / `container_id` 端到端与绑定跟随。
#[test]
fn v4_binding_fields_end_to_end() {
    let mut p = McpProc::spawn(&["--mcp"]);
    p.send(&rpc(
        1,
        "initialize",
        json!({"protocolVersion": "2025-06-18"}),
    ));
    assert_eq!(p.read()["result"]["protocolVersion"], "2025-06-18");
    p.send(&json!({"jsonrpc": "2.0", "method": "notifications/initialized"}));

    p.send(&rpc(2, "tools/list", json!({})));
    let tools = p.read()["result"]["tools"].as_array().unwrap().clone();
    let upd = tools.iter().find(|t| t["name"] == "update").unwrap();
    for k in ["label", "start_binding", "end_binding", "container_id"] {
        assert!(
            upd["inputSchema"]["properties"].get(k).is_some(),
            "update schema 缺少 {k}"
        );
    }

    let (_, a) = tool_call(
        &mut p,
        3,
        "add",
        json!({"kind": "shape", "shape": "rectangle", "x": 0, "y": 0, "w": 100, "h": 60}),
    );
    let aid = a["id"].as_str().unwrap().to_string();
    let (_, b) = tool_call(
        &mut p,
        4,
        "add",
        json!({"kind": "shape", "shape": "rectangle", "x": 300, "y": 0, "w": 100, "h": 60}),
    );
    let bid = b["id"].as_str().unwrap().to_string();
    let (e, l) = tool_call(
        &mut p,
        5,
        "add",
        json!({"kind": "line", "points": [[150, 30], [220, 30]]}),
    );
    assert!(!e, "{l}");
    let lid = l["id"].as_str().unwrap().to_string();

    let (e, r) = tool_call(
        &mut p,
        6,
        "update",
        json!({
            "ids": [lid],
            "start_binding": aid,
            "end_binding": {"target": bid, "anchor": [0, 30]},
            "label": "flow"
        }),
    );
    assert!(!e && r["changed"] == true, "{r}");
    let (_, listed) = tool_call(&mut p, 7, "list", json!({"ids": [lid]}));
    let summary = &listed["items"][0];
    assert_eq!(summary["label"], "flow");
    assert_eq!(summary["start_binding"]["target"], aid);
    assert_eq!(summary["end_binding"]["anchor"], json!([0.0, 30.0]));

    // 移动目标 A 后连线仍保留绑定
    let (e, _) = tool_call(&mut p, 8, "update", json!({"ids": [aid], "x": 40}));
    assert!(!e);
    let (_, full_a) = tool_call(&mut p, 9, "list", json!({"ids": [lid], "full": true}));
    assert_eq!(
        full_a["items"][0]["kind"]["Shape"]["start_binding"]["target"],
        aid
    );

    // 容器文字绑定 → undo → 解绑
    let (_, t) = tool_call(&mut p, 10, "add", json!({"kind": "text", "text": "in box"}));
    let tid = t["id"].as_str().unwrap().to_string();
    let (e, _) = tool_call(
        &mut p,
        11,
        "update",
        json!({"ids": [tid], "container_id": bid}),
    );
    assert!(!e);
    let (_, lt) = tool_call(&mut p, 12, "list", json!({"ids": [tid]}));
    assert_eq!(lt["items"][0]["container"], bid);

    let (e, _) = tool_call(&mut p, 13, "undo", json!({}));
    assert!(!e);
    let (_, lt) = tool_call(&mut p, 14, "list", json!({"ids": [tid]}));
    assert!(
        lt["items"][0].get("container").is_none(),
        "undo 解绑容器文字: {lt}"
    );

    let (e, _) = tool_call(
        &mut p,
        15,
        "update",
        json!({"ids": [tid], "container_id": bid}),
    );
    assert!(!e);
    let (e, _) = tool_call(
        &mut p,
        16,
        "update",
        json!({"ids": [tid], "container_id": null}),
    );
    assert!(!e);
    let (e, _) = tool_call(&mut p, 17, "update", json!({"ids": [lid], "label": ""}));
    assert!(!e);
    let (_, listed) = tool_call(&mut p, 18, "list", json!({"ids": [lid]}));
    assert!(listed["items"][0].get("label").is_none());

    p.close_stdin();
    let _ = p.child.wait();
}

/// C2：创建类工具直接接受 `update` 对齐的样式 / link 字段，单条 undo 一步撤回。
#[test]
fn c2_creation_style_fields_end_to_end() {
    let mut p = McpProc::spawn(&["--mcp"]);
    p.send(&rpc(
        1,
        "initialize",
        json!({"protocolVersion": "2025-06-18"}),
    ));
    assert_eq!(p.read()["result"]["protocolVersion"], "2025-06-18");
    p.send(&json!({"jsonrpc": "2.0", "method": "notifications/initialized"}));

    p.send(&rpc(2, "tools/list", json!({})));
    let tools = p.read()["result"]["tools"].as_array().unwrap().clone();
    assert_eq!(tools.len(), 26);
    let add_def = tools.iter().find(|t| t["name"] == "add").unwrap();
    for f in [
        "kind",
        "color",
        "link",
        "sloppiness",
        "dash",
        "label",
        "start_binding",
        "fill_style",
        "stroke_width",
        "opacity",
        "grayscale",
        "crop",
    ] {
        assert!(
            add_def["inputSchema"]["properties"].get(f).is_some(),
            "add schema missing {f}"
        );
    }
    for gone in ["stroke", "width", "height"] {
        assert!(
            add_def["inputSchema"]["properties"].get(gone).is_none(),
            "add schema must not expose {gone}"
        );
    }

    let (e, a) = tool_call(
        &mut p,
        3,
        "add",
        json!({"kind": "shape",
            "shape": "rectangle", "x": 10, "y": 20, "w": 120, "h": 60,
            "color": "#112233", "fill": "#fff0aa", "fill_style": "crosshatch",
            "dash": "dashed", "sloppiness": "artist", "link": "https://example.com/item"
        }),
    );
    assert!(!e, "{a}");
    let sid = a["id"].as_str().unwrap().to_string();

    let (e, listed) = tool_call(&mut p, 4, "list", json!({"ids": [sid], "full": true}));
    assert!(!e, "{listed}");
    let it = &listed["items"][0];
    assert_eq!(it["link"], "https://example.com/item");
    assert_eq!(
        it["kind"]["Shape"]["stroke"]["color"],
        json!([17, 34, 51, 255])
    );
    assert_eq!(it["kind"]["Shape"]["fill"], json!([255, 240, 170, 255]));

    // 一次 undo 即撤掉整个创建（含样式），redo 完整恢复
    let (e, u) = tool_call(&mut p, 5, "undo", json!({}));
    assert!(!e, "{u}");
    let (_, listed) = tool_call(&mut p, 6, "list", json!({"full": true}));
    assert_eq!(listed["items"].as_array().unwrap().len(), 0);

    let (e, r) = tool_call(&mut p, 7, "redo", json!({}));
    assert!(!e, "{r}");
    let (_, listed) = tool_call(&mut p, 8, "list", json!({"full": true}));
    assert_eq!(listed["items"].as_array().unwrap().len(), 1);
    assert_eq!(listed["items"][0]["link"], "https://example.com/item");
    assert_eq!(
        listed["items"][0]["kind"]["Shape"]["stroke"]["color"],
        json!([17, 34, 51, 255])
    );

    // add_chart 创建即带系列色与手绘粗糙度
    let (e, c) = tool_call(
        &mut p,
        9,
        "add",
        json!({"kind": "chart", "labels": ["a", "b"], "values": [1, 2], "color": "#445566", "sloppiness": "artist"}),
    );
    assert!(!e, "{c}");

    // 旧别名 stroke → 不适用字段报错、无残留 item、会话继续可用
    let (e, bad) = tool_call(
        &mut p,
        10,
        "add",
        json!({"kind": "shape", "shape": "rectangle", "w": 10, "h": 10, "stroke": "#ff0000"}),
    );
    assert!(e, "expected isError for unsupported 'stroke' field");
    assert!(
        bad["error"]
            .as_str()
            .unwrap_or_default()
            .contains("not supported for kind 'shape'"),
        "{bad}"
    );
    let (_, listed) = tool_call(&mut p, 11, "list", json!({}));
    assert_eq!(listed["items"].as_array().unwrap().len(), 2);

    let (e, st) = tool_call(&mut p, 12, "stats", json!({}));
    assert!(!e, "session must stay alive after error: {st}");

    p.close_stdin();
    let _ = p.child.wait();
}
