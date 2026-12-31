//! GUI 内嵌 MCP 监听（L2）：本进程起本地 TCP 服务，`preferz-cli --mcp` 代理桥
//! 把 agent 客户端（如 Trae MCP 通道）的请求转发到这里，经 core 的
//! `rpc::handle_message` 直接操作**已打开窗口**的 `Session`，画布实时渲染。
//!
//! 握手（OpenCADStudio 模式，单一天选窗口）：
//! - 握手文件 `~/.preferz/mcp-endpoint.json`：`{"port","token","pid"}`，是
//!   「哪个窗口正被 agent 控制」的**唯一事实源**；token 防本机无关进程误连
//!   （pid 仅参考，验活靠 connect + token）。
//! - **多实例三态**（每窗口侧栏有 MCP 徽标可见可切换）：
//!   `Active`（持有握手文件，`--mcp` 连这里）/ `Standby`（监听在跑但不持有
//!   文件，文件空出时 1s 内自动认领）/ `Disabled`（用户手动关闭，不自动认领）。
//!   任意时刻至多一个 Active。启动时文件空闲/陈旧则认领；**他人活跃则本窗口
//!   默认关闭（Disabled）**——不弹窗、不抢控制权，旧窗口退出也不自动接管，
//!   直到用户手动点徽标开启。
//! - **抢占一律先问，且只由用户开启动作触发**（2026-11-12）：从**存活**实例
//!   手里夺控制权只有一条入口——用户在关闭/待命窗口点徽标「打开」。该路径
//!   登记 [`TakeoverRequest`] 并弹确认框，点「接管本窗口」才写握手文件。
//!   启动撞上他人活跃**不再弹窗**：旧行为是「新窗口一开就问要不要接管」，
//!   既打断用户，又暗示该抢控制权。文件空出（老控制方已退出）后的自动认领
//!   只对 Standby 保留；启动时默认关闭的窗口保持关闭，尊重用户未开启的状态。
//! - 连接线程先收一行 `{"token":"..."}`，校验通过回 `ok` 才进入转发循环；
//!   每个请求经 mpsc 投递 UI 线程，`ui()` 每帧轮询处理（复用 dispatch 语义，
//!   所有变更走同一条 undo 通道），回复经 per-request 通道回连接线程。
//! - 退出（Drop）时删除握手文件——仅当文件内容仍是本实例的 token
//!   （多实例：Active 退出后待命者自动认领，先退出者不得误删后来者的文件）。
//!   已建立的 `--mcp` 代理连接不因让位断开（文件只裁决新连接）。
//!
//! 线程唤醒：连接线程通过 `ctx_slot`（首帧由 `ui()` 填充的 `OnceLock`）
//! `request_repaint()` 唤醒可能休眠的 egui 事件循环。
//!
//! 测试隔离：环境变量 `PREFERZ_MCP_ENDPOINT` 覆盖握手文件路径（与 CLI 代理桩同源）。

use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use egui::{ColorImage, Context};
use preferz_core::rpc::{
    attach_server_info, handle_message, precheck, ExportReply, ExportRequest, Precheck,
    PresentAction, PresentReply, RpcDoc, RpcError, RpcImage, ScreenshotReply,
};
use preferz_fileio::{PrzFile, ViewportMeta};
use serde_json::{json, Value};

use super::*;

// ─────────────────────────── 握手文件 ───────────────────────────

/// 握手文件路径：`PREFERZ_MCP_ENDPOINT` 优先，否则 `~/.preferz/mcp-endpoint.json`。
fn endpoint_file_path() -> Option<PathBuf> {
    if let Ok(p) = std::env::var("PREFERZ_MCP_ENDPOINT") {
        return Some(PathBuf::from(p));
    }
    Some(crate::paths::preferz_dir()?.join("mcp-endpoint.json"))
}

/// 写握手文件（父目录不存在则创建）。原子性要求不高：内容一行 JSON。
fn write_endpoint_file(path: &Path, port: u16, token: &str) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let doc = json!({
        "port": port,
        "token": token,
        "pid": std::process::id(),
    });
    std::fs::write(path, doc.to_string())
}

/// 删除握手文件——仅当内容仍是本实例的 token（多实例：先退出者不误删后来者的）。
/// 静默忽略一切错误（退出路径，无意义重试）。
fn remove_endpoint_file_if_owned(path: &Path, token: &str) {
    if let Ok(content) = std::fs::read_to_string(path) {
        if content.contains(token) {
            let _ = std::fs::remove_file(path);
        }
    }
}

/// 握手文件里解析出的另一实例端点信息。
#[derive(Debug, Clone, PartialEq)]
struct EndpointInfo {
    port: u16,
    token: String,
}

/// 读并解析握手文件。缺失 / 不可读 / 坏 JSON → `None`（视作空闲，可认领覆盖）。
fn read_endpoint(path: &Path) -> Option<EndpointInfo> {
    let raw = std::fs::read_to_string(path).ok()?;
    let data: Value = serde_json::from_str(&raw).ok()?;
    Some(EndpointInfo {
        port: data.get("port")?.as_u64()? as u16,
        token: data.get("token")?.as_str()?.to_string(),
    })
}

/// 探活的分段超时：connect 在本机要么立刻成功要么立刻被拒（RST），
/// 300ms 只兜住监听 backlog 满的极端情况；握手回 `ok` 的读超时给足
/// 800ms——窗口在高负载下可能晚一点响应，误判成「已死」会导致静默夺权。
const PROBE_CONNECT_TIMEOUT: Duration = Duration::from_millis(300);
const PROBE_READ_TIMEOUT: Duration = Duration::from_millis(800);

/// 探活三态。
///
/// `Dead` 只在**有明确证据**时给出：连接被拒（GUI 退出时监听必然关闭，这是
/// 最可靠的陈旧文件信号）或对端明确回绝/断开。读超时一类说不准的情况归
/// `Unknown`——此时不静默认领，转而请用户确认（`Alive` 与 `Unknown` 都当
/// 「有人在」处理）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum OwnerProbe {
    /// 活监听 + token 匹配。
    Alive,
    /// 监听已死（或端口被别的进程复用，验活回 denied）。
    Dead,
    /// 连上了但握手没走完：无法判定存亡。
    Unknown,
}

fn probe_owner(info: &EndpointInfo) -> OwnerProbe {
    use std::net::SocketAddr;
    let addr = SocketAddr::from(([127, 0, 0, 1], info.port));
    let Ok(mut stream) = TcpStream::connect_timeout(&addr, PROBE_CONNECT_TIMEOUT) else {
        return OwnerProbe::Dead;
    };
    let _ = stream.set_read_timeout(Some(PROBE_READ_TIMEOUT));
    let Ok(mut reader) = stream.try_clone().map(BufReader::new) else {
        return OwnerProbe::Unknown;
    };
    if writeln!(stream, "{{\"token\":\"{}\"}}", info.token).is_err() {
        return OwnerProbe::Unknown;
    }
    let mut line = String::new();
    match reader.read_line(&mut line) {
        Ok(n) if n > 0 => {
            if line.trim() == "ok" {
                OwnerProbe::Alive
            } else {
                OwnerProbe::Dead // denied：端口已被别的进程复用，文件是陈旧的
            }
        }
        Ok(_) => OwnerProbe::Dead,     // 对端直接关连接：accept 线程不在了
        Err(_) => OwnerProbe::Unknown, // 超时 / 读错误：说不准，别静默夺权
    }
}

/// 握手文件相对本实例的归属态（`tick` 状态机的输入）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum EndpointState {
    /// 缺失 / 不可读 / 坏 JSON：空闲，可认领。
    Free,
    /// 内容是本实例的 token。
    Mine,
    /// 另一实例持有（活跃控制方）。
    Other,
}

fn read_endpoint_state(path: &Path, my_token: &str) -> EndpointState {
    match read_endpoint(path) {
        None => EndpointState::Free,
        Some(info) if info.token == my_token => EndpointState::Mine,
        Some(_) => EndpointState::Other,
    }
}

/// 一个等待用户确认的接管目标：另一个**存活**实例正持有握手文件。
///
/// 只由用户主动点徽标「打开」产生（启动撞上活跃实例不再生成）。只承载
/// 提示所需的展示信息（端口）。未经确认绝不写握手文件——这是
/// 「不静默切换控制权」的唯一执行点。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct TakeoverRequest {
    /// 对方监听端口（提示文案用）。
    pub(crate) port: u16,
}

/// 状态机产生的一次性用户可见事件，由 `poll_mcp` 取走转成 flash 提示。
///
/// 三态切换过去是无声的：控制权易手时两个窗口的徽标悄悄变色，用户既不知道
/// 发生了什么，也不知道 agent 的下一步操作落到了哪个窗口。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum McpNotice {
    /// 原控制窗口已退出，本窗口自动认领了握手文件。
    AutoClaimed,
    /// 另一窗口接管，本窗口让位进入待命（已建立的 agent 连接不受影响）。
    LostToOther,
    /// 用户确认接管，控制权已切到本窗口。
    TookOver,
}

/// 写握手文件并报告成败（失败只记日志：GUI 其余功能照常）。
fn claim_file(path: &Path, port: u16, token: &str) -> bool {
    write_endpoint_file(path, port, token)
        .map_err(|e| log::warn!("MCP 握手文件写入失败: {e}"))
        .is_ok()
}

/// 启动归属决策的结果（`start()` 与单测共用）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct StartupDecision {
    /// 是否持有握手文件（Active 态）。
    active: bool,
    /// 是否以「用户关闭」态启动：他人活跃时为真，抑制自动认领，
    /// 也不生成接管确认框（等用户手动点徽标开启）。
    user_disabled: bool,
}

/// 启动归属决策（`start()` 与单测共用）：
///
/// - 无文件 / 坏 JSON → 直接认领（没人在，谈不上切换）；
/// - 文件是自己的（新 token 下不可能，防御性收敛）→ 认领；
/// - 他人**存活或存亡不明** → 不写文件、**本窗口 MCP 默认关闭**（不弹窗、
///   不自动认领）；用户之后手动点徽标开启才走 `request_takeover` 弹确认框；
/// - 他人已死 → 清陈旧 + 认领（崩溃残留自愈，无活实例可打扰）。
fn decide_startup(path: &Path, port: u16, token: &str) -> StartupDecision {
    let claimed = |active| StartupDecision {
        active,
        user_disabled: false,
    };
    match read_endpoint(path) {
        None => claimed(claim_file(path, port, token)),
        Some(info) if info.token == token => claimed(true),
        Some(info) => match probe_owner(&info) {
            OwnerProbe::Dead => {
                let _ = std::fs::remove_file(path);
                claimed(claim_file(path, port, token))
            }
            OwnerProbe::Alive | OwnerProbe::Unknown => StartupDecision {
                active: false,
                user_disabled: true,
            },
        },
    }
}

// ─────────────────────────── 服务器 ───────────────────────────

/// 一条从连接线程投递到 UI 线程的请求：原始 JSON 行 + 回包通道。
/// 回包为空字符串表示"通知，无协议帧"。
pub(crate) struct McpRequest {
    line: String,
    reply: Sender<String>,
}

/// GUI 内嵌 MCP 服务器句柄。`PReferZApp` 持有 `Option<McpServe>`；
/// Drop 删除握手文件。
///
/// **三态**：`active`（持有握手文件，被 agent 控制）× `user_disabled`
/// （用户手动关闭，抑制自动认领）组合出 Active / Standby / Disabled。
pub(crate) struct McpServe {
    /// UI 线程每帧 `try_recv` 的请求队列。
    rx: Receiver<McpRequest>,
    /// 首帧由 `ui()` 填充的 egui Context，连接线程用它 request_repaint 唤醒 UI。
    ctx_slot: Arc<OnceLock<Context>>,
    endpoint_path: PathBuf,
    token: String,
    /// 本实例监听端口（写握手文件用）。
    port: u16,
    /// 当前是否持有握手文件（Active 态）。
    active: bool,
    /// 用户手动关闭：文件空出也不自动认领（Standby 与 Disabled 的分界）。
    user_disabled: bool,
    /// 待用户确认的接管请求。非空 → 弹确认框（`render_mcp_takeover_prompt`），
    /// 确认才写握手文件。只有「用户点徽标申请接管」一个入口会置位；启动
    /// 不再生成，tick 也不会自己造一个出来（否则每秒打断用户）。
    takeover_prompt: Option<TakeoverRequest>,
    /// 待上报的一次性状态事件（flash），`poll_mcp` 每帧取走。
    notice: Option<McpNotice>,
    /// 上次 tick 时刻（状态机轮询节流）。
    last_tick: Instant,
}

/// 状态机轮询周期：让位 / 认领 / 自愈的最大延迟。
const ENDPOINT_POLL_INTERVAL: Duration = Duration::from_secs(1);

impl McpServe {
    /// 启动监听并按握手文件现状决定初始态（Active 认领 / Disabled 默认关闭）。
    /// 失败返回 `None`（端口/文件系统问题，记日志即可，不影响 GUI 其余功能）。
    pub(crate) fn start() -> Option<McpServe> {
        let endpoint_path = endpoint_file_path()?;
        let listener = TcpListener::bind(("127.0.0.1", 0)).ok()?;
        let port = listener.local_addr().ok()?.port();
        // token：uuid v4 简单格式 = 32 hex 字符（无 rand 依赖，core 已带 uuid）。
        let token = ItemId::new_v4().simple().to_string();

        // 启动归属决策：文件空闲/陈旧 → 认领；他人活跃（或存亡不明）→ 本窗口
        // 默认关闭（不弹窗、不抢控制权），用户手动点徽标开启才申请接管。
        let startup = decide_startup(&endpoint_path, port, &token);

        let (tx, rx) = mpsc::channel::<McpRequest>();
        let ctx_slot: Arc<OnceLock<Context>> = Arc::new(OnceLock::new());
        let accept_ctx = ctx_slot.clone();
        let accept_token = token.clone();

        std::thread::Builder::new()
            .name("mcp-accept".into())
            .spawn(move || {
                for stream in listener.incoming() {
                    let Ok(stream) = stream else { break };
                    let tx = tx.clone();
                    let ctx_slot = accept_ctx.clone();
                    let token = accept_token.clone();
                    std::thread::Builder::new()
                        .name("mcp-conn".into())
                        .spawn(move || handle_connection(stream, &token, tx, ctx_slot))
                        .ok();
                }
            })
            .ok()?;

        Some(McpServe {
            rx,
            ctx_slot,
            endpoint_path,
            token,
            port,
            active: startup.active,
            user_disabled: startup.user_disabled,
            takeover_prompt: None,
            notice: None,
            last_tick: Instant::now(),
        })
    }

    /// 首帧填入 egui Context（连接线程据此 request_repaint）。
    pub(crate) fn set_ctx(&self, ctx: &Context) {
        let _ = self.ctx_slot.set(ctx.clone());
    }

    /// UI 线程每帧轮询：取走请求 → GuiDoc 处理 → 回包 → repaint。
    pub(crate) fn poll(&self) -> Vec<McpRequest> {
        let mut out = Vec::new();
        while let Ok(req) = self.rx.try_recv() {
            out.push(req);
        }
        out
    }

    /// 状态机 tick（`poll_mcp` 每帧调，内部 1s 节流）：多实例归属收敛。
    pub(crate) fn tick(&mut self) {
        if self.last_tick.elapsed() < ENDPOINT_POLL_INTERVAL {
            return;
        }
        self.last_tick = Instant::now();
        let state = read_endpoint_state(&self.endpoint_path, &self.token);
        self.apply_state(state);
    }

    /// 状态转移（纯逻辑，单测直接驱动）：
    /// - Free + Active：文件被外力删了 → 重写自愈；
    /// - Free + Standby（非用户关闭）：控制方**已退出** → 自动认领 + flash 提示
    ///   （无活实例可打扰，不算静默抢占）；
    /// - Free + Disabled：用户关的 → 不动；
    /// - Mine：文件是我们的（含启动竞态收敛）→ 置 Active；
    /// - Other + Active：别的窗口确认接管了 → 让位成 Standby + flash 提示。
    ///   tick 从不主动弹接管确认框：那会在用户专心干活时每秒打断一次。
    fn apply_state(&mut self, state: EndpointState) {
        match state {
            EndpointState::Free => {
                if self.active {
                    if write_endpoint_file(&self.endpoint_path, self.port, &self.token).is_err() {
                        log::warn!("MCP 握手文件自愈重写失败: {}", self.endpoint_path.display());
                    }
                } else if !self.user_disabled {
                    self.claim();
                    if self.active {
                        // 对方的窗口先退出了：接管询问已无意义，别让陈旧弹窗
                        // 留在屏幕上说「另一窗口正被控制」。
                        self.takeover_prompt = None;
                        self.notice = Some(McpNotice::AutoClaimed);
                    }
                }
            }
            EndpointState::Mine => {
                self.active = true;
                self.takeover_prompt = None;
            }
            EndpointState::Other => {
                if self.active {
                    self.active = false;
                    self.notice = Some(McpNotice::LostToOther);
                }
            }
        }
    }

    /// 写握手文件夺取控制权（待命认领与用户确认接管共用；`--mcp` 只认文件）。
    /// 显式接管时原 Active 实例下一秒 tick 读到 Other 自动让位，
    /// **其已建立的 `--mcp` 代理连接不受影响**（文件只裁决新连接），
    /// 所以正在跑的那条 agent 会话不会被这里掐断。
    fn claim(&mut self) {
        if claim_file(&self.endpoint_path, self.port, &self.token) {
            self.active = true;
            self.user_disabled = false;
        }
    }

    /// 徽标点击「打开」语义（**唯一的接管确认入口**）：**先问再切**。
    ///
    /// 有存活（或存亡不明）的他人持有 → 只登记接管请求，等确认框；
    /// 文件空闲/陈旧/已是本实例 → 立即认领（没有活实例可打扰）。
    /// 点击本身代表用户明确要开启 MCP，故先清掉「启动默认关闭」标记：
    /// 若确认框挂着期间对方退出，Standby 语义会自动完成认领并收起弹窗，
    /// 不会留下一个仍说「另一窗口正被控制」的陈旧提示。
    pub(crate) fn request_takeover(&mut self) {
        if self.active {
            return;
        }
        self.user_disabled = false;
        // 他人持有且不是「有证据证明已死」→ 拦下来问用户。
        let blocked = read_endpoint(&self.endpoint_path)
            .filter(|info| info.token != self.token && probe_owner(info) != OwnerProbe::Dead);
        match blocked {
            Some(info) => self.takeover_prompt = Some(TakeoverRequest { port: info.port }),
            None => self.claim(),
        }
    }

    /// 用户确认接管：写握手文件，原 Active 下一秒让位。
    pub(crate) fn confirm_takeover(&mut self) {
        self.takeover_prompt = None;
        self.claim();
        if self.active {
            self.notice = Some(McpNotice::TookOver);
        }
    }

    /// 用户拒绝接管（含关掉确认框）：保持原状态，什么都不动。
    pub(crate) fn decline_takeover(&mut self) {
        self.takeover_prompt = None;
    }

    /// 待确认的接管目标（`None` = 无弹窗）。
    pub(crate) fn takeover_prompt(&self) -> Option<TakeoverRequest> {
        self.takeover_prompt
    }

    /// 取走一次性状态事件（flash 提示）。
    pub(crate) fn take_notice(&mut self) -> Option<McpNotice> {
        self.notice.take()
    }

    /// 徽标点击「关闭」语义：释放文件并标记用户关闭（不再自动认领）。
    pub(crate) fn toggle_off(&mut self) {
        remove_endpoint_file_if_owned(&self.endpoint_path, &self.token);
        self.active = false;
        self.user_disabled = true;
        self.takeover_prompt = None;
    }

    pub(crate) fn is_active(&self) -> bool {
        self.active
    }

    pub(crate) fn is_disabled(&self) -> bool {
        self.user_disabled
    }

    pub(crate) fn port(&self) -> u16 {
        self.port
    }
}

impl Drop for McpServe {
    fn drop(&mut self) {
        remove_endpoint_file_if_owned(&self.endpoint_path, &self.token);
    }
}

/// 单连接循环：token 验活 → 逐行转发。UI 线程消失（应用退出）时
/// `reply.send` 失败，连接自然收尾。
fn handle_connection(
    stream: std::net::TcpStream,
    token: &str,
    tx: Sender<McpRequest>,
    ctx_slot: Arc<OnceLock<Context>>,
) {
    let _ = stream.set_nodelay(true);
    let mut reader = match stream.try_clone() {
        Ok(r) => BufReader::new(r),
        Err(_) => return,
    };

    // auth：第一行 {"token":"..."}；不符回 "denied" 并断开。
    let mut line = String::new();
    match reader.read_line(&mut line) {
        Ok(n) if n > 0 => {}
        _ => return,
    }
    let auth: Value = serde_json::from_str(line.trim()).unwrap_or(Value::Null);
    if auth.get("token").and_then(Value::as_str) != Some(token) {
        let _ = writeln!(&stream, "denied");
        return;
    }
    if writeln!(&stream, "ok").is_err() {
        return;
    }

    loop {
        let mut line = String::new();
        match reader.read_line(&mut line) {
            Ok(0) | Err(_) => break,
            Ok(_) => {}
        }
        let (reply_tx, reply_rx) = mpsc::channel::<String>();
        let req = McpRequest {
            line: line.trim_end().to_string(),
            reply: reply_tx,
        };
        if tx.send(req).is_err() {
            break;
        }
        // 唤醒可能休眠的 egui 事件循环（首帧前 ctx 未填充则跳过）。
        if let Some(ctx) = ctx_slot.get() {
            ctx.request_repaint();
        }
        match reply_rx.recv() {
            // 通知：无协议帧，直接继续读下一行
            Ok(resp) if resp.is_empty() => {}
            Ok(resp) => {
                if writeln!(&stream, "{resp}").is_err() {
                    break;
                }
            }
            // UI 线程已关闭（应用退出）
            Err(_) => break,
        }
    }
}

// ─────────────────────────── RpcDoc 适配器 ───────────────────────────

/// GUI 侧的 [`RpcDoc`] 实现：把 core dispatch 接到已打开窗口的
/// `Session` / `current_file` / 纹理缓存上。open 复用 `finish_load`
/// （flash / recent / autosave 检测全同步），save 同步写（MCP 响应需要
/// 真实成败，不走后台保存）。
struct GuiDoc<'a> {
    app: &'a mut PReferZApp,
    ctx: Context,
}

impl RpcDoc for GuiDoc<'_> {
    fn session(&mut self) -> &mut Session {
        &mut self.app.session
    }

    fn path(&self) -> Option<&Path> {
        self.app.current_file.as_deref()
    }

    fn reset(&mut self) {
        // 与 GUI「新建画布」完全同语义（含释放当前文档写锁、清只读/同步态）。
        self.app.reset_canvas(&self.ctx);
    }

    fn open_path(&mut self, path: &Path) -> Result<usize, RpcError> {
        // 同步加载（SQLite 读 + 图片解码在本线程）：MCP 调用频度低，
        // 换取响应即真实结果的简单语义。
        let outcome = PrzFile::open_read_only(path)
            .and_then(|prz| prz.load_scene())
            .map_err(|e| format!("open failed: {e}"));
        match outcome {
            Ok((scene, images, viewport_meta)) => {
                self.app.finish_load(
                    &self.ctx,
                    LoadOutcome {
                        path: path.to_path_buf(),
                        result: Ok((scene, images, viewport_meta)),
                        decoded: HashMap::new(),
                    },
                );
                Ok(self.app.session.scene.items.len())
            }
            Err(e) => {
                // 失败也走 finish_load：复用 FlashOpenFailed 提示。
                self.app.finish_load(
                    &self.ctx,
                    LoadOutcome {
                        path: path.to_path_buf(),
                        result: Err(e.clone()),
                        decoded: HashMap::new(),
                    },
                );
                Err(RpcError::new(e))
            }
        }
    }

    fn save_path(&mut self, target: Option<&Path>) -> Result<PathBuf, RpcError> {
        let target_path = match target {
            Some(p) => p.to_path_buf(),
            None => self
                .app
                .current_file
                .clone()
                .ok_or_else(|| RpcError::new("no current file; pass a path to save"))?,
        };
        // 写锁仲裁（ADR-0009 / T5）：只读窗口不能写回同一文档；另存为/新文档
        // 先取目标路径的排他锁，被占则结构化 busy 拒绝（不覆盖对方）。
        let same_doc = self.app.current_file.as_deref() == Some(target_path.as_path());
        if same_doc {
            if let DocLockState::ReadOnly { holder } = &self.app.doc_lock {
                return Err(document_busy_error(&target_path, *holder));
            }
        }
        // 保存前兜底校验（ADR-0009 / T6）：写回当前文档前对比磁盘签名，
        // 外部修改命中则结构化 `document_changed`（不覆盖对方写入）。
        if same_doc && self.app.disk_changed_since_open(&target_path) {
            return Err(document_changed_error(&target_path));
        }
        let holds_target_lock = matches!(
            &self.app.doc_lock,
            DocLockState::Writable(lock) if lock.doc_path() == target_path.as_path()
        );
        // 锁文件不可用的降级态按旧行为直接写（同 GUI 保存路径）
        let degraded = same_doc && matches!(&self.app.doc_lock, DocLockState::Unavailable);
        let mut new_lock = None;
        if !holds_target_lock && !degraded {
            let state = acquire_lock_state(&target_path);
            if let DocLockState::ReadOnly { holder } = &state {
                return Err(document_busy_error(&target_path, *holder));
            }
            new_lock = Some(state);
        }
        // 同 start_save_common 的图片收集（key 转字符串以匹配 sqlar name）。
        let mut images: HashMap<String, std::sync::Arc<Vec<u8>>> = HashMap::new();
        for item in &self.app.session.scene.items {
            if let ItemKind::Pixmap { texture_id, .. } = &item.kind {
                if let Some(bytes) = self.app.image_bytes(*texture_id) {
                    images.insert(texture_id.to_string(), bytes);
                }
            }
        }
        let viewport = ViewportMeta {
            pan_x: self.app.session.viewport.pan.x,
            pan_y: self.app.session.viewport.pan.y,
            zoom: self.app.session.viewport.zoom,
        };
        // 同后台保存的连接策略：文件已存在则接管，否则新建初始化 schema。
        let result = (|| {
            let mut prz = if target_path.exists() {
                PrzFile::open(&target_path)
                    .map_err(|e| RpcError::new(format!("open failed: {e}")))?
            } else {
                PrzFile::create(&target_path)
                    .map_err(|e| RpcError::new(format!("create failed: {e}")))?
            };
            prz.save_scene_shared(&self.app.session.scene, &images, viewport)
                .map_err(|e| RpcError::new(format!("save failed: {e}")))
        })();
        match result {
            Ok(()) => {
                let prev_current = self.app.current_file.clone();
                self.app.flash(fill(
                    t(self.app.lang, T::FlashSaved),
                    &[target_path.display().to_string()],
                ));
                self.app.current_file = Some(target_path.clone());
                self.app.dirty = false;
                self.app.autosave_dirty_since = None;
                // 另存为/新文档成功：写锁切到新文档，只读态与跟随同步态复位
                if let Some(state) = new_lock {
                    self.app.doc_lock = state;
                    self.app.readonly_prompt = ReadOnlyPrompt::None;
                    self.app.readonly_notice_seen = None;
                }
                self.app.doc_sync.reset();
                self.app.doc_disk_sig = DiskSig::of(&target_path);
                remove_stale_autosave(&target_path);
                // 另存为换了路径：旧文档的本窗口只读草稿不再有意义
                if let Some(prev) = prev_current
                    .as_deref()
                    .filter(|p| *p != target_path.as_path())
                {
                    let _ = std::fs::remove_file(readonly_autosave_path_for(prev));
                }
                Ok(target_path)
            }
            Err(e) => {
                self.app.flash(fill(
                    t(self.app.lang, T::FlashSaveFailed),
                    std::slice::from_ref(&e.message),
                ));
                Err(e)
            }
        }
    }

    /// 同步读取 + 解码 + 纹理注册：与 `finish_import` 的资产接线一致
    /// （纹理 + bytes/rgba/size 三缓存），但不在宿主里创建 item——由
    /// add(kind=image) 走 AddItem undo 通道创建。MCP 调用频度低，
    /// 同步解码可接受（open_path 同语义）。
    fn load_image(&mut self, path: &Path) -> Result<RpcImage, RpcError> {
        let raw =
            std::fs::read(path).map_err(|e| RpcError::new(format!("read image failed: {e}")))?;
        let (bytes, img) = crate::image_util::orient_and_reencode_for_storage(&raw)
            .map_err(|e| RpcError::new(format!("decode failed: {e}")))?;
        let (width, height) = img.dimensions();
        let rgba = img.to_rgba8().into_vec();

        let texture_id = self.app.next_texture_id;
        self.app.next_texture_id += 1;
        let handle = super::display_texture_handle(
            &self.ctx,
            format!("img_{}", texture_id),
            &rgba,
            width,
            height,
            super::MAX_DISPLAY_TEXTURE_DIM,
        );
        self.app.texture_cache.insert(texture_id, handle);
        self.app
            .store_image_bytes(texture_id, std::sync::Arc::new(bytes));
        self.app.dirty_images.insert(texture_id);
        self.app
            .rgba_pixel_cache
            .insert(texture_id, std::sync::Arc::new(rgba));
        self.app.rgba_size_cache.insert(texture_id, (width, height));
        Ok(RpcImage {
            texture_id,
            filename: Some(path.to_string_lossy().to_string()),
            width,
            height,
        })
    }

    /// 同步 capture 契约下无法实现：截图回图要等渲染完成后的回调才到达。
    /// 真实截图请求由 `poll_mcp` 截获走两拍异步（MCP `tools/call`
    /// 框架）；裸 JSONL `{"cmd":"screenshot"}` 会落到这里，结构化报错指路。
    fn capture_screenshot(&mut self, _max_width: Option<u32>) -> Result<ScreenshotReply, RpcError> {
        Err(RpcError::new(
            "screenshot is only available via the MCP 'screenshot' tool \
             (tools/call framing)",
        ))
    }

    /// X1 `export`：GUI 宿主离屏渲染并写文件（PNG/SVG），复用导出对话框管线。
    fn export_image(&mut self, req: &ExportRequest) -> Result<ExportReply, RpcError> {
        let ctx = self.ctx.clone();
        self.app
            .export_image_to_file(&ctx, req)
            .map_err(RpcError::new)
    }

    /// X2 `present`：演示模式与翻页（全屏切换、逐页适配都在 GUI 窗口里）。
    fn present_control(&mut self, action: PresentAction) -> Result<PresentReply, RpcError> {
        let ctx = self.ctx.clone();
        self.app
            .present_control(&ctx, action)
            .map_err(RpcError::new)
    }

    /// X3 `paste`：直接读应用内剪贴板缓冲（与 GUI Ctrl+V 共享同源快照）。
    fn clipboard_items(&mut self) -> Result<Vec<preferz_core::item::Item>, RpcError> {
        Ok(self.app.clipboard_items.clone())
    }

    /// X3 `copy`：写入应用内缓冲，单张图片时同步写系统剪贴板像素并采样 CB1 令牌。
    fn set_clipboard_items(
        &mut self,
        items: Vec<preferz_core::item::Item>,
    ) -> Result<(), RpcError> {
        self.app.store_copied_items(items);
        self.ctx.request_repaint();
        Ok(())
    }
}

// ─────────────────────────── 主题默认色注入 ───────────────────────────

/// 把当前默认色注入 `tools/call` 请求——仅当调用方**未显式给色**时：
/// MCP 画的东西观感与手绘新元素一致（`default_stroke` 是基色墨，渲染时才按
/// 主题套滤镜），显式颜色一律不覆盖。纯函数，单测直接驱动。
///
/// C 合并后只处理 `add`：`kind=shape`/`mermaid` 注入 `color`+`stroke_width`，
/// `kind=text` 注入 `color`。headless 降级模式不经过这里（协议层固定基色默认）。
pub(crate) fn inject_theme_defaults(line: &str, default_stroke: &StrokeStyle) -> String {
    let Ok(mut req) = serde_json::from_str::<Value>(line) else {
        return line.to_string(); // 坏帧原样透传，handle_message 负责报 parse error
    };
    // 工具名在 params.name（不在 arguments 里）；不在目标集 / 无 arguments → 透传
    let Some(name) = req
        .get("params")
        .and_then(|p| p.get("name"))
        .and_then(Value::as_str)
        .map(str::to_string)
    else {
        return line.to_string();
    };
    if name != "add" {
        return line.to_string();
    }
    let Some(args) = req
        .get_mut("params")
        .and_then(|p| p.get_mut("arguments"))
        .and_then(Value::as_object_mut)
    else {
        return line.to_string();
    };
    let Some(kind) = args.get("kind").and_then(Value::as_str).map(str::to_string) else {
        return line.to_string();
    };
    let color = json!([
        default_stroke.color[0],
        default_stroke.color[1],
        default_stroke.color[2],
        default_stroke.color[3],
    ]);
    let mut pairs: Vec<(&str, Value)> = Vec::new();
    match kind.as_str() {
        "text" => pairs.push(("color", color)),
        "shape" | "mermaid" => {
            pairs.push(("color", color));
            pairs.push(("stroke_width", json!(default_stroke.width as f64)));
        }
        _ => return line.to_string(),
    }
    let mut touched = false;
    for (key, value) in pairs {
        if !args.contains_key(key) || args.get(key).is_some_and(Value::is_null) {
            args.insert(key.to_string(), value);
            touched = true;
        }
    }
    if !touched {
        return line.to_string();
    }
    serde_json::to_string(&req).unwrap_or_else(|_| line.to_string())
}

// ─────────────────────────── MCP 截图（两拍异步） ───────────────────────────

/// 一条等待回图的截图请求（两拍异步的"拍间"状态）。
///
/// `poll_mcp` 截获 `tools/call screenshot` 后：调 `Context::request_screenshot`
/// 挂一次性回调（egui 0.37 用 `ScreenshotCallback` 取代了旧的
/// `Event::Screenshot` 加 `UserData` token 配对）。eframe 在**下一帧渲染完成后**
/// 回调它——回调里直接做 PNG 编码并回包（glow 后端下回调发生在 UI 线程的绘制阶段）。
///
/// `claimed` 是「谁有权回包」的仲裁标志：回调与超时兜底竞争同一个原子量，
/// 保证只回一次包（否则连接线程会收到两帧同 id 的响应）。
///
/// 超时兜底：窗口彻底不渲染（关闭中）时回调永不到达，回结构化错误而非挂死
/// 连接线程。
pub(crate) struct PendingScreenshot {
    req_id: Value,
    reply: Sender<String>,
    /// 回包仲裁：`false → true` 的成功者才有权回包。
    claimed: Arc<AtomicBool>,
    deadline: Instant,
}

/// 截图超时上限。可见窗口下一帧即回图，只有不渲染才等满。
const SCREENSHOT_TIMEOUT: Duration = Duration::from_secs(3);

/// `poll_mcp` 对一行请求的识别结果。
#[derive(Debug)]
enum ScreenshotIntent {
    /// 非截图请求：走常规 `handle_message` 同步路径。
    None,
    /// 合法截图请求：发 ViewportCommand 后等回图帧。
    Capture {
        req_id: Value,
        max_width: Option<u32>,
    },
    /// 是截图请求但参数非法：立即回 isError 帧（不占用等待队列）。
    Reject { req_id: Value, message: String },
}

/// 识别一行是否为 `tools/call screenshot` 并校验参数。坏帧（非 JSON 等）、
/// 通知（无 `id`）与未过协议预检的请求（错误版本 / 缺现代 `_meta` 必填项）
/// 一律返回 [`ScreenshotIntent::None`] 交回 `handle_message`：通知被静默丢弃
/// （空串回包，不写帧），协议错误按标准错误帧返回（如 `-32022` 带 `error.data`）。
/// 旁路只在真正合法的截图请求上截获。
fn parse_screenshot_intent(line: &str) -> ScreenshotIntent {
    let Ok(req) = serde_json::from_str::<Value>(line) else {
        return ScreenshotIntent::None;
    };
    if req.get("method").and_then(Value::as_str) != Some("tools/call") {
        return ScreenshotIntent::None;
    }
    if req
        .get("params")
        .and_then(|p| p.get("name"))
        .and_then(Value::as_str)
        != Some("screenshot")
    {
        return ScreenshotIntent::None;
    }
    // 旁路拦截必须先过与主路径同源的协议预检：批次/缺 method/通知/id 类型/
    // 现代 `_meta`（版本 + clientCapabilities）判定全部复用 [precheck]。
    if !matches!(precheck(&req), Precheck::Proceed { .. }) {
        return ScreenshotIntent::None;
    }
    let req_id = req.get("id").cloned().unwrap_or(Value::Null);
    // max_width：可省略；给了必须是正有限数（u32 范围内）。
    let raw = req
        .get("params")
        .and_then(|p| p.get("arguments"))
        .and_then(|a| a.get("max_width"));
    let max_width = match raw {
        None | Some(Value::Null) => None,
        Some(v) => match v.as_f64() {
            Some(n) if n.is_finite() && n > 0.0 && n <= f64::from(u32::MAX) => Some(n as u32),
            _ => {
                return ScreenshotIntent::Reject {
                    req_id,
                    message: "'max_width' must be a positive finite number".to_string(),
                }
            }
        },
    };
    ScreenshotIntent::Capture { req_id, max_width }
}

/// 手写 base64（标准字母表 + padding）：PNG 字节 → MCP image content。
/// 零新依赖惯例，正确性由 round-trip 单测把关。
fn base64_encode(data: &[u8]) -> String {
    const TBL: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    let (chunks, rem) = data.as_chunks::<3>();
    for c in chunks {
        let n = (u32::from(c[0]) << 16) | (u32::from(c[1]) << 8) | u32::from(c[2]);
        for shift in [18, 12, 6, 0] {
            out.push(TBL[((n >> shift) & 63) as usize] as char);
        }
    }
    match *rem {
        [a] => {
            let n = u32::from(a) << 16;
            out.push(TBL[((n >> 18) & 63) as usize] as char);
            out.push(TBL[((n >> 12) & 63) as usize] as char);
            out.push('=');
            out.push('=');
        }
        [a, b] => {
            let n = (u32::from(a) << 16) | (u32::from(b) << 8);
            out.push(TBL[((n >> 18) & 63) as usize] as char);
            out.push(TBL[((n >> 12) & 63) as usize] as char);
            out.push(TBL[((n >> 6) & 63) as usize] as char);
            out.push('=');
        }
        _ => {}
    }
    out
}

/// 截图回调拿到的帧缓冲 RGBA（glow `glReadPixels` + Y 翻转，已含
/// 背景合成）→ PNG 字节。可选 `max_width` 等比降采样（Triangle 滤镜）控制
/// 回给 LLM 的体积。
fn encode_screenshot_png(
    image: &ColorImage,
    max_width: Option<u32>,
) -> Result<ScreenshotReply, String> {
    let (w, h) = (image.width() as u32, image.height() as u32);
    if w == 0 || h == 0 {
        return Err("screenshot is empty (window not rendered?)".to_string());
    }
    let mut rgba: Vec<u8> = Vec::with_capacity(image.pixels().len() * 4);
    for c in image.pixels() {
        rgba.extend_from_slice(&[c.r(), c.g(), c.b(), c.a()]);
    }
    let (w, h, rgba) = match max_width {
        Some(max_w) if max_w > 0 && w > max_w => {
            let src = image::RgbaImage::from_raw(w, h, rgba)
                .ok_or_else(|| "screenshot buffer size mismatch".to_string())?;
            let new_h = ((h as f32 * max_w as f32 / w as f32) as u32).max(1);
            let resized =
                image::imageops::resize(&src, max_w, new_h, image::imageops::FilterType::Triangle);
            (max_w, new_h, resized.into_raw())
        }
        _ => (w, h, rgba),
    };
    let mut png = Vec::new();
    let encoder = image::codecs::png::PngEncoder::new(std::io::Cursor::new(&mut png));
    image::ImageEncoder::write_image(encoder, &rgba, w, h, image::ExtendedColorType::Rgba8)
        .map_err(|e| format!("png encode failed: {e}"))?;
    Ok(ScreenshotReply {
        png,
        width: w,
        height: h,
    })
}

/// 截图成功 → MCP result：image content（base64 PNG）+ 尺寸摘要 text。
fn screenshot_result_frame(req_id: &Value, shot: &ScreenshotReply) -> String {
    let mut result = json!({
        "content": [
            {
                "type": "image",
                "data": base64_encode(&shot.png),
                "mimeType": "image/png",
            },
            {
                "type": "text",
                "text": format!("{}x{} PNG, {} bytes", shot.width, shot.height, shot.png.len()),
            },
        ],
        "isError": false,
        "resultType": "complete",
    });
    attach_server_info(&mut result);
    json!({ "jsonrpc": "2.0", "id": req_id, "result": result }).to_string()
}

/// 截图失败 → isError result（工具级失败语义，会话不被单次调用杀死）。
fn screenshot_error_frame(req_id: &Value, message: &str) -> String {
    let mut result = json!({
        "content": [ { "type": "text", "text": message } ],
        "isError": true,
        "resultType": "complete",
    });
    attach_server_info(&mut result);
    json!({ "jsonrpc": "2.0", "id": req_id, "result": result }).to_string()
}

// ─────────────────────────── 逻辑钩子接线 ───────────────────────────

impl PReferZApp {
    /// `App::logic()` 每帧调用（含最小化/隐藏窗口——eframe 0.36 在 UI pass
    /// 不跑时仍调 logic，`request_repaint` 可唤醒）：处理 MCP 请求。
    /// 放在 logic 而非 ui，保证 agent 在窗口最小化时也能操作画布。
    pub(crate) fn poll_mcp(&mut self, ctx: &Context) {
        let (reqs, notice, port) = {
            let Some(serve) = self.mcp.as_mut() else {
                return;
            };
            // 每帧无条件填充（OnceLock 幂等）：连接线程要靠它 request_repaint
            // 唤醒休眠的事件循环；若等"有请求时"才填，首个请求恰好无人唤醒。
            serve.set_ctx(ctx);
            // 多实例归属状态机（1s 节流）：让位 / 认领 / 自愈。
            serve.tick();
            (serve.poll(), serve.take_notice(), serve.port())
        };
        // 状态跳变不再无声：认领 / 让位 / 接管各弹一条 flash。
        if let Some(notice) = notice {
            let msg = match notice {
                McpNotice::AutoClaimed => t(self.lang, T::FlashMcpAutoClaimed).to_string(),
                McpNotice::LostToOther => t(self.lang, T::FlashMcpLostToOther).to_string(),
                McpNotice::TookOver => fill(
                    t(self.lang, T::FlashMcpTookOver),
                    std::slice::from_ref(&port.to_string()),
                ),
            };
            self.flash(msg);
        }
        for req in reqs {
            // 截图请求截获：不走同步 handle_message——回图在后续帧
            // （request_screenshot → 渲染完成 → 回调拿到像素）。
            match parse_screenshot_intent(&req.line) {
                ScreenshotIntent::Capture { req_id, max_width } => {
                    // 回包仲裁标志：截图回调与超时兜底竞争同一个原子量，
                    // 保证同一个请求 id 只回一帧。
                    let claimed = Arc::new(AtomicBool::new(false));
                    let cb_claimed = claimed.clone();
                    let cb_req_id = req_id.clone();
                    let cb_reply = req.reply.clone();
                    ctx.request_screenshot(move |image| {
                        // 回调在绘制阶段触发（UI 线程）：PNG 编码后直接回包。
                        if cb_claimed
                            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
                            .is_err()
                        {
                            return; // 超时兜底已回过包
                        }
                        let frame = match encode_screenshot_png(&image, max_width) {
                            Ok(shot) => screenshot_result_frame(&cb_req_id, &shot),
                            Err(e) => screenshot_error_frame(&cb_req_id, &e),
                        };
                        let _ = cb_reply.send(frame);
                    });
                    self.mcp_pending_shots.push(PendingScreenshot {
                        req_id,
                        reply: req.reply,
                        claimed,
                        deadline: Instant::now() + SCREENSHOT_TIMEOUT,
                    });
                    ctx.request_repaint();
                }
                ScreenshotIntent::Reject { req_id, message } => {
                    let _ = req.reply.send(screenshot_error_frame(&req_id, &message));
                }
                ScreenshotIntent::None => {
                    // 主题默认色注入（在借用 self 之前取出快照）。
                    let default_stroke = self.default_stroke;
                    let line = inject_theme_defaults(&req.line, &default_stroke);
                    // open / new 会清空 undo 栈，不能因栈深变化误置脏。
                    let is_reset_cmd = serde_json::from_str::<Value>(&line)
                        .ok()
                        .and_then(|v| {
                            v.get("cmd")
                                .and_then(Value::as_str)
                                .or_else(|| {
                                    v.get("method")
                                        .and_then(Value::as_str)
                                        .filter(|m| *m == "tools/call")
                                        .and_then(|_| {
                                            v.pointer("/params/name").and_then(Value::as_str)
                                        })
                                })
                                .map(str::to_string)
                        })
                        .is_some_and(|n| n == "open" || n == "new");
                    let revision_before = self.session.undo_stack.revision();
                    let text = {
                        let mut doc = GuiDoc {
                            app: self,
                            ctx: ctx.clone(),
                        };
                        let resp = handle_message(&mut doc, &line);
                        match resp {
                            Some(v) => serde_json::to_string(&v).unwrap_or_default(),
                            None => String::new(),
                        }
                    };
                    // core 内的 session.push 不经过 push_cmd：历史版本变化时补齐 dirty 与 autosave 计时。
                    if !is_reset_cmd && self.session.undo_stack.revision() != revision_before {
                        self.mark_dirty();
                    }
                    ctx.request_repaint();
                    let _ = req.reply.send(text);
                }
            }
        }
        // 收割等待中的截图（无论本帧有没有新请求）。
        self.harvest_screenshots();
    }

    /// 清理等待队列：已回包的条目直接丢弃；超时未回包的（窗口彻底不渲染，
    /// egui 回调永不到达）→ 结构化错误回包。
    fn harvest_screenshots(&mut self) {
        if self.mcp_pending_shots.is_empty() {
            return;
        }
        let now = Instant::now();
        let mut remaining = Vec::new();
        for pending in self.mcp_pending_shots.drain(..) {
            // 截图回调已回包 → 无需再管。
            if pending.claimed.load(Ordering::Acquire) {
                continue;
            }
            if now < pending.deadline {
                remaining.push(pending);
                continue;
            }
            // 超时：抢到仲裁权才回包（可能与回调同帧竞争）。
            if pending
                .claimed
                .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
                .is_ok()
            {
                let _ = pending.reply.send(screenshot_error_frame(
                    &pending.req_id,
                    "screenshot timed out: the window is not rendering; \
                     restore it and retry",
                ));
            }
        }
        self.mcp_pending_shots = remaining;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn endpoint_file_roundtrip_and_ownership() {
        let dir = std::env::temp_dir().join(format!("preferz-mcp-test-{}", std::process::id()));
        let path = dir.join("mcp-endpoint.json");
        let _ = std::fs::remove_file(&path);

        write_endpoint_file(&path, 12345, "aaaa").unwrap();
        let content = std::fs::read_to_string(&path).unwrap();
        let doc: Value = serde_json::from_str(&content).unwrap();
        assert_eq!(doc["port"], 12345);
        assert_eq!(doc["token"], "aaaa");
        assert!(doc["pid"].as_u64().is_some());

        // 不是自己的 token → 不删
        remove_endpoint_file_if_owned(&path, "bbbb");
        assert!(path.exists());
        // 是自己的 token → 删
        remove_endpoint_file_if_owned(&path, "aaaa");
        assert!(!path.exists());
        let _ = std::fs::remove_dir(&dir);
    }

    /// 构造不绑真实监听的状态机测试实例（字段私有，同模块可直构）。
    fn test_serve(path: PathBuf) -> McpServe {
        let (_tx, rx) = mpsc::channel();
        McpServe {
            rx,
            ctx_slot: Arc::new(OnceLock::new()),
            endpoint_path: path,
            token: "0123456789abcdef0123456789abcdef".to_string(),
            port: 40000,
            active: false,
            user_disabled: false,
            takeover_prompt: None,
            notice: None,
            last_tick: Instant::now(),
        }
    }

    /// 起一个「活着的别家 GUI」桩监听：任何连接都读一行、回 `ok`（同
    /// `handle_connection` 的验活语义）。线程随测试进程结束自然退出。
    fn spawn_stub_instance() -> u16 {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let Ok(mut reader) = stream.try_clone().map(BufReader::new) else {
                    continue;
                };
                let mut line = String::new();
                let _ = reader.read_line(&mut line);
                let mut stream = stream;
                let _ = writeln!(stream, "ok");
            }
        });
        port
    }

    /// 已被释放的本机端口（bind 后立刻 drop）——用来模拟「崩溃残留」的陈旧文件。
    fn dead_port() -> u16 {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        drop(listener);
        port
    }

    fn temp_endpoint_dir(tag: &str) -> (std::path::PathBuf, std::path::PathBuf) {
        let dir = std::env::temp_dir().join(format!(
            "preferz-mcp-state-{tag}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("mcp-endpoint.json");
        (dir, path)
    }

    #[test]
    fn read_endpoint_state_classifies_files() {
        let (dir, path) = temp_endpoint_dir("classify");
        let mine = "0123456789abcdef0123456789abcdef";

        // 缺失 / 坏 JSON → Free
        assert_eq!(read_endpoint_state(&path, mine), EndpointState::Free);
        std::fs::write(&path, "not json at all").unwrap();
        assert_eq!(read_endpoint_state(&path, mine), EndpointState::Free);

        // 自己的 token → Mine；他人的 → Other
        write_endpoint_file(&path, 1234, mine).unwrap();
        assert_eq!(read_endpoint_state(&path, mine), EndpointState::Mine);
        write_endpoint_file(&path, 1234, "ffffffffffffffffffffffffffffffff").unwrap();
        assert_eq!(read_endpoint_state(&path, mine), EndpointState::Other);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn standby_claims_free_file() {
        // 退化兜底：控制方退出（文件消失）→ 待命实例自动认领，并 flash 告知。
        let (dir, path) = temp_endpoint_dir("standby-claim");
        let mut s = test_serve(path.clone());
        s.apply_state(EndpointState::Free);
        assert!(s.active);
        assert!(!s.user_disabled);
        assert_eq!(s.take_notice(), Some(McpNotice::AutoClaimed));
        let info = read_endpoint(&path).expect("file claimed");
        assert_eq!(info.token, s.token);
        assert_eq!(info.port, 40000);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn disabled_stays_off_on_free_file() {
        // 用户手动关闭 → 不自动认领。
        let (dir, path) = temp_endpoint_dir("disabled");
        let mut s = test_serve(path.clone());
        s.user_disabled = true;
        s.apply_state(EndpointState::Free);
        assert!(!s.active);
        assert!(!path.exists(), "disabled instance must not write the file");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn other_owner_demotes_active() {
        // 被别的实例接管（用户在它那边确认接管）→ 让位，仍可再认领，并 flash 告知。
        let (dir, path) = temp_endpoint_dir("demote");
        let mut s = test_serve(path.clone());
        s.active = true;
        s.apply_state(EndpointState::Other);
        assert!(!s.active);
        assert!(!s.user_disabled, "demotion must keep reclaim eligibility");
        assert_eq!(s.take_notice(), Some(McpNotice::LostToOther));
        // 被动让位不弹接管框：tick 不打扰用户
        assert!(s.takeover_prompt().is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn active_self_heals_missing_file() {
        // 文件被外力删除 → Active 重写自愈。
        let (dir, path) = temp_endpoint_dir("self-heal");
        let mut s = test_serve(path.clone());
        s.active = true;
        s.apply_state(EndpointState::Free);
        assert!(s.active);
        let info = read_endpoint(&path).expect("file rewritten");
        assert_eq!(info.token, s.token);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn mine_state_activates() {
        // 启动竞态收敛：文件已是我们的但本地还以为不是 → 置 Active。
        let (dir, path) = temp_endpoint_dir("mine");
        let mut s = test_serve(path.clone());
        s.apply_state(EndpointState::Mine);
        assert!(s.active);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn toggle_off_then_on_roundtrip() {
        // 徽标开关：关 = 释放 + 禁自动认领；开 = 申请接管（无活实例时立即认领）。
        let (dir, path) = temp_endpoint_dir("toggle");
        let mut s = test_serve(path.clone());
        s.active = true;
        write_endpoint_file(&path, s.port, &s.token).unwrap();

        s.toggle_off();
        assert!(!s.active && s.is_disabled());
        assert!(!path.exists(), "toggle_off must release the file");
        // 关闭期间文件空出也不回认领
        s.apply_state(EndpointState::Free);
        assert!(!s.active && !path.exists());

        s.request_takeover();
        assert!(s.active && !s.is_disabled());
        assert!(
            s.takeover_prompt().is_none(),
            "no live owner -> claim at once"
        );
        let info = read_endpoint(&path).expect("takeover claims the file");
        assert_eq!(info.token, s.token);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn probe_owner_reports_three_states() {
        // 活监听 + token 匹配 → Alive；已释放端口 → Dead。
        let port = spawn_stub_instance();
        let token = "abcdef01abcdef01abcdef01abcdef01".to_string();
        let info = EndpointInfo {
            port,
            token: token.clone(),
        };
        assert_eq!(probe_owner(&info), OwnerProbe::Alive);

        assert_eq!(
            probe_owner(&EndpointInfo {
                port: dead_port(),
                token,
            }),
            OwnerProbe::Dead
        );
    }

    #[test]
    fn startup_claims_when_file_missing_or_stale() {
        // 没有活实例可打扰 → 直接认领（不弹窗）。
        let (dir, path) = temp_endpoint_dir("startup-claim");
        let token = "0123456789abcdef0123456789abcdef";
        let decision = decide_startup(&path, 40000, token);
        assert!(decision.active, "missing file -> claim");
        assert!(!decision.user_disabled, "no other owner -> bridge stays on");
        assert_eq!(read_endpoint(&path).unwrap().token, token);

        // 崩溃残留（端口已死）→ 清陈旧 + 认领。
        std::fs::remove_file(&path).unwrap();
        write_endpoint_file(&path, dead_port(), "ffffffffffffffffffffffffffffffff").unwrap();
        let decision = decide_startup(&path, 40000, token);
        assert!(decision.active, "stale file -> claim");
        assert!(!decision.user_disabled);
        assert_eq!(read_endpoint(&path).unwrap().token, token);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn startup_defaults_to_disabled_when_other_instance_is_live() {
        // 旧窗口正被 agent 操作 → 新窗口**默认关闭 MCP**：不弹窗、不写握手文件，
        // 等用户手动点徽标开启时才申请接管（见 `manual_enable_then_confirm_takes_over`）。
        let (dir, path) = temp_endpoint_dir("startup-conflict");
        let other_port = spawn_stub_instance();
        write_endpoint_file(&path, other_port, "ffffffffffffffffffffffffffffffff").unwrap();
        let decision = decide_startup(&path, 40000, "0123456789abcdef0123456789abcdef");
        assert!(!decision.active, "must not steal silently");
        assert!(decision.user_disabled, "new window starts with MCP off");
        // 文件仍是旧窗口的：agent 的 --mcp 依旧连它
        assert_eq!(
            read_endpoint(&path).unwrap().token,
            "ffffffffffffffffffffffffffffffff"
        );
        assert_eq!(read_endpoint(&path).unwrap().port, other_port);

        // 把启动决策灌进状态机：必须是「无弹窗的 Disabled」。
        let mut s = test_serve(path.clone());
        s.active = decision.active;
        s.user_disabled = decision.user_disabled;
        assert!(s.takeover_prompt().is_none(), "startup must not prompt");
        assert!(s.is_disabled());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn startup_disabled_window_stays_off_when_owner_leaves() {
        // 默认关闭是持久的：旧窗口退出、握手文件空出，也不自动接管。
        let (dir, path) = temp_endpoint_dir("startup-stays-off");
        let mut s = test_serve(path.clone());
        s.user_disabled = true;
        s.apply_state(EndpointState::Other);
        assert!(!s.active);
        s.apply_state(EndpointState::Free);
        assert!(
            !s.active && s.is_disabled(),
            "still off until user enables it"
        );
        assert!(!path.exists(), "must not write the endpoint file");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn manual_enable_then_confirm_takes_over() {
        // 用户手动开启新窗口 → 才弹确认；确认后才切走控制权。
        let (dir, path) = temp_endpoint_dir("manual-enable");
        let other_port = spawn_stub_instance();
        write_endpoint_file(&path, other_port, "ffffffffffffffffffffffffffffffff").unwrap();
        let mut s = test_serve(path.clone());
        s.user_disabled = true; // 启动默认关闭
        assert!(s.takeover_prompt().is_none(), "no prompt at startup");

        s.request_takeover();
        assert!(!s.active, "deferred until the user confirms");
        assert!(!s.is_disabled(), "clicking the badge re-enables the bridge");
        assert_eq!(
            s.takeover_prompt(),
            Some(TakeoverRequest { port: other_port })
        );
        assert_eq!(
            read_endpoint(&path).unwrap().port,
            other_port,
            "old owner keeps control while the prompt is up"
        );

        s.confirm_takeover();
        assert!(s.active && s.takeover_prompt().is_none());
        assert_eq!(s.take_notice(), Some(McpNotice::TookOver));
        assert_eq!(read_endpoint(&path).unwrap().token, s.token);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn pending_takeover_prompt_completes_when_owner_leaves() {
        // 用户已点开徽标、确认框还挂着时旧窗口退出 → 自动完成开启并收起陈旧弹窗。
        let (dir, path) = temp_endpoint_dir("prompt-owner-gone");
        let other_port = spawn_stub_instance();
        write_endpoint_file(&path, other_port, "ffffffffffffffffffffffffffffffff").unwrap();
        let mut s = test_serve(path.clone());
        s.user_disabled = true;
        s.request_takeover();
        assert!(s.takeover_prompt().is_some());

        std::fs::remove_file(&path).unwrap(); // 对方退出（Drop 删文件）
        s.apply_state(EndpointState::Free);
        assert!(s.active, "user already asked to enable -> finish it");
        assert!(s.takeover_prompt().is_none(), "no stale prompt");
        assert_eq!(s.take_notice(), Some(McpNotice::AutoClaimed));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn request_takeover_defers_then_confirm_switches() {
        // 待命窗口点徽标 + 对方存活 → 弹确认框；确认后才真正切走控制权。
        let (dir, path) = temp_endpoint_dir("takeover-confirm");
        let other_port = spawn_stub_instance();
        write_endpoint_file(&path, other_port, "ffffffffffffffffffffffffffffffff").unwrap();
        let mut s = test_serve(path.clone());

        s.request_takeover();
        assert!(!s.active, "deferred until the user confirms");
        assert_eq!(
            s.takeover_prompt(),
            Some(TakeoverRequest { port: other_port })
        );
        assert_eq!(read_endpoint(&path).unwrap().port, other_port);

        s.confirm_takeover();
        assert!(s.active);
        assert!(s.takeover_prompt().is_none());
        assert_eq!(s.take_notice(), Some(McpNotice::TookOver));
        let info = read_endpoint(&path).expect("file switched to us");
        assert_eq!(info.token, s.token);
        assert_eq!(info.port, s.port);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn decline_takeover_keeps_standby_then_auto_claims_when_owner_leaves() {
        let (dir, path) = temp_endpoint_dir("takeover-decline");
        let other_port = spawn_stub_instance();
        write_endpoint_file(&path, other_port, "ffffffffffffffffffffffffffffffff").unwrap();
        let mut s = test_serve(path.clone());
        s.request_takeover();
        s.decline_takeover();
        assert!(!s.active && s.takeover_prompt().is_none());
        assert!(!s.is_disabled(), "declining must not disable the bridge");
        // 文件归旧窗口，本实例什么都没动
        assert_eq!(read_endpoint(&path).unwrap().port, other_port);

        // 旧窗口退出（文件消失）→ 自动认领（无活实例，不弹窗）
        s.apply_state(EndpointState::Free);
        assert!(s.active && s.takeover_prompt().is_none());
        assert_eq!(s.take_notice(), Some(McpNotice::AutoClaimed));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn stale_prompt_cleared_when_other_window_leaves() {
        // 确认框还挂着，对方窗口先退出了 → 自动认领并收起弹窗（别留陈旧提示）。
        let (dir, path) = temp_endpoint_dir("prompt-stale");
        let other_port = spawn_stub_instance();
        write_endpoint_file(&path, other_port, "ffffffffffffffffffffffffffffffff").unwrap();
        let mut s = test_serve(path.clone());
        s.request_takeover();
        assert!(s.takeover_prompt().is_some());

        std::fs::remove_file(&path).unwrap(); // 对方退出（Drop 删文件）
        s.apply_state(EndpointState::Free);
        assert!(s.active);
        assert!(
            s.takeover_prompt().is_none(),
            "stale prompt must be dropped"
        );
        assert_eq!(s.take_notice(), Some(McpNotice::AutoClaimed));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn request_takeover_claims_when_owner_is_dead() {
        // 文件指向已死端口（崩溃残留）→ 无活实例，直接认领，不打扰用户。
        let (dir, path) = temp_endpoint_dir("takeover-stale");
        write_endpoint_file(&path, dead_port(), "ffffffffffffffffffffffffffffffff").unwrap();
        let mut s = test_serve(path.clone());
        s.request_takeover();
        assert!(s.active && s.takeover_prompt().is_none());
        assert_eq!(read_endpoint(&path).unwrap().token, s.token);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn env_override_sets_endpoint_path() {
        std::env::set_var("PREFERZ_MCP_ENDPOINT", "Z:/fake-path/endpoint.json");
        assert_eq!(
            endpoint_file_path().as_deref(),
            Some(Path::new("Z:/fake-path/endpoint.json"))
        );
        std::env::remove_var("PREFERZ_MCP_ENDPOINT");
    }

    #[test]
    fn theme_defaults_injected_only_when_absent() {
        use preferz_core::shape::StrokeStyle;
        let ds = StrokeStyle {
            color: [200, 200, 210, 255],
            width: 2.5,
            ..StrokeStyle::default()
        };

        // add(kind=shape) 缺省 → 注入 color + stroke_width
        let line = r#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"add","arguments":{"kind":"shape","shape":"rectangle","w":10,"h":5}}}"#;
        let out: Value = serde_json::from_str(&inject_theme_defaults(line, &ds)).unwrap();
        let args = &out["params"]["arguments"];
        assert_eq!(args["color"], json!([200, 200, 210, 255]));
        assert_eq!(args["stroke_width"], 2.5);

        // 显式给色 → 不覆盖（stroke_width 未给仍注入）
        let line = r##"{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"add","arguments":{"kind":"shape","shape":"rectangle","w":10,"h":5,"color":"#ff0000"}}}"##;
        let out: Value = serde_json::from_str(&inject_theme_defaults(line, &ds)).unwrap();
        let args = &out["params"]["arguments"];
        assert_eq!(args["color"], "#ff0000");
        assert_eq!(args["stroke_width"], 2.5);

        // add(kind=text) 缺省 → 注入 color；显式给色不覆盖
        let line = r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"add","arguments":{"kind":"text","text":"hi"}}}"#;
        let out: Value = serde_json::from_str(&inject_theme_defaults(line, &ds)).unwrap();
        assert_eq!(
            out["params"]["arguments"]["color"],
            json!([200, 200, 210, 255])
        );
        let line = r#"{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"add","arguments":{"kind":"text","text":"hi","color":[1,2,3,255]}}}"#;
        let out: Value = serde_json::from_str(&inject_theme_defaults(line, &ds)).unwrap();
        assert_eq!(out["params"]["arguments"]["color"], json!([1, 2, 3, 255]));

        // add(kind=mermaid) 缺省 → 注入 color + stroke_width
        let line = r#"{"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"add","arguments":{"kind":"mermaid","mermaid":"flowchart TD\n a-->b"}}}"#;
        let out: Value = serde_json::from_str(&inject_theme_defaults(line, &ds)).unwrap();
        let args = &out["params"]["arguments"];
        assert_eq!(args["color"], json!([200, 200, 210, 255]));
        assert_eq!(args["stroke_width"], 2.5);

        // 其它 kind 不注入（保持原行为：line/freedraw 等用协议层基色默认）
        let line = r#"{"jsonrpc":"2.0","id":6,"method":"tools/call","params":{"name":"add","arguments":{"kind":"line","points":[[0,0],[10,0]]}}}"#;
        assert_eq!(inject_theme_defaults(line, &ds), line);
        // 非 add 工具 / 非法帧 → 原样透传
        let line = r#"{"jsonrpc":"2.0","id":7,"method":"tools/list"}"#;
        assert_eq!(inject_theme_defaults(line, &ds), line);
        assert_eq!(inject_theme_defaults("not json", &ds), "not json");
    }

    #[test]
    fn theme_defaults_fill_color_only_when_absent_or_null() {
        let ds = StrokeStyle {
            color: [200, 200, 210, 255],
            width: 2.5,
            ..StrokeStyle::default()
        };
        // 显式 color → 不覆盖，仍注入 stroke_width
        let line = r##"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"add","arguments":{"kind":"shape","shape":"rectangle","w":10,"h":5,"color":"#112233"}}}"##;
        let out: Value = serde_json::from_str(&inject_theme_defaults(line, &ds)).unwrap();
        let args = &out["params"]["arguments"];
        assert_eq!(args["color"], "#112233");
        assert_eq!(args["stroke_width"], 2.5);

        // color 为 null 或缺省 → 注入主题色
        for line in [
            r#"{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"add","arguments":{"kind":"shape","shape":"rectangle","w":10,"h":5,"color":null}}}"#,
            r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"add","arguments":{"kind":"shape","shape":"rectangle","w":10,"h":5}}}"#,
        ] {
            let out: Value = serde_json::from_str(&inject_theme_defaults(line, &ds)).unwrap();
            assert_eq!(
                out["params"]["arguments"]["color"],
                json!([200, 200, 210, 255])
            );
        }
    }

    #[test]
    fn base64_known_vectors() {
        assert_eq!(base64_encode(b""), "");
        assert_eq!(base64_encode(b"f"), "Zg==");
        assert_eq!(base64_encode(b"fo"), "Zm8=");
        assert_eq!(base64_encode(b"foo"), "Zm9v");
        assert_eq!(base64_encode(b"foob"), "Zm9vYg==");
        assert_eq!(base64_encode(b"fooba"), "Zm9vYmE=");
        assert_eq!(base64_encode(b"foobar"), "Zm9vYmFy");
    }

    #[test]
    fn screenshot_intent_parsing() {
        // 合法：无参 / 带 max_width / arguments 省略
        let line = r#"{"jsonrpc":"2.0","id":7,"method":"tools/call","params":{"name":"screenshot","arguments":{"max_width":1024}}}"#;
        match parse_screenshot_intent(line) {
            ScreenshotIntent::Capture { req_id, max_width } => {
                assert_eq!(req_id, json!(7));
                assert_eq!(max_width, Some(1024));
            }
            other => panic!("expected Capture, got {other:?}"),
        }
        let line = r#"{"jsonrpc":"2.0","id":8,"method":"tools/call","params":{"name":"screenshot","arguments":{}}}"#;
        match parse_screenshot_intent(line) {
            ScreenshotIntent::Capture { req_id, max_width } => {
                assert_eq!(req_id, json!(8));
                assert_eq!(max_width, None);
            }
            other => panic!("expected Capture, got {other:?}"),
        }
        let line =
            r#"{"jsonrpc":"2.0","id":9,"method":"tools/call","params":{"name":"screenshot"}}"#;
        assert!(matches!(
            parse_screenshot_intent(line),
            ScreenshotIntent::Capture {
                max_width: None,
                ..
            }
        ));

        // 非法 max_width → Reject（0 / 负数 / 非数字 / 超 u32 范围）
        for bad in ["0", "-1", "\"wide\"", "4294967296"] {
            let line = format!(
                r#"{{"jsonrpc":"2.0","id":10,"method":"tools/call","params":{{"name":"screenshot","arguments":{{"max_width":{bad}}}}}}}"#
            );
            assert!(
                matches!(
                    parse_screenshot_intent(&line),
                    ScreenshotIntent::Reject { .. }
                ),
                "max_width={bad}"
            );
        }

        // 非 screenshot 工具 / 非 tools/call / 坏帧 → None（透传 handle_message）
        let line = r#"{"jsonrpc":"2.0","id":11,"method":"tools/call","params":{"name":"add","arguments":{}}}"#;
        assert!(matches!(
            parse_screenshot_intent(line),
            ScreenshotIntent::None
        ));
        let line = r#"{"jsonrpc":"2.0","id":12,"method":"tools/list"}"#;
        assert!(matches!(
            parse_screenshot_intent(line),
            ScreenshotIntent::None
        ));
        assert!(matches!(
            parse_screenshot_intent("not json"),
            ScreenshotIntent::None
        ));

        // 现代 _meta 合法（版本 + clientCapabilities）→ Capture
        let line = r#"{"jsonrpc":"2.0","id":13,"method":"tools/call","params":{"name":"screenshot","arguments":{},"_meta":{"io.modelcontextprotocol/protocolVersion":"2026-07-28","io.modelcontextprotocol/clientCapabilities":{}}}}"#;
        assert!(matches!(
            parse_screenshot_intent(line),
            ScreenshotIntent::Capture { .. }
        ));
        // 现代版本不匹配 / 缺 clientCapabilities / 半现代 _meta → None（交回
        // handle_message 产出标准错误帧，旁路不得截获）
        for line in [
            r#"{"jsonrpc":"2.0","id":14,"method":"tools/call","params":{"name":"screenshot","arguments":{},"_meta":{"io.modelcontextprotocol/protocolVersion":"2025-11-25"}}}"#,
            r#"{"jsonrpc":"2.0","id":15,"method":"tools/call","params":{"name":"screenshot","arguments":{},"_meta":{"io.modelcontextprotocol/protocolVersion":"2026-07-28"}}}"#,
            r#"{"jsonrpc":"2.0","id":16,"method":"tools/call","params":{"name":"screenshot","arguments":{},"_meta":{"io.modelcontextprotocol/clientInfo":{"name":"x","version":"1"}}}}"#,
        ] {
            assert!(
                matches!(parse_screenshot_intent(line), ScreenshotIntent::None),
                "{line}"
            );
        }
        // 无 id 通知 / id:null → None（通知静默丢弃；id:null 由主路径回 -32600）
        let line = r#"{"jsonrpc":"2.0","method":"tools/call","params":{"name":"screenshot","arguments":{}}}"#;
        assert!(matches!(
            parse_screenshot_intent(line),
            ScreenshotIntent::None
        ));
        let line = r#"{"jsonrpc":"2.0","id":null,"method":"tools/call","params":{"name":"screenshot","arguments":{}}}"#;
        assert!(matches!(
            parse_screenshot_intent(line),
            ScreenshotIntent::None
        ));
    }

    /// GUI 截图拦截（`poll_mcp`）与主路径共用协议预检：通知静默丢弃、
    /// 现代 `_meta` 校验失败回标准错误帧且不截获、合法请求才入截图队列。
    #[test]
    fn gui_poll_mcp_screenshot_interception_shares_protocol_validation() {
        let (tx, rx) = mpsc::channel();
        let (dir, path) = temp_endpoint_dir("poll-mcp");
        let mut serve = test_serve(path.clone());
        serve.rx = rx;
        let mut app = PReferZApp::new();
        app.mcp = Some(serve);
        let ctx = Context::default();
        let send = |line: &str| -> Receiver<String> {
            let (reply, reply_rx) = mpsc::channel();
            tx.send(McpRequest {
                line: line.to_string(),
                reply,
            })
            .unwrap();
            reply_rx
        };

        // 1) 无 id 的 screenshot 通知：静默丢弃（空串回包 = 不写协议帧）
        let reply = send(
            r#"{"jsonrpc":"2.0","method":"tools/call","params":{"name":"screenshot","arguments":{}}}"#,
        );
        app.poll_mcp(&ctx);
        assert_eq!(reply.try_recv().unwrap(), "");
        assert!(app.mcp_pending_shots.is_empty());

        // 2) 现代 _meta 版本不匹配：-32022（带 error.data），不截获
        let reply = send(
            r#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"screenshot","arguments":{},"_meta":{"io.modelcontextprotocol/protocolVersion":"2025-11-25"}}}"#,
        );
        app.poll_mcp(&ctx);
        let frame: Value = serde_json::from_str(&reply.try_recv().unwrap()).unwrap();
        assert_eq!(frame["error"]["code"], -32022, "{frame}");
        assert_eq!(
            frame["error"]["data"],
            json!({"supported": ["2026-07-28"], "requested": "2025-11-25"})
        );
        assert!(app.mcp_pending_shots.is_empty());

        // 3) 现代 _meta 缺 clientCapabilities / id:null → 标准错误，不截获
        let reply = send(
            r#"{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"screenshot","arguments":{},"_meta":{"io.modelcontextprotocol/protocolVersion":"2026-07-28"}}}"#,
        );
        app.poll_mcp(&ctx);
        let frame: Value = serde_json::from_str(&reply.try_recv().unwrap()).unwrap();
        assert_eq!(frame["error"]["code"], -32602, "{frame}");
        assert!(app.mcp_pending_shots.is_empty());
        let reply = send(
            r#"{"jsonrpc":"2.0","id":null,"method":"tools/call","params":{"name":"screenshot","arguments":{}}}"#,
        );
        app.poll_mcp(&ctx);
        let frame: Value = serde_json::from_str(&reply.try_recv().unwrap()).unwrap();
        assert_eq!(frame["error"]["code"], -32600, "{frame}");
        assert!(app.mcp_pending_shots.is_empty());

        // 4) 合法现代 _meta：截获入队（不立即回包，等渲染回调）
        let reply = send(
            r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"screenshot","arguments":{"max_width":800},"_meta":{"io.modelcontextprotocol/protocolVersion":"2026-07-28","io.modelcontextprotocol/clientCapabilities":{}}}}"#,
        );
        app.poll_mcp(&ctx);
        assert!(
            reply.try_recv().is_err(),
            "intercepted request must wait for the render callback"
        );
        assert_eq!(app.mcp_pending_shots.len(), 1);

        // 5) 旧栈（无 _meta）合法截图：同样截获
        let reply = send(
            r#"{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"screenshot","arguments":{}}}"#,
        );
        app.poll_mcp(&ctx);
        assert!(reply.try_recv().is_err());
        assert_eq!(app.mcp_pending_shots.len(), 2);

        drop(app);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn screenshot_png_encode_and_downscale() {
        // 2x1 纯色图（红、蓝）
        let img = ColorImage::from_rgba_unmultiplied([2, 1], &[255, 0, 0, 255, 0, 0, 255, 255]);
        let shot = encode_screenshot_png(&img, None).unwrap();
        assert_eq!((shot.width, shot.height), (2, 1));
        // PNG 魔数
        assert_eq!(
            &shot.png[..8],
            &[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]
        );
        // 解码回读像素
        let decoded = image::load_from_memory(&shot.png).unwrap().to_rgba8();
        assert_eq!(decoded.get_pixel(0, 0).0, [255, 0, 0, 255]);
        assert_eq!(decoded.get_pixel(1, 0).0, [0, 0, 255, 255]);

        // max_width 降采样：4x2 → 2x1 等比（红蓝各两列）
        let img = ColorImage::from_rgba_unmultiplied(
            [4, 2],
            &[
                255, 0, 0, 255, 0, 0, 255, 255, 255, 0, 0, 255, 0, 0, 255, 255, //
                255, 0, 0, 255, 0, 0, 255, 255, 255, 0, 0, 255, 0, 0, 255, 255,
            ],
        );
        let shot = encode_screenshot_png(&img, Some(2)).unwrap();
        assert_eq!((shot.width, shot.height), (2, 1));

        // 空图 → 结构化错误
        let img = ColorImage::new([0, 0], Vec::new());
        assert!(encode_screenshot_png(&img, None).is_err());
    }

    #[test]
    fn screenshot_frames_are_valid_mcp_results() {
        let shot = ScreenshotReply {
            png: vec![1, 2, 3],
            width: 320,
            height: 240,
        };
        let frame: Value =
            serde_json::from_str(&screenshot_result_frame(&json!(42), &shot)).unwrap();
        assert_eq!(frame["jsonrpc"], "2.0");
        assert_eq!(frame["id"], 42);
        let result = &frame["result"];
        assert_eq!(result["isError"], false);
        assert_eq!(result["resultType"], "complete");
        assert_eq!(result["content"][0]["type"], "image");
        assert_eq!(result["content"][0]["mimeType"], "image/png");
        assert_eq!(result["content"][0]["data"], base64_encode(&[1, 2, 3]));
        assert_eq!(result["content"][1]["type"], "text");
        assert_eq!(result["content"][1]["text"], "320x240 PNG, 3 bytes");
        assert_eq!(
            result["_meta"]["io.modelcontextprotocol/serverInfo"]["name"],
            "preferz"
        );

        let frame: Value =
            serde_json::from_str(&screenshot_error_frame(&json!(43), "boom")).unwrap();
        assert_eq!(frame["id"], 43);
        assert_eq!(frame["result"]["isError"], true);
        assert_eq!(frame["result"]["content"][0]["text"], "boom");
        assert_eq!(
            frame["result"]["_meta"]["io.modelcontextprotocol/serverInfo"]["name"],
            "preferz"
        );
    }

    // ───────── 跨进程写锁：MCP save 路径（ADR-0009 / T5） ─────────

    /// GUI 窗口经 MCP `save` 同样受写锁仲裁：只读窗口写回同一文档返回结构化
    /// busy；另存为到被占路径被拒；另存为新路径成功并切换写锁；`new` 释放锁。
    #[test]
    fn gui_doc_save_respects_document_lock() {
        use preferz_core::rpc::ERR_DOCUMENT_BUSY;

        let dir = std::env::temp_dir().join(format!(
            "preferz-gui-mcp-lock-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let doc_a = dir.join("a.prz");
        let doc_b = dir.join("b.prz");
        let doc_c = dir.join("c.prz");
        for p in [&doc_a, &doc_b] {
            let mut prz = PrzFile::create(p).unwrap();
            prz.save_scene(
                &Scene::new(),
                &HashMap::new(),
                ViewportMeta {
                    pan_x: 0.0,
                    pan_y: 0.0,
                    zoom: 1.0,
                },
            )
            .unwrap();
        }

        // 另一个持有者占住 b.prz（模拟第三个窗口）
        let b_lock = DocLock::try_acquire_exclusive(&doc_b).expect("b 写锁应可取得");

        let mut owner = PReferZApp::new();
        let ctx = egui::Context::default();
        {
            let mut doc = GuiDoc {
                app: &mut owner,
                ctx: ctx.clone(),
            };
            doc.open_path(&doc_a).unwrap();
        }
        assert!(
            matches!(owner.doc_lock, DocLockState::Writable(_)),
            "先开 GUI 窗口应持排他写锁"
        );

        let mut viewer = PReferZApp::new();
        let vctx = egui::Context::default();
        {
            let mut doc = GuiDoc {
                app: &mut viewer,
                ctx: vctx.clone(),
            };
            doc.open_path(&doc_a).unwrap();
        }
        assert!(
            matches!(viewer.doc_lock, DocLockState::ReadOnly { .. }),
            "后开 GUI 窗口应进入只读态"
        );

        let before_b = std::fs::read(&doc_b).unwrap();
        {
            let mut doc = GuiDoc {
                app: &mut viewer,
                ctx: vctx.clone(),
            };
            // 只读窗口写回当前文档 → 结构化 busy
            let err = doc.save_path(None).unwrap_err();
            assert_eq!(err.code, Some(ERR_DOCUMENT_BUSY), "{err:?}");
            // 另存为到被占的 b.prz → busy，且不覆盖目标文件
            let err = doc.save_path(Some(&doc_b)).unwrap_err();
            assert_eq!(err.code, Some(ERR_DOCUMENT_BUSY), "{err:?}");
        }
        assert_eq!(std::fs::read(&doc_b).unwrap(), before_b);
        assert!(matches!(viewer.doc_lock, DocLockState::ReadOnly { .. }));

        // 另存为到新路径 c.prz → 成功，写锁切到 c，只读态复位
        {
            let mut doc = GuiDoc {
                app: &mut viewer,
                ctx: vctx.clone(),
            };
            doc.save_path(Some(&doc_c)).unwrap();
        }
        assert!(
            matches!(&viewer.doc_lock, DocLockState::Writable(lock) if lock.doc_path() == doc_c.as_path()),
            "另存为成功后应持新路径写锁"
        );
        assert_eq!(viewer.current_file, Some(doc_c.clone()));
        assert!(matches!(viewer.readonly_prompt, ReadOnlyPrompt::None));

        // MCP `new` 走 reset_canvas：释放写锁
        {
            let mut doc = GuiDoc {
                app: &mut owner,
                ctx: ctx.clone(),
            };
            doc.reset();
        }
        assert!(matches!(owner.doc_lock, DocLockState::NoDocument));
        let again = DocLock::try_acquire_exclusive(&doc_a);
        assert!(
            again.is_ok(),
            "reset 后 a.prz 写锁应已释放: {:?}",
            again.err().map(|e| e.to_string())
        );
        drop(again);

        drop(b_lock);
        drop(owner);
        drop(viewer);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// GUI MCP `save` 同样走保存前磁盘签名兜底（ADR-0009 / T6）：外部改写后
    /// 写回当前文档返回结构化 `document_changed` 且不改写磁盘；另存为新路径后恢复。
    #[test]
    fn gui_doc_save_detects_external_disk_change() {
        use preferz_core::rpc::ERR_DOCUMENT_CHANGED;

        let dir = std::env::temp_dir().join(format!(
            "preferz-gui-mcp-t6-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let doc_a = dir.join("a.prz");
        let doc_c = dir.join("c.prz");
        {
            let mut prz = PrzFile::create(&doc_a).unwrap();
            prz.save_scene(
                &Scene::new(),
                &HashMap::new(),
                ViewportMeta {
                    pan_x: 0.0,
                    pan_y: 0.0,
                    zoom: 1.0,
                },
            )
            .unwrap();
        }

        let mut app = PReferZApp::new();
        let ctx = egui::Context::default();
        {
            let mut doc = GuiDoc {
                app: &mut app,
                ctx: ctx.clone(),
            };
            doc.open_path(&doc_a).unwrap();
        }
        assert!(matches!(app.doc_lock, DocLockState::Writable(_)));

        // 模拟外部修改：绕过本窗口直接重写文件
        {
            let mut prz = PrzFile::open(&doc_a).unwrap();
            prz.save_scene(
                &Scene::new(),
                &HashMap::new(),
                ViewportMeta {
                    pan_x: 7.0,
                    pan_y: 0.0,
                    zoom: 1.0,
                },
            )
            .unwrap();
        }
        let before = std::fs::read(&doc_a).unwrap();
        {
            let mut doc = GuiDoc {
                app: &mut app,
                ctx: ctx.clone(),
            };
            let err = doc.save_path(None).unwrap_err();
            assert_eq!(err.code, Some(ERR_DOCUMENT_CHANGED), "{err:?}");
        }
        assert_eq!(
            std::fs::read(&doc_a).unwrap(),
            before,
            "命中兜底校验不得改写磁盘"
        );

        // 另存为到新路径 → 成功；基线切到新文件后可正常保存
        {
            let mut doc = GuiDoc {
                app: &mut app,
                ctx: ctx.clone(),
            };
            doc.save_path(Some(&doc_c)).unwrap();
            doc.save_path(None).unwrap();
        }
        assert_eq!(app.current_file, Some(doc_c.clone()));

        drop(app);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// X1：`export` 经 MCP `tools/call` → `handle_message` → `GuiDoc::export_image`
    /// 写出 PNG/SVG 文件（GUI 宿主真实渲染路径）；参数错误回 `isError` 且不杀会话。
    #[test]
    fn gui_doc_export_tool_writes_png_and_svg() {
        use preferz_core::shape::{ShapeType, StrokeStyle};
        let (dir, _endpoint) = temp_endpoint_dir("gui-export");
        let mut app = PReferZApp::new();
        app.theme = crate::theme::ThemeMode::Light;
        let mut item = Item::new_shape(
            ShapeType::Rectangle,
            (100.0, 60.0),
            0.0,
            0.0,
            StrokeStyle::default(),
            Some([220, 30, 30, 255]),
        );
        if let ItemKind::Shape {
            fill_follow_stroke, ..
        } = &mut item.kind
        {
            *fill_follow_stroke = false;
        }
        app.session.scene.add_item(item);
        let ctx = Context::default();
        ctx.set_pixels_per_point(1.0);

        let png_path = dir.join("gui.png");
        let svg_path = dir.join("gui.svg");
        let call = |app: &mut PReferZApp, ctx: &Context, args: Value| -> Value {
            let line = json!({
                "jsonrpc": "2.0",
                "id": 1,
                "method": "tools/call",
                "params": {"name": "export", "arguments": args}
            })
            .to_string();
            let mut doc = GuiDoc {
                app,
                ctx: ctx.clone(),
            };
            let resp = handle_message(&mut doc, &line).expect("response");
            let inner = resp["result"]["content"][0]["text"]
                .as_str()
                .expect("text content");
            serde_json::from_str(inner).expect("inner JSONL response")
        };

        let inner = call(
            &mut app,
            &ctx,
            json!({"format": "png", "path": png_path.to_string_lossy(), "scale": 1}),
        );
        assert_eq!(inner["ok"], true, "{inner}");
        assert_eq!(inner["format"], "png");
        assert_eq!(inner["width"], 116);
        assert_eq!(inner["height"], 76);
        let bytes = std::fs::read(&png_path).expect("png written");
        assert_eq!(inner["bytes"].as_u64().unwrap() as usize, bytes.len());
        assert_eq!(
            image::load_from_memory(&bytes).unwrap().dimensions(),
            (116, 76)
        );

        let inner = call(
            &mut app,
            &ctx,
            json!({"format": "svg", "path": svg_path.to_string_lossy(), "transparent": true}),
        );
        assert_eq!(inner["ok"], true, "{inner}");
        assert_eq!(inner["format"], "svg");
        assert_eq!(inner["width"], 116);
        let svg = std::fs::read_to_string(&svg_path).expect("svg written");
        assert!(svg.contains("<svg "));

        // 参数错误 → isError（工具级失败，会话存活）
        let line = json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "tools/call",
            "params": {"name": "export", "arguments": {"format": "png", "path": ""}}
        })
        .to_string();
        let mut doc = GuiDoc {
            app: &mut app,
            ctx: ctx.clone(),
        };
        let resp = handle_message(&mut doc, &line).unwrap();
        assert_eq!(resp["result"]["isError"], true, "{resp}");

        drop(doc);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// X3：`GuiDoc` 走 `tools/call` 的 `copy` / `paste` / `select` 端到端，
    /// 缓冲共享 `app.clipboard_items`，粘贴一条 undo。
    #[test]
    fn gui_doc_copy_paste_end_to_end() {
        let mut app = PReferZApp::new();
        let ctx = Context::default();
        let tools_call = |app: &mut PReferZApp, id: i64, name: &str, args: Value| -> Value {
            let line = json!({
                "jsonrpc": "2.0", "id": id, "method": "tools/call",
                "params": {"name": name, "arguments": args}
            })
            .to_string();
            let mut doc = GuiDoc {
                app,
                ctx: ctx.clone(),
            };
            let resp = handle_message(&mut doc, &line).unwrap();
            assert_eq!(resp["result"]["isError"], false, "{name}: {resp}");
            serde_json::from_str(resp["result"]["content"][0]["text"].as_str().unwrap()).unwrap()
        };

        let r1 = tools_call(
            &mut app,
            1,
            "add",
            json!({"kind": "shape", "shape": "rectangle", "x": 0, "y": 0, "w": 100, "h": 60}),
        )["id"]
            .as_str()
            .unwrap()
            .to_string();
        let _r2 = tools_call(
            &mut app,
            2,
            "add",
            json!({"kind": "shape", "shape": "rectangle", "x": 300, "y": 0, "w": 80, "h": 40}),
        )["id"]
            .as_str()
            .unwrap()
            .to_string();
        assert_eq!(app.clipboard_items.len(), 0);

        let r = tools_call(&mut app, 3, "copy", json!({"ids": [r1]}));
        assert_eq!(r["copied"], 1);
        assert_eq!(app.clipboard_items.len(), 1);
        assert!(app.session.scene.selection.is_empty());

        let r = tools_call(&mut app, 4, "paste", json!({"x": 500.0, "y": 300.0}));
        assert_eq!(r["pasted"], 1, "{r}");
        let new_id = r["ids"][0].as_str().unwrap().to_string();
        assert_eq!(app.session.scene.items.len(), 3);
        assert_eq!(app.session.scene.selection.len(), 1);
        assert!(app
            .session
            .scene
            .selection
            .iter()
            .any(|id| id.to_string() == new_id));

        let r = tools_call(&mut app, 5, "undo", json!({}));
        assert_eq!(r["performed"], true);
        assert_eq!(app.session.scene.items.len(), 2);

        let r = tools_call(&mut app, 6, "select", json!({"mode": "all"}));
        assert_eq!(r["selected"], 2);
        let r = tools_call(&mut app, 7, "select", json!({"additive": true, "ids": []}));
        assert_eq!(r["selected"], 2);
        let r = tools_call(&mut app, 8, "list", json!({}));
        assert_eq!(r["items"].as_array().unwrap().len(), 2);
    }

    /// §7.8：`poll_mcp` 只在文档历史变化（或实际 undo/redo）时置脏；
    /// `viewport` / `select` / `copy` 不置脏，`new` 清栈不误置脏。
    #[test]
    fn poll_mcp_marks_dirty_on_history_change_only() {
        let (tx, rx) = mpsc::channel();
        let (dir, path) = temp_endpoint_dir("poll-mcp-dirty");
        let mut serve = test_serve(path);
        serve.rx = rx;
        let mut app = PReferZApp::new();
        app.mcp = Some(serve);
        let ctx = Context::default();

        let call = |app: &mut PReferZApp, id: i64, name: &str, args: Value| {
            let line = json!({
                "jsonrpc": "2.0", "id": id, "method": "tools/call",
                "params": {"name": name, "arguments": args}
            })
            .to_string();
            let (reply, reply_rx) = mpsc::channel();
            tx.send(McpRequest { line, reply }).unwrap();
            app.poll_mcp(&ctx);
            let frame: Value = serde_json::from_str(&reply_rx.try_recv().unwrap()).unwrap();
            assert_eq!(frame["result"]["isError"], false, "{name}: {frame}");
            frame
        };

        app.dirty = false;
        call(
            &mut app,
            1,
            "add",
            json!({"kind": "shape", "shape": "rectangle", "w": 50, "h": 50}),
        );
        assert!(app.dirty, "add 应置脏");

        app.dirty = false;
        call(
            &mut app,
            2,
            "viewport",
            json!({"action": "zoom", "zoom": 2.0}),
        );
        assert!(!app.dirty, "viewport 不应置脏");

        call(&mut app, 3, "select", json!({"mode": "all"}));
        assert!(!app.dirty, "select 不应置脏");
        call(&mut app, 4, "copy", json!({}));
        assert!(!app.dirty, "copy 不应置脏");

        call(&mut app, 5, "paste", json!({}));
        assert!(app.dirty, "paste 应置脏");

        app.dirty = false;
        call(&mut app, 6, "undo", json!({}));
        assert!(app.dirty, "实际执行 undo 应置脏");

        app.dirty = false;
        call(&mut app, 7, "new", json!({}));
        assert!(!app.dirty, "new 复位会话不应置脏");

        // 容量为 1 时再次 push 会淘汰旧命令使 undo_len 不变，但 revision 变 → 仍须置脏
        app.session.undo_stack = preferz_core::session::UndoStack::with_limits(1, 0);
        call(
            &mut app,
            8,
            "add",
            json!({"kind": "shape", "shape": "rectangle", "w": 40, "h": 40}),
        );
        app.dirty = false;
        call(
            &mut app,
            9,
            "add",
            json!({"kind": "shape", "shape": "rectangle", "w": 40, "h": 40}),
        );
        assert_eq!(app.session.undo_stack.undo_len(), 1);
        assert!(app.dirty, "触发淘汰但栈长不变时仍应置脏");

        drop(app);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
