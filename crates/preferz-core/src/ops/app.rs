//! 会话态 app-ops：`viewport`（视口缩放 / 居中 / 适配）与 `present`（演示模式与翻页）。
//!
//! 两者都**不改文档内容**、不入 undo：`viewport` 只写 `Session.viewport`（视图状态，
//! 随 `.prz` 的 metadata 落盘，与手工平移缩放同路径）；`present` 只切 GUI 的演示模式，
//! 由 [`OpsHost::present_control`] 交给宿主（headless 无窗口，默认结构化错误）。

use serde_json::{json, Value};

use crate::rpc::RpcError;

use super::{opt_ids, req_enum, req_number, OpSpec, OpsHost};
use crate::item::ItemId;
use crate::rpc::PresentAction;
use crate::session::Session;
use crate::spaces::{CanvasRect, CanvasVector};

pub(super) fn specs() -> Vec<OpSpec> {
    vec![viewport_op(), present_op()]
}

fn viewport_op() -> OpSpec {
    OpSpec {
        name: "viewport",
        description: "Control the canvas viewport. This is view state only: no undo step and no \
document change. action 'zoom' sets an absolute zoom factor (1 = 100%, clamped to the interactive \
0.1-10 range), 'center' moves the viewport center to canvas point (x, y), 'fit' fits content into \
the view with 90% fill (target 'all' | 'selection' | 'ids', 'ids' implying target 'ids'), and \
'reset' returns to 100% at the canvas origin. Returns the applied state {action, zoom, pan_x, \
pan_y}. Works in headless mode too, but the effect is only visible in the GUI window; while a \
presentation is active the viewport follows the current slide.",
        input_schema: json!({
            "type": "object",
            "properties": {
                "action": {
                    "type": "string",
                    "enum": ["zoom", "center", "fit", "reset"],
                    "description": "'zoom' = absolute zoom, 'center' = move viewport center, \
        'fit' = fit content, 'reset' = 100% at origin"
                },
                "zoom": {
                    "type": "number",
                    "exclusiveMinimum": 0,
                    "description": "action 'zoom': absolute zoom factor (1 = 100%); clamped to 0.1-10"
                },
                "x": {
                    "type": "number",
                    "description": "action 'center': viewport center x in canvas px"
                },
                "y": {
                    "type": "number",
                    "description": "action 'center': viewport center y in canvas px"
                },
                "target": {
                    "type": "string",
                    "enum": ["all", "selection", "ids"],
                    "description": "action 'fit': what to fit (default 'ids' when 'ids' is given, else 'all')"
                },
                "ids": {
                    "type": "array",
                    "items": {"type": "string"},
                    "description": "action 'fit' with target 'ids': item UUIDs whose bounding box union is fitted"
                }
            },
            "required": ["action"]
        }),
        read_only: false,
        destructive: false,
        execute: |host, req| viewport_run(host, req).map_err(RpcError::from),
    }
}

fn present_op() -> OpSpec {
    OpSpec {
        name: "present",
        description: "Control the slide presentation (GUI only; headless mode returns a \
structured error). Slides are frames ordered by number whose width and height are at least 10 \
canvas px. action 'start' enters fullscreen presentation at slide 1 (idempotent when already \
active; errors when no frame is eligible), 'exit' leaves it (idempotent; restores the previous \
viewport), 'next' / 'prev' step pages (no-op at either end), 'goto' jumps to 'index' (1-based \
page, must be within 1..count), and 'status' only reports state. Returns {active, index, count} \
where index is the 1-based current page (0 when inactive) and count the number of available \
slides.",
        input_schema: json!({
            "type": "object",
            "properties": {
                "action": {
                    "type": "string",
                    "enum": ["start", "exit", "next", "prev", "goto", "status"],
                    "description": "Presentation action"
                },
                "index": {
                    "type": "integer",
                    "minimum": 1,
                    "description": "action 'goto': target page (1-based, same as the 1 / N badge)"
                }
            },
            "required": ["action"]
        }),
        read_only: false,
        destructive: false,
        execute: |host, req| present_run(host, req).map_err(RpcError::from),
    }
}

// ─────────────────────────── viewport ───────────────────────────

#[derive(Clone, Copy, PartialEq, Eq)]
enum ViewAction {
    Zoom,
    Center,
    Fit,
    Reset,
}

impl ViewAction {
    fn as_str(self) -> &'static str {
        match self {
            Self::Zoom => "zoom",
            Self::Center => "center",
            Self::Fit => "fit",
            Self::Reset => "reset",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum FitTarget {
    All,
    Selection,
    Ids,
}

fn viewport_run(host: &mut dyn OpsHost, req: &Value) -> Result<Value, String> {
    let action = req_enum(
        req,
        "action",
        &[
            ("zoom", ViewAction::Zoom),
            ("center", ViewAction::Center),
            ("fit", ViewAction::Fit),
            ("reset", ViewAction::Reset),
        ],
    )?;
    match action {
        ViewAction::Zoom => {
            let zoom = req_number(req, "zoom")?;
            if zoom <= 0.0 {
                return Err("field 'zoom' must be a positive number".to_string());
            }
            host.session().viewport.set_zoom_centered(zoom);
        }
        ViewAction::Center => {
            let x = req_number(req, "x")?;
            let y = req_number(req, "y")?;
            host.session().viewport.pan = CanvasVector::new(x, y);
        }
        ViewAction::Fit => {
            let rect = fit_region(host.session(), req)?;
            host.session().viewport.fit_to_content(rect);
        }
        ViewAction::Reset => host.session().viewport.reset(),
    }
    let viewport = &host.session().viewport;
    Ok(json!({
        "action": action.as_str(),
        "zoom": viewport.zoom,
        "pan_x": viewport.pan.x,
        "pan_y": viewport.pan.y,
    }))
}

/// `fit` 的目标包围盒：先校验 `target` / `ids` 组合，再取并集（空内容报错，视口不变）。
fn fit_region(session: &Session, req: &Value) -> Result<CanvasRect, String> {
    let ids = opt_ids(req)?;
    let target = match req.get("target") {
        None | Some(Value::Null) => {
            if ids.is_some() {
                FitTarget::Ids
            } else {
                FitTarget::All
            }
        }
        Some(_) => req_enum(
            req,
            "target",
            &[
                ("all", FitTarget::All),
                ("selection", FitTarget::Selection),
                ("ids", FitTarget::Ids),
            ],
        )?,
    };
    if ids.is_some() && target != FitTarget::Ids {
        return Err("field 'ids' only applies to 'target': 'ids'".to_string());
    }
    match target {
        FitTarget::All => session
            .scene
            .content_bounding_rect()
            .ok_or_else(|| "nothing to fit (the canvas is empty)".to_string()),
        FitTarget::Selection => session
            .scene
            .selection_bounding_rect()
            .ok_or_else(|| "nothing to fit (the selection is empty)".to_string()),
        FitTarget::Ids => {
            let ids =
                ids.ok_or_else(|| "field 'ids' is required when 'target' is 'ids'".to_string())?;
            if ids.is_empty() {
                return Err("'ids' must not be empty".to_string());
            }
            union_rect(session, &ids)
                .ok_or_else(|| "nothing to fit (the canvas is empty)".to_string())
        }
    }
}

/// 显式目标 id 的视觉包围盒并集。
fn union_rect(session: &Session, ids: &[ItemId]) -> Option<CanvasRect> {
    let mut rect: Option<CanvasRect> = None;
    for id in ids {
        let item = session.scene.get_item(id)?;
        let r = item.bounding_rect();
        rect = Some(match rect {
            Some(b) => b.union(&r),
            None => r,
        });
    }
    rect
}

// ─────────────────────────── present ───────────────────────────

#[derive(Clone, Copy, PartialEq, Eq)]
enum PresentCmd {
    Start,
    Exit,
    Next,
    Prev,
    Goto,
    Status,
}

fn present_run(host: &mut dyn OpsHost, req: &Value) -> Result<Value, String> {
    let cmd = req_enum(
        req,
        "action",
        &[
            ("start", PresentCmd::Start),
            ("exit", PresentCmd::Exit),
            ("next", PresentCmd::Next),
            ("prev", PresentCmd::Prev),
            ("goto", PresentCmd::Goto),
            ("status", PresentCmd::Status),
        ],
    )?;
    let action = match cmd {
        PresentCmd::Start => PresentAction::Start,
        PresentCmd::Exit => PresentAction::Exit,
        PresentCmd::Next => PresentAction::Next,
        PresentCmd::Prev => PresentAction::Prev,
        PresentCmd::Goto => PresentAction::Goto(goto_page(req)?),
        PresentCmd::Status => PresentAction::Status,
    };
    let reply = host.present_control(action)?;
    Ok(json!({
        "active": reply.active,
        "index": reply.index,
        "count": reply.count,
    }))
}

/// `goto` 的页码：必填整数 ≥ 1（1 基；上限由宿主按实际页数校验）。
fn goto_page(req: &Value) -> Result<usize, String> {
    let v = req
        .get("index")
        .ok_or_else(|| "missing 'index' (1-based page number) for action 'goto'".to_string())?;
    let page = v
        .as_u64()
        .filter(|n| *n >= 1)
        .ok_or_else(|| "field 'index' must be an integer >= 1".to_string())?;
    usize::try_from(page).map_err(|_| "field 'index' is too large".to_string())
}
