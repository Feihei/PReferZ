use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use rusqlite::{params, Connection, OpenFlags};
use serde::{Deserialize, Serialize};

use preferz_core::item::{Item, ItemId, ItemKind};
use preferz_core::scene::Scene;
use preferz_core::transform::Transform;

use crate::schema::*;

/// 视口持久化元数据（存入 `.prz` 的 `metadata` 表）。
#[derive(Debug, Clone, Copy)]
pub struct ViewportMeta {
    pub pan_x: f32,
    pub pan_y: f32,
    pub zoom: f32,
}

impl Default for ViewportMeta {
    /// 文件未记录视口时的兜底值：原点、100% 缩放。
    fn default() -> Self {
        Self {
            pan_x: 0.0,
            pan_y: 0.0,
            zoom: 1.0,
        }
    }
}

#[derive(Debug)]
pub struct PrzFile {
    pub path: PathBuf,
    pub connection: Connection,
}

/// 加载结果：场景 + 图片字节映射（texture_id 字符串 → 原始图片字节）+ 视口元数据。
pub type LoadResult = (Scene, HashMap<String, Vec<u8>>, ViewportMeta);

impl PrzFile {
    /// 打开已存在的 `.prz` 文件。
    ///
    /// 会校验 `metadata.format == 'prz'`；格式不符（含 BeeRef 的 `.bee`——其
    /// items 表为 9 列 INTEGER id，与本格式不兼容）直接返回错误，而不是在后续
    /// 查询里抛出难懂的 `no such column`。
    pub fn open(path: &Path) -> Result<Self, Box<dyn std::error::Error>> {
        let conn = Connection::open(path)?;
        Self::open_connection(conn, Some(path))
    }

    /// 只读打开已存在的 `.prz` 文件（ADR-0009 / T4）：加载阶段用
    /// `SQLITE_OPEN_READ_ONLY` 连接，避免 [`Self::open_connection`] 的旧文件
    /// 补列迁移（`group_id`/`link`）或 SQLite 日志恢复试图拿写锁而干扰写作窗口。
    ///
    /// 旧文件缺列时退回普通 [`Self::open`]（仅缺列时才写，由它就地补列）；
    /// 非 prz / 损坏文件同样退回普通 open，以得到标准格式错误。
    /// 文件不存在时直接报错（只读连接不会创建空文件）。
    pub fn open_read_only(path: &Path) -> Result<Self, Box<dyn std::error::Error>> {
        let conn = Connection::open_with_flags(
            path,
            OpenFlags::SQLITE_OPEN_READ_ONLY
                | OpenFlags::SQLITE_OPEN_URI
                | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )?;
        // 只读连接上先探列：`group_id`/`link` 都在才走只读路径（不会触发 ALTER）
        if Self::has_current_columns(&conn).unwrap_or(false) {
            Self::open_connection(conn, Some(path))
        } else {
            // 释放只读连接再退回普通 open（缺列时由它补列；非法文件由它报格式错误）
            drop(conn);
            Self::open(path)
        }
    }

    /// `items` 表是否已具备当前 schema 的全部可选列（`group_id` / `link`）。
    /// 非 SQLite / 无 items 表 / 读取出错一律返回 `false`（由调用方退回普通 open）。
    fn has_current_columns(conn: &Connection) -> rusqlite::Result<bool> {
        let has_group_id: i64 = conn.query_row(
            "SELECT COUNT(*) FROM pragma_table_info('items') WHERE name = 'group_id'",
            [],
            |row| row.get(0),
        )?;
        let has_link: i64 = conn.query_row(
            "SELECT COUNT(*) FROM pragma_table_info('items') WHERE name = 'link'",
            [],
            |row| row.get(0),
        )?;
        Ok(has_group_id > 0 && has_link > 0)
    }

    /// 打开内存中的 `.prz` 字节（plan #25：内嵌帮助文档）。
    ///
    /// 经 `sqlite3_deserialize` 把字节装入内存库（rusqlite 0.42 的
    /// `deserialize_read_exact`：在空内存连接的 main 库上原位装载，数据由
    /// SQLite 接管），随后走与 [`Self::open`] 完全相同的格式校验与就地迁移。
    /// `path` 字段为空路径（无磁盘文件对应，对嵌入内容本就不应回存）。
    pub fn from_bytes(bytes: Vec<u8>) -> Result<Self, Box<dyn std::error::Error>> {
        let mut conn = Connection::open_in_memory()?;
        conn.deserialize_read_exact("main", &bytes[..], bytes.len(), false)?;
        Self::open_connection(conn, None)
    }

    /// open / from_bytes 的公共路径：格式校验（防在后续查询里抛难懂的
    /// `no such column`）+ 旧文件 group_id 就地补列（plan #13）。
    fn open_connection(
        conn: Connection,
        path: Option<&Path>,
    ) -> Result<Self, Box<dyn std::error::Error>> {
        // 错误信息里的标识：磁盘文件用路径，内存库用 <embedded>。
        let label = path
            .map(|p| p.display().to_string())
            .unwrap_or_else(|| "<embedded>".to_string());
        let format: Option<String> = conn
            .query_row(
                "SELECT value FROM metadata WHERE key = 'format'",
                [],
                |row| row.get::<_, String>(0),
            )
            .ok();
        match format.as_deref() {
            Some("prz") => {}
            other => {
                return Err(format!(
                    "{} 不是有效的 PReferZ 项目文件（metadata.format = {:?}，期望 \"prz\"）",
                    label,
                    other.unwrap_or("<缺失>")
                )
                .into());
            }
        }

        // plan #13：旧文件（version 3 之前建的 items 表）缺 group_id 列，就地补列。
        // CREATE TABLE IF NOT EXISTS 不会给已存在的表加列，open 时迁移一次即可。
        // plan #6 / H1：同理为 version 4 之前的文件补 link 列（元素超链接）。
        let has_group_id: i64 = conn.query_row(
            "SELECT COUNT(*) FROM pragma_table_info('items') WHERE name = 'group_id'",
            [],
            |row| row.get(0),
        )?;
        if has_group_id == 0 {
            conn.execute("ALTER TABLE items ADD COLUMN group_id TEXT", [])?;
        }
        let has_link: i64 = conn.query_row(
            "SELECT COUNT(*) FROM pragma_table_info('items') WHERE name = 'link'",
            [],
            |row| row.get(0),
        )?;
        if has_link == 0 {
            conn.execute("ALTER TABLE items ADD COLUMN link TEXT", [])?;
        }

        Ok(Self {
            path: path.map(Path::to_path_buf).unwrap_or_default(),
            connection: conn,
        })
    }

    /// 创建新文件并初始化 schema。
    pub fn create(path: &Path) -> Result<Self, Box<dyn std::error::Error>> {
        let conn = Connection::open(path)?;
        conn.execute_batch(Self::schema())?;
        Ok(Self {
            path: path.to_path_buf(),
            connection: conn,
        })
    }

    fn schema() -> &'static str {
        r#"
        CREATE TABLE IF NOT EXISTS items (
            id TEXT PRIMARY KEY,
            kind TEXT NOT NULL,
            data BLOB NOT NULL,
            transform TEXT NOT NULL,
            z INTEGER NOT NULL,
            group_id TEXT,
            link TEXT
        );
        CREATE TABLE IF NOT EXISTS sqlar (
            name TEXT PRIMARY KEY,
            sz INTEGER NOT NULL,
            data BLOB NOT NULL
        );
        CREATE TABLE IF NOT EXISTS metadata (
            key TEXT PRIMARY KEY,
            value TEXT NOT NULL
        );
        INSERT OR REPLACE INTO metadata (key, value) VALUES ('format', 'prz');
        INSERT OR REPLACE INTO metadata (key, value) VALUES ('version', '4');
        "#
    }

    /// 保存场景。
    ///
    /// - `images`: `texture_id` 字符串 → 原始图片字节（Pixmap item 的图片数据，存入 sqlar 表）。
    ///   若某 Pixmap 的 texture_id 不在 images 中，sqlar 中对应条目保留不变（不删除）。
    /// - `viewport`: 视口状态，写入 metadata 表。
    ///
    /// 策略：事务内全量替换 items + 增量同步 sqlar（仅写入 images 中提供的条目），
    /// 删除场景中已不存在的 Pixmap texture_id 对应的 sqlar 条目；仅在有删除时于
    /// commit 后尝试 VACUUM（VACUUM 失败降级为警告，不影响已提交的成功保存）。
    pub fn save_scene(
        &mut self,
        scene: &Scene,
        images: &HashMap<String, Vec<u8>>,
        viewport: ViewportMeta,
    ) -> Result<(), Box<dyn std::error::Error>> {
        let shared: HashMap<String, Arc<Vec<u8>>> = images
            .iter()
            .map(|(k, v)| (k.clone(), Arc::new(v.clone())))
            .collect();
        self.save_scene_shared(scene, &shared, viewport)
    }

    /// 与 [`Self::save_scene`] 相同，但图片字节按 `Arc` 共享（GUI 保存用：
    /// 避免每次保存把全部图片克隆一份进后台线程）。语义同上：`images` 里只
    /// 需包含需要写入/更新的条目，其余 sqlar 条目原样保留。
    ///
    /// 仅当本次保存确实删除了孤儿（或全部）sqlar 条目时才 `VACUUM`：此前
    /// 每次保存都无条件 VACUUM（整库重写）是保存慢的主因之一。
    pub fn save_scene_shared(
        &mut self,
        scene: &Scene,
        images: &HashMap<String, Arc<Vec<u8>>>,
        viewport: ViewportMeta,
    ) -> Result<(), Box<dyn std::error::Error>> {
        let mut sqlar_deleted = false;
        let tx = self.connection.transaction()?;

        // 1) 全量替换 items：先清空再插入
        tx.execute("DELETE FROM items", [])?;

        {
            let mut stmt = tx.prepare(insert_item_query())?;
            for item in &scene.items {
                let data = serde_json::to_vec(&item.kind)?;
                let transform = serde_json::to_string(&item.transform)?;
                stmt.execute(params![
                    item.id.to_string(),
                    item_kind_str(&item.kind),
                    data,
                    transform,
                    item.z,
                    item.group_id.map(|g| g.to_string()),
                    item.link,
                ])?;
            }
        }

        // 2) 收集场景中所有 Pixmap 的 texture_id（字符串），用于清理孤儿 sqlar 条目
        let mut live_textures: std::collections::HashSet<String> = std::collections::HashSet::new();
        for item in &scene.items {
            if let ItemKind::Pixmap { texture_id, .. } = &item.kind {
                live_textures.insert(texture_id.to_string());
            }
        }

        // 3) 写入 images 中提供的图片字节（INSERT OR REPLACE）
        {
            let mut stmt =
                tx.prepare("INSERT OR REPLACE INTO sqlar (name, sz, data) VALUES (?, ?, ?)")?;
            for (name, bytes) in images {
                stmt.execute(params![name, bytes.len() as i64, bytes.as_slice()])?;
            }
        }

        // 4) 删除孤儿 sqlar 条目（场景中已不存在的 texture_id）
        if !live_textures.is_empty() {
            // 逐个删除（避免动态拼接 IN 子句的 SQL 注入风险）
            let mut stmt = tx.prepare("DELETE FROM sqlar WHERE name = ?")?;
            // 先收集所有 sqlar name，再筛除 live 的
            let all_names: Vec<String> = {
                let mut s = tx.prepare("SELECT name FROM sqlar")?;
                let rows = s.query_map([], |r| r.get::<_, String>(0))?;
                rows.filter_map(|r| r.ok()).collect()
            };
            for name in all_names {
                if !live_textures.contains(&name) {
                    sqlar_deleted |= stmt.execute(params![name])? > 0;
                }
            }
        } else {
            sqlar_deleted |= tx.execute("DELETE FROM sqlar", [])? > 0;
        }

        // 5) 视口元数据
        tx.execute(
            insert_metadata_query(),
            params!["viewport_pan_x", viewport.pan_x.to_string()],
        )?;
        tx.execute(
            insert_metadata_query(),
            params!["viewport_pan_y", viewport.pan_y.to_string()],
        )?;
        tx.execute(
            insert_metadata_query(),
            params!["viewport_zoom", viewport.zoom.to_string()],
        )?;
        tx.execute(
            insert_metadata_query(),
            params!["next_z", scene.next_z.to_string()],
        )?;
        // 颜色语义标记：v0.6 起元素颜色统一存"基色空间"（渲染时才套暗色滤镜）。
        // 旧文件缺此键 → 加载时做一次性颜色迁移（见 load_scene）。
        tx.execute(insert_metadata_query(), params!["color_space", "base"])?;

        tx.commit()?;

        // 6) 仅在确实删除了 sqlar 条目时才 VACUUM 收缩空间（事务外执行）：
        //    无条件 VACUUM 会把整库重写一遍，是每次保存慢的主因之一。
        //    VACUUM 在 commit 之后执行，失败只代表空间未回收、数据已落盘成功，
        //    降级为 log::warn! 而不返回 Err（G8：避免前端误报保存失败并保留脏标记）。
        if sqlar_deleted {
            if let Err(e) = self.connection.execute("VACUUM", []) {
                log::warn!("保存已提交，但 VACUUM 空间回收失败（不影响数据）: {e}");
            }
        }
        Ok(())
    }

    /// 加载场景。
    ///
    /// 返回 `(Scene, images, ViewportMeta)`：
    /// - `images`: `texture_id` 字符串 → 原始图片字节（从 sqlar 表读出）
    /// - `ViewportMeta`: metadata 中的视口数据；文件未记录时返回 [`ViewportMeta::default`]
    ///
    /// 加载后会清空 Text item 的 `measured_size` 与 `editing`（运行时状态不持久化）。
    pub fn load_scene(&self) -> Result<LoadResult, Box<dyn std::error::Error>> {
        let mut scene = Scene::new();
        let mut images: HashMap<String, Vec<u8>> = HashMap::new();

        // 1) 读取 items
        {
            let mut stmt = self.connection.prepare(select_all_items_query())?;
            let rows = stmt.query_map([], |row| {
                let id_str: String = row.get(0)?;
                let kind_str: String = row.get(1)?;
                let data_blob: Vec<u8> = row.get(2)?;
                let transform_str: String = row.get(3)?;
                let z: i32 = row.get(4)?;
                let group_id: Option<String> = row.get(5)?;
                let link: Option<String> = row.get(6)?;
                Ok((
                    id_str,
                    kind_str,
                    data_blob,
                    transform_str,
                    z,
                    group_id,
                    link,
                ))
            })?;

            for row in rows {
                let (id_str, _kind_str, data_blob, transform_str, z, group_id_str, link) = row?;
                let id = ItemId::parse_str(&id_str)
                    .map_err(|e| format!("invalid item id '{}': {}", id_str, e))?;
                let group_id = match group_id_str {
                    Some(s) => Some(
                        ItemId::parse_str(&s)
                            .map_err(|e| format!("invalid group id '{}': {}", s, e))?,
                    ),
                    None => None,
                };

                // 反序列化 ItemKind（先过 plan #24 legacy elbow 迁移 shim），清空运行时字段
                let mut value: serde_json::Value = serde_json::from_slice(&data_blob)?;
                migrate_legacy_elbow(&mut value);
                let mut kind: ItemKind = serde_json::from_value(value)?;
                if let ItemKind::Text {
                    editing,
                    measured_size,
                    ..
                } = &mut kind
                {
                    *editing = false;
                    *measured_size = None;
                }

                let transform: Transform = serde_json::from_str(&transform_str)?;

                let mut item = Item {
                    id,
                    kind,
                    transform,
                    z,
                    group_id,
                    link,
                };
                // P2 迁移：文字以 `font_size` 为唯一尺寸源——把历史 Text 的
                // `transform.scale` 烘焙进字号并清 flip（等价旧渲染公式
                // `font_size × |scale.x|`）；非 Text 或无遗留缩放时无副作用。
                item.normalize_text_transform();
                // 保留 z（add_item_preserve_z 会推进 next_z）
                scene.add_item_preserve_z(item);
            }
        }

        // 2) 读取 sqlar 图片数据
        {
            let mut stmt = self.connection.prepare("SELECT name, data FROM sqlar")?;
            let rows = stmt.query_map([], |row| {
                let name: String = row.get(0)?;
                let data: Vec<u8> = row.get(1)?;
                Ok((name, data))
            })?;
            for row in rows {
                let (name, data) = row?;
                images.insert(name, data);
            }
        }

        // 3) 读取视口元数据
        let viewport = self.load_viewport_meta()?;

        // 4) 端点绑定自愈：历史版本允许把线类当吸附目标，写出的脏绑定会让
        // elbow 取向 / 首段 heading 翻转。加载时清掉非法绑定并重算受影响
        // elbow 的取向，合法绑定与存档格式均不变。
        scene.sanitize_invalid_bindings();

        // 5) 旧档颜色迁移（v0.6 及以前存"创作时主题下的显示色"）：缺 color_space
        // 标记即视为旧档，按整档投票判回基色空间；新档标记 base 直接跳过。
        if !matches!(self.load_color_space()?.as_deref(), Some("base")) {
            preferz_core::color_space::migrate_legacy_scene(&mut scene);
        }

        Ok((scene, images, viewport))
    }

    /// 读取颜色语义标记（`metadata.color_space`）。旧档不存在该键 → `None`。
    fn load_color_space(&self) -> Result<Option<String>, Box<dyn std::error::Error>> {
        let mut stmt = self
            .connection
            .prepare("SELECT value FROM metadata WHERE key = 'color_space'")?;
        let mut rows = stmt.query([])?;
        match rows.next()? {
            Some(row) => Ok(Some(row.get(0)?)),
            None => Ok(None),
        }
    }

    fn load_viewport_meta(&self) -> Result<ViewportMeta, Box<dyn std::error::Error>> {
        let mut map: HashMap<String, String> = HashMap::new();
        let mut stmt = self.connection.prepare(select_metadata_query())?;
        let rows = stmt.query_map([], |row| {
            let k: String = row.get(0)?;
            let v: String = row.get(1)?;
            Ok((k, v))
        })?;
        for row in rows {
            let (k, v) = row?;
            map.insert(k, v);
        }

        match (
            map.get("viewport_pan_x"),
            map.get("viewport_pan_y"),
            map.get("viewport_zoom"),
        ) {
            (Some(x), Some(y), Some(z)) => Ok(ViewportMeta {
                pan_x: x.parse().unwrap_or_default(),
                pan_y: y.parse().unwrap_or_default(),
                zoom: z.parse().unwrap_or(1.0),
            }),
            _ => Ok(ViewportMeta::default()),
        }
    }

    pub fn close(&self) -> Result<(), Box<dyn std::error::Error>> {
        // SQLite connection 在 Drop 时自动关闭
        Ok(())
    }
}

fn item_kind_str(kind: &ItemKind) -> &'static str {
    match kind {
        ItemKind::Pixmap { .. } => "pixmap",
        ItemKind::Text { .. } => "text",
        ItemKind::Shape { .. } => "shape",
        ItemKind::Frame { .. } => "frame",
        ItemKind::Freedraw { .. } => "freedraw",
        ItemKind::Chart { .. } => "chart",
    }
}

/// plan #24 迁移 shim：legacy `CurveType::Elbow`（挂在 Polyline 上的曲线模式，
/// serde 小写 `"elbow"`）→ 独立 `ShapeType::Elbow`。core 枚举已移除该变体，
/// 旧 `.prz` 的 kind JSON 在反序列化**之前**于此改写：
///
/// - 两点线 → `shape_type: "Elbow"`（`elbow_mid_offset` 原样保留；`curve_type`
///   归 `straight`、`closed` 归 `false`——对 Elbow 无语义）；
/// - 多顶点线 → 保持 Polyline、`curve_type` 归 `straight`（顶点原样保留——其
///   渲染路径本就是正交折线，**视觉无损**，仅顶点从 bar 锚定变自由点）。
///
/// 保存后再打开不再出现 legacy 形态（新写入恒为新类型）。
fn migrate_legacy_elbow(value: &mut serde_json::Value) {
    let Some(shape) = value.get_mut("Shape") else {
        return;
    };
    if shape.get("curve_type").and_then(|v| v.as_str()) != Some("elbow") {
        return;
    }
    let two_point = shape
        .get("points")
        .and_then(|p| p.as_array())
        .is_some_and(|a| a.len() == 2);
    if two_point {
        shape["shape_type"] = serde_json::json!("Elbow");
        shape["curve_type"] = serde_json::json!("straight");
        shape["closed"] = serde_json::json!(false);
    } else {
        shape["curve_type"] = serde_json::json!("straight");
        shape["elbow_mid_offset"] = serde_json::json!(0.0);
    }
}

/// 文本数据（兼容旧 schema 的序列化结构，保留供未来迁移使用）。
#[derive(Debug, Serialize, Deserialize)]
pub struct TextData {
    pub content: String,
    pub font_size: f32,
    pub color: [u8; 4],
}

#[cfg(test)]
mod tests {
    use super::*;
    use preferz_core::item::{Item, ItemKind};
    use preferz_core::shape::{ArrowHeadStyle, ShapeType, StrokeStyle};
    use preferz_core::spaces::CanvasVector;
    use std::path::PathBuf;

    /// 生成唯一临时文件路径（不引入 tempfile 依赖）。
    fn tmp_path(suffix: &str) -> PathBuf {
        let mut p = std::env::temp_dir();
        p.push(format!(
            "preferz_test_{}_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos(),
            suffix
        ));
        p
    }

    /// plan #24：旧 `.prz` 的 legacy `curve_type:"elbow"`（Polyline 曲线模式）在
    /// 加载时迁移——两点线 → `ShapeType::Elbow`（偏移保留）；多顶点线 →
    /// `Polyline + Straight`（顶点原样，视觉无损）。保存重开后恒为新类型。
    #[test]
    fn legacy_elbow_items_migrate_on_load() {
        use rusqlite::params;

        let path = tmp_path("legacy_elbow.prz");
        let mut scene = Scene::new();
        // 两点 elbow（带用户拖过的 bar 偏移）
        let mut two = Item::new_elbow(
            vec![(0.0, 0.0), (200.0, 100.0)],
            (200.0, 100.0),
            None,
            Some(ArrowHeadStyle::Arrow),
            10.0,
            20.0,
            StrokeStyle::default(),
        );
        if let ItemKind::Shape {
            elbow_mid_offset, ..
        } = &mut two.kind
        {
            *elbow_mid_offset = 30.0;
        }
        // 多顶点 elbow（plan #21 时代的顶点锚定形态）
        let multi = Item::new_polyline(
            vec![(0.0, 0.0), (50.0, 100.0), (100.0, 0.0)],
            (100.0, 100.0),
            None,
            None,
            false,
            5.0,
            5.0,
            StrokeStyle::default(),
        );
        let two_id = two.id;
        let multi_id = multi.id;
        scene.add_item(two);
        scene.add_item(multi);
        {
            let mut prz = PrzFile::create(&path).unwrap();
            prz.save_scene(&scene, &HashMap::new(), ViewportMeta::default())
                .unwrap();
        }

        // 篡改为 legacy 形态：shape_type 改回 Polyline、curve_type 改 "elbow"
        // （模拟 plan #24 之前版本写入的文件）
        {
            let prz = PrzFile::open(&path).unwrap();
            let rows: Vec<(String, Vec<u8>)> = {
                let mut stmt = prz
                    .connection
                    .prepare("SELECT id, data FROM items")
                    .unwrap();
                let rows = stmt
                    .query_map([], |r| {
                        Ok((r.get::<_, String>(0)?, r.get::<_, Vec<u8>>(1)?))
                    })
                    .unwrap()
                    .collect::<Result<_, _>>()
                    .unwrap();
                rows
            };
            assert_eq!(rows.len(), 2, "两个 item 都应入库");
            for (id, blob) in rows {
                let mut v: serde_json::Value = serde_json::from_slice(&blob).unwrap();
                if let Some(shape) = v.get_mut("Shape") {
                    shape["shape_type"] = serde_json::json!("Polyline");
                    shape["curve_type"] = serde_json::json!("elbow");
                }
                let new_blob = serde_json::to_vec(&v).unwrap();
                prz.connection
                    .execute(
                        "UPDATE items SET data = ?1 WHERE id = ?2",
                        params![new_blob, id],
                    )
                    .unwrap();
            }
        }

        // 加载：迁移 shim 生效
        let loaded = {
            let prz = PrzFile::open(&path).unwrap();
            prz.load_scene().unwrap()
        };
        let scene = loaded.0;
        let two = scene.get_item(&two_id).unwrap();
        match &two.kind {
            ItemKind::Shape {
                shape_type,
                points,
                elbow_mid_offset,
                curve_type,
                ..
            } => {
                assert_eq!(
                    *shape_type,
                    ShapeType::Elbow,
                    "两点线应迁移为独立 Elbow 类型"
                );
                assert_eq!(points.len(), 2);
                assert!((*elbow_mid_offset - 30.0).abs() < 1e-6, "bar 偏移应保留");
                assert_eq!(*curve_type, preferz_core::shape::CurveType::Straight);
            }
            _ => panic!("应为 Shape"),
        }
        let multi = scene.get_item(&multi_id).unwrap();
        match &multi.kind {
            ItemKind::Shape {
                shape_type,
                points,
                curve_type,
                ..
            } => {
                assert_eq!(
                    *shape_type,
                    ShapeType::Polyline,
                    "多顶点线应迁移为 Polyline + Straight（视觉无损）"
                );
                assert_eq!(points.len(), 3, "顶点原样保留");
                assert_eq!(*curve_type, preferz_core::shape::CurveType::Straight);
            }
            _ => panic!("应为 Shape"),
        }

        // 保存重开：恒为新类型（kind JSON 不再出现 legacy "elbow" 曲线模式）
        let path2 = tmp_path("legacy_elbow_resave.prz");
        {
            let mut prz = PrzFile::create(&path2).unwrap();
            prz.save_scene(&scene, &HashMap::new(), ViewportMeta::default())
                .unwrap();
        }
        let prz = PrzFile::open(&path2).unwrap();
        let mut stmt = prz.connection.prepare("SELECT data FROM items").unwrap();
        let blobs: Vec<Vec<u8>> = stmt
            .query_map([], |r| r.get::<_, Vec<u8>>(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        assert_eq!(blobs.len(), 2);
        for blob in blobs {
            let text = String::from_utf8(blob).unwrap();
            assert!(
                !text.contains("\"elbow\""),
                "重存后不应再有 legacy 曲线模式"
            );
        }
    }

    #[test]
    fn prz_save_load_roundtrip() {
        let path = tmp_path("roundtrip.prz");
        // 构造场景：一个 Pixmap + 一个 Text
        let mut scene = Scene::new();
        let tex_id = 42u64;
        scene.add_item(Item::new_pixmap(
            tex_id,
            Some("test.png".to_string()),
            (100, 80),
            10.0,
            20.0,
            1.5,
            1.5,
        ));
        scene.add_item(Item::new_text(
            "你好".to_string(),
            5.0,
            6.0,
            24.0,
            [255, 255, 255, 255],
        ));
        // 给 text item 设置 measured_size（加载后应被清空）
        if let Some(item) = scene.items.last_mut() {
            if let ItemKind::Text { measured_size, .. } = &mut item.kind {
                *measured_size = Some((99.0, 99.0));
            }
        }

        let mut images = HashMap::new();
        images.insert(tex_id.to_string(), vec![1u8, 2, 3, 4, 5]);
        let viewport = ViewportMeta {
            pan_x: 100.0,
            pan_y: 200.0,
            zoom: 1.5,
        };

        // 保存
        {
            let mut prz = PrzFile::create(&path).unwrap();
            prz.save_scene(&scene, &images, viewport).unwrap();
        }

        // 加载
        let prz = PrzFile::open(&path).unwrap();
        let (loaded_scene, loaded_images, loaded_vp) = prz.load_scene().unwrap();

        // 验证 items 数量
        assert_eq!(loaded_scene.items.len(), 2);
        // 验证 Pixmap
        let pixmap = loaded_scene
            .items
            .iter()
            .find(|i| matches!(i.kind, ItemKind::Pixmap { .. }))
            .unwrap();
        if let ItemKind::Pixmap {
            texture_id,
            filename,
            original_size,
            ..
        } = &pixmap.kind
        {
            assert_eq!(*texture_id, tex_id);
            assert_eq!(filename.as_deref(), Some("test.png"));
            assert_eq!(*original_size, (100, 80));
        }
        assert_eq!(pixmap.transform.pos, CanvasVector::new(10.0, 20.0));
        assert_eq!(pixmap.transform.scale, CanvasVector::new(1.5, 1.5));
        // 验证 Text + measured_size 被清空
        let text = loaded_scene
            .items
            .iter()
            .find(|i| matches!(i.kind, ItemKind::Text { .. }))
            .unwrap();
        if let ItemKind::Text {
            content,
            font_size,
            measured_size,
            editing,
            ..
        } = &text.kind
        {
            assert_eq!(content, "你好");
            assert_eq_float(*font_size, 24.0);
            assert!(measured_size.is_none(), "measured_size 应被清空");
            assert!(!*editing, "editing 应为 false");
        }
        // 验证图片字节
        assert_eq!(
            loaded_images.get(&tex_id.to_string()),
            Some(&vec![1u8, 2, 3, 4, 5])
        );
        // 验证视口元数据
        assert_eq_float(loaded_vp.pan_x, 100.0);
        assert_eq_float(loaded_vp.pan_y, 200.0);
        assert_eq_float(loaded_vp.zoom, 1.5);
        // 验证 next_z
        assert_eq!(loaded_scene.next_z, scene.next_z);

        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn prz_save_load_chart_roundtrip() {
        use preferz_core::item::{ChartType, CHART_DEFAULT_COLOR, CHART_DEFAULT_SIZE};
        let path = tmp_path("chart_roundtrip.prz");
        let mut scene = Scene::new();
        let item = Item::new_chart(
            ChartType::Line,
            vec!["一月".to_string(), "二月".to_string(), "三月".to_string()],
            vec![12.0, -3.5, 40.0],
            7.0,
            8.0,
        );
        let expected_id = item.id;
        scene.add_item(item);

        {
            let mut prz = PrzFile::create(&path).unwrap();
            prz.save_scene(&scene, &HashMap::new(), ViewportMeta::default())
                .unwrap();
        }
        let prz = PrzFile::open(&path).unwrap();
        let (loaded, _images, _vp) = prz.load_scene().unwrap();

        assert_eq!(loaded.items.len(), 1);
        let it = &loaded.items[0];
        assert_eq!(it.id, expected_id);
        if let ItemKind::Chart {
            chart_type,
            base_size,
            labels,
            values,
            color,
            stroke_width,
            sloppiness,
            ..
        } = &it.kind
        {
            assert_eq!(*chart_type, ChartType::Line);
            assert_eq!(*base_size, CHART_DEFAULT_SIZE);
            assert_eq!(
                labels,
                &vec!["一月".to_string(), "二月".to_string(), "三月".to_string()]
            );
            assert_eq!(values, &vec![12.0, -3.5, 40.0]);
            assert_eq!(*color, CHART_DEFAULT_COLOR);
            assert_eq_float(*stroke_width, 2.0);
            // 新存档显式序列化手绘字段：图表默认 Architect
            assert_eq!(*sloppiness, preferz_core::shape::Sloppiness::Architect);
        } else {
            panic!("应为 Chart kind");
        }

        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn prz_save_load_line_roundtrip() {
        let path = tmp_path("line_roundtrip.prz");
        // 构造场景：一个线性对象 Polyline（终点箭头）
        let mut scene = Scene::new();
        scene.add_item(Item::new_polyline(
            vec![(0.0, 0.0), (80.0, 40.0)],
            (80.0, 40.0),
            None,
            Some(ArrowHeadStyle::Arrow),
            false,
            30.0,
            40.0,
            StrokeStyle::default(),
        ));

        let viewport = ViewportMeta {
            pan_x: 0.0,
            pan_y: 0.0,
            zoom: 1.0,
        };
        {
            let mut prz = PrzFile::create(&path).unwrap();
            prz.save_scene(&scene, &HashMap::new(), viewport).unwrap();
        }

        // 加载
        let prz = PrzFile::open(&path).unwrap();
        let (loaded_scene, _, _) = prz.load_scene().unwrap();
        assert_eq!(loaded_scene.items.len(), 1);
        let line = &loaded_scene.items[0];
        match &line.kind {
            ItemKind::Shape {
                shape_type,
                base_size,
                points,
                start_arrow,
                end_arrow,
                closed,
                ..
            } => {
                assert_eq!(*shape_type, ShapeType::Polyline);
                assert_eq!(*base_size, (80.0, 40.0));
                assert_eq!(points, &vec![(0.0, 0.0), (80.0, 40.0)]);
                assert_eq!(*start_arrow, None);
                assert_eq!(*end_arrow, Some(ArrowHeadStyle::Arrow));
                assert!(!*closed);
            }
            _ => panic!("expected Shape kind"),
        }
        assert_eq!(line.transform.pos, CanvasVector::new(30.0, 40.0));
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn prz_save_load_freedraw_roundtrip() {
        // plan #10：墨迹 kind 存于 data JSON blob，无 schema 迁移——存读保真。
        let path = tmp_path("freedraw_roundtrip.prz");
        let mut scene = Scene::new();
        scene.add_item(Item::new_freedraw(
            &[(50.0, 60.0), (90.0, 60.0), (110.0, 100.0)],
            &[1.0, 0.6, 0.3],
            5.0,
            [200, 40, 40, 255],
        ));
        let viewport = ViewportMeta {
            pan_x: 0.0,
            pan_y: 0.0,
            zoom: 1.0,
        };
        {
            let mut prz = PrzFile::create(&path).unwrap();
            prz.save_scene(&scene, &HashMap::new(), viewport).unwrap();
        }
        let prz = PrzFile::open(&path).unwrap();
        let (loaded, _, _) = prz.load_scene().unwrap();
        assert_eq!(loaded.items.len(), 1);
        let it = &loaded.items[0];
        // 中心线 AABB 左上角 (50,60) 落进 transform.pos，点归一到局部。
        assert_eq!(it.transform.pos, CanvasVector::new(50.0, 60.0));
        match &it.kind {
            ItemKind::Freedraw {
                points,
                pressures,
                stroke_width,
                color,
            } => {
                assert_eq!(points, &vec![(0.0, 0.0), (40.0, 0.0), (60.0, 40.0)]);
                assert_eq!(pressures, &vec![1.0, 0.6, 0.3]);
                assert_eq!(*stroke_width, 5.0);
                assert_eq!(*color, [200, 40, 40, 255]);
            }
            _ => panic!("expected Freedraw kind"),
        }
        let _ = std::fs::remove_file(&path);
    }

    /// from_bytes（plan #25）：save → 读字节 → 内存打开 → load_scene
    /// 应与磁盘路径等价，且 path 字段为空（嵌入内容无磁盘对应）。
    #[test]
    fn prz_from_bytes_roundtrip() {
        let path = tmp_path("memload.prz");
        let mut scene = Scene::new();
        scene.add_item(Item::new_text(
            "帮助".to_string(),
            0.0,
            0.0,
            20.0,
            [30, 30, 30, 255],
        ));
        {
            let mut prz = PrzFile::create(&path).unwrap();
            prz.save_scene(&scene, &HashMap::new(), ViewportMeta::default())
                .unwrap();
        }
        let bytes = std::fs::read(&path).unwrap();

        let prz = PrzFile::from_bytes(bytes).unwrap();
        let (loaded, _images, vp) = prz.load_scene().unwrap();
        assert_eq!(loaded.items.len(), 1);
        assert_eq_float(vp.pan_x, 0.0);
        assert_eq_float(vp.zoom, 1.0);
        assert!(prz.path.as_os_str().is_empty(), "内存库的 path 字段应为空");
        let _ = std::fs::remove_file(&path);
    }

    /// 非 PReferZ 的 SQLite 文件（含 BeeRef 的 .bee）应被 `open` 明确拒绝，
    /// 而不是在后续查询里抛出 `no such column` 之类的底层错误。
    #[test]
    fn open_rejects_non_prz_file() {
        let path = tmp_path("foreign.bee");
        {
            // 模拟 BeeRef 的 items 表：9 列、INTEGER id、transform 分列存储
            let conn = Connection::open(&path).unwrap();
            conn.execute_batch(
                "CREATE TABLE items (
                    id INTEGER PRIMARY KEY,
                    type TEXT NOT NULL,
                    x REAL DEFAULT 0,
                    y REAL DEFAULT 0,
                    z REAL DEFAULT 0,
                    scale REAL DEFAULT 1,
                    rotation REAL DEFAULT 0,
                    flip INTEGER DEFAULT 1,
                    data JSON
                );
                CREATE TABLE sqlar (
                    name TEXT PRIMARY KEY,
                    item_id INTEGER NOT NULL UNIQUE,
                    mode INT,
                    mtime INT,
                    sz INT,
                    data BLOB
                );",
            )
            .unwrap();
        }
        let err = PrzFile::open(&path).expect_err("应拒绝非 prz 文件");
        assert!(
            err.to_string().contains("不是有效的 PReferZ 项目文件"),
            "错误信息应可读，实际: {err}"
        );
        let _ = std::fs::remove_file(&path);
    }

    /// 文件未记录视口时，`load_scene` 应返回默认视口而非失败。
    #[test]
    fn load_scene_falls_back_to_default_viewport() {
        let path = tmp_path("noviewport.prz");
        {
            let mut prz = PrzFile::create(&path).unwrap();
            prz.save_scene(&Scene::new(), &HashMap::new(), ViewportMeta::default())
                .unwrap();
            // 清掉视口元数据，模拟早期文件
            prz.connection
                .execute("DELETE FROM metadata WHERE key LIKE 'viewport%'", [])
                .unwrap();
        }
        let prz = PrzFile::open(&path).unwrap();
        let (_scene, _images, vp) = prz.load_scene().unwrap();
        assert_eq_float(vp.pan_x, 0.0);
        assert_eq_float(vp.pan_y, 0.0);
        assert_eq_float(vp.zoom, 1.0);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn orphan_sqlar_cleaned_on_save() {
        let path = tmp_path("orphan.prz");
        let tex_id = 7u64;
        let mut scene = Scene::new();
        scene.add_item(Item::new_pixmap(tex_id, None, (10, 10), 0.0, 0.0, 1.0, 1.0));
        let mut images = HashMap::new();
        images.insert(tex_id.to_string(), vec![9u8, 9]);

        // 第一次保存
        {
            let mut prz = PrzFile::create(&path).unwrap();
            prz.save_scene(&scene, &images, ViewportMeta::default())
                .unwrap();
        }
        // 第二次保存：删除 Pixmap，只留 Text（sqlar 应被清空）
        let mut scene2 = Scene::new();
        scene2.add_item(Item::new_text(
            "x".to_string(),
            0.0,
            0.0,
            16.0,
            [255, 255, 255, 255],
        ));
        {
            let mut prz = PrzFile::open(&path).unwrap();
            prz.save_scene(&scene2, &HashMap::new(), ViewportMeta::default())
                .unwrap();
        }
        let prz = PrzFile::open(&path).unwrap();
        let (_s, images2, _vp) = prz.load_scene().unwrap();
        assert!(images2.is_empty(), "孤儿 sqlar 条目应被清除");
        let _ = std::fs::remove_file(&path);
    }

    fn assert_eq_float(a: f32, b: f32) {
        assert!((a - b).abs() < 1e-5, "float mismatch: {} vs {}", a, b);
    }

    // ─────────────────────── 编组持久化（plan #13） ───────────────────────

    #[test]
    fn prz_save_load_group_roundtrip() {
        let path = tmp_path("group.prz");
        let mut scene = Scene::new();
        let a = Item::new_shape(
            ShapeType::Rectangle,
            (50.0, 50.0),
            0.0,
            0.0,
            StrokeStyle::default(),
            None,
        );
        let b = Item::new_shape(
            ShapeType::Rectangle,
            (50.0, 50.0),
            100.0,
            0.0,
            StrokeStyle::default(),
            None,
        );
        let (a_id, b_id) = (a.id, b.id);
        scene.add_item(a);
        scene.add_item(b);
        let gid = scene.group(&[a_id, b_id]).unwrap();

        {
            let mut prz = PrzFile::create(&path).unwrap();
            prz.save_scene(&scene, &HashMap::new(), ViewportMeta::default())
                .unwrap();
        }
        let prz = PrzFile::open(&path).unwrap();
        let (loaded, _images, _vp) = prz.load_scene().unwrap();
        assert_eq!(loaded.items.len(), 2);
        assert_eq!(loaded.get_item(&a_id).unwrap().group_id, Some(gid));
        assert_eq!(loaded.get_item(&b_id).unwrap().group_id, Some(gid));
        let _ = std::fs::remove_file(&path);
    }

    /// plan #6 / H1：link 字段随 save/load 往返保真；旧库（无 link 列）
    /// 经 open_connection 补列后加载不失败、link 为 None。
    #[test]
    fn prz_save_load_link_roundtrip() {
        let path = tmp_path("link.prz");
        let mut scene = Scene::new();
        scene.add_item(Item::new_text(
            "带链接".to_string(),
            0.0,
            0.0,
            16.0,
            [255, 255, 255, 255],
        ));
        let id = scene.items[0].id;
        scene.items[0].link = Some("https://example.com".to_string());
        {
            let mut prz = PrzFile::create(&path).unwrap();
            prz.save_scene(&scene, &HashMap::new(), ViewportMeta::default())
                .unwrap();
        }
        let prz = PrzFile::open(&path).unwrap();
        let (loaded, _img, _vp) = prz.load_scene().unwrap();
        assert_eq!(loaded.items.len(), 1);
        assert_eq!(loaded.items[0].link.as_deref(), Some("https://example.com"));
        assert_eq!(loaded.items[0].id, id);
        let _ = std::fs::remove_file(&path);
    }

    /// 旧版 .prz（items 表 5 列、无 group_id 列）：open 应自动补列，加载不失败。
    #[test]
    fn prz_open_migrates_legacy_items_without_group_column() {
        use rusqlite::Connection;
        let path = tmp_path("legacy5col.prz");
        // ItemId = uuid::Uuid 别名；fileio 不直接依赖 uuid crate，经 core 间接使用
        let a_id = preferz_core::item::ItemId::new_v4();
        {
            let conn = Connection::open(&path).unwrap();
            conn.execute_batch(
                "CREATE TABLE items (
                    id TEXT PRIMARY KEY,
                    kind TEXT NOT NULL,
                    data BLOB NOT NULL,
                    transform TEXT NOT NULL,
                    z INTEGER NOT NULL
                );
                CREATE TABLE sqlar (name TEXT PRIMARY KEY, sz INTEGER NOT NULL, data BLOB NOT NULL);
                CREATE TABLE metadata (key TEXT PRIMARY KEY, value TEXT NOT NULL);
                INSERT INTO metadata (key, value) VALUES ('format', 'prz');",
            )
            .unwrap();
            let shape_kind = serde_json::json!({
                "Shape": {
                    "shape_type": "Rectangle",
                    "base_size": [50.0, 50.0],
                    "points": [],
                    "stroke": { "color": [30,30,30,255], "width": 2.0, "dash": "Solid" },
                    "fill": null,
                    "start_arrow": null,
                    "end_arrow": null,
                    "seed": 0
                }
            });
            conn.execute(
                "INSERT INTO items (id, kind, data, transform, z) VALUES (?, ?, ?, ?, ?)",
                rusqlite::params![
                    a_id.to_string(),
                    "shape",
                    serde_json::to_vec(&shape_kind).unwrap(),
                    serde_json::to_string(&serde_json::json!({
                        "pos": [0.0, 0.0],
                        "scale": [1.0, 1.0],
                        "rotation": 0.0,
                        "flip_h": false,
                        "flip_v": false
                    }))
                    .unwrap(),
                    0
                ],
            )
            .unwrap();
        }

        let prz = PrzFile::open(&path).unwrap();
        let (scene, _images, _vp) = prz.load_scene().unwrap();
        assert_eq!(scene.items.len(), 1);
        assert_eq!(scene.items[0].id, a_id);
        assert_eq!(scene.items[0].group_id, None, "旧文件加载后应未编组");
        let _ = std::fs::remove_file(&path);
    }

    /// 只读打开（ADR-0009 / T4）：列完备文件走 SQLITE_OPEN_READ_ONLY，
    /// 加载不改写文件、连接拒绝任何写入。
    #[test]
    fn open_read_only_loads_without_mutating_and_rejects_writes() {
        let path = tmp_path("ro_ok.prz");
        let mut scene = Scene::new();
        scene.add_item(Item::new_text(
            "只读".to_string(),
            0.0,
            0.0,
            20.0,
            [30, 30, 30, 255],
        ));
        {
            let mut prz = PrzFile::create(&path).unwrap();
            prz.save_scene(&scene, &HashMap::new(), ViewportMeta::default())
                .unwrap();
        }
        let before = std::fs::read(&path).unwrap();
        let mut prz = PrzFile::open_read_only(&path).unwrap();
        let (loaded, _images, _vp) = prz.load_scene().unwrap();
        assert_eq!(loaded.items.len(), 1);
        let after = std::fs::read(&path).unwrap();
        assert_eq!(before, after, "只读打开 + 加载不得改写文件");

        // 连接确为只读：保存应被 SQLite 拒绝（不是静默写成功）
        let err = prz
            .save_scene(&scene, &HashMap::new(), ViewportMeta::default())
            .expect_err("只读连接上保存应失败");
        assert!(
            err.to_string().to_ascii_lowercase().contains("readonly")
                || err.to_string().to_ascii_lowercase().contains("read-only"),
            "错误应为只读数据库错误，实际: {err}"
        );
        let _ = std::fs::remove_file(&path);
    }

    /// 旧档缺 group_id / link 列：只读打开退回普通 open，由它就地补列并可加载。
    #[test]
    fn open_read_only_falls_back_to_migrate_legacy_columns() {
        let path = tmp_path("ro_legacy.prz");
        {
            let mut prz = PrzFile::create(&path).unwrap();
            prz.save_scene(&Scene::new(), &HashMap::new(), ViewportMeta::default())
                .unwrap();
            // 模拟旧档：去掉 group_id / link 列（SQLite 3.35+ DROP COLUMN）
            prz.connection
                .execute_batch(
                    "ALTER TABLE items DROP COLUMN group_id; ALTER TABLE items DROP COLUMN link;",
                )
                .unwrap();
        }
        {
            let conn = Connection::open(&path).unwrap();
            let missing: i64 = conn
                .query_row(
                    "SELECT COUNT(*) FROM pragma_table_info('items') WHERE name IN ('group_id','link')",
                    [],
                    |r| r.get(0),
                )
                .unwrap();
            assert_eq!(missing, 0, "前置：旧档应缺两列");
        }

        let prz = PrzFile::open_read_only(&path).unwrap();
        let (loaded, _images, _vp) = prz.load_scene().unwrap();
        assert!(loaded.items.is_empty());
        drop(prz);

        let conn = Connection::open(&path).unwrap();
        let present: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM pragma_table_info('items') WHERE name IN ('group_id','link')",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(present, 2, "缺列旧档应回退普通 open 并就地补列");
        let _ = std::fs::remove_file(&path);
    }

    /// 只读打开不存在的文件应直接报错，不创建空文件（普通 open 语义不同）。
    #[test]
    fn open_read_only_missing_file_does_not_create() {
        let path = tmp_path("ro_missing.prz");
        assert!(PrzFile::open_read_only(&path).is_err());
        assert!(!path.exists(), "只读打开不存在的文件不应创建空文件");
    }

    /// 历史版本把线类当成端点吸附目标写进存档（多个连接器共用起点时，
    /// 端点会吸到相邻 elbow 的存储对角线上）。加载时必须自愈：清掉脏
    /// 绑定、重算 elbow 取向，合法绑定与存档格式保持不变。
    #[test]
    fn load_sanitizes_linear_endpoint_binding() {
        let path = tmp_path("linear_binding.prz");
        let mut scene = Scene::new();
        let rect = Item::new_shape(
            ShapeType::Rectangle,
            (100.0, 60.0),
            200.0,
            0.0,
            StrokeStyle::default(),
            None,
        );
        let rect_id = rect.id;
        let neighbour = Item::new_elbow(
            vec![(0.0, 0.0), (100.0, 100.0)],
            (100.0, 100.0),
            None,
            None,
            0.0,
            0.0,
            StrokeStyle::default(),
        );
        let neighbour_id = neighbour.id;
        let mut conn = Item::new_elbow(
            vec![(100.0, 30.0), (200.0, 30.0)],
            (100.0, 1.0),
            None,
            Some(ArrowHeadStyle::Arrow),
            0.0,
            0.0,
            StrokeStyle::default(),
        );
        conn.set_start_binding(Some(preferz_core::item::EndpointBinding {
            target: neighbour_id,
            anchor: Some((5.0, 180.0)),
        }));
        conn.set_end_binding(Some(preferz_core::item::EndpointBinding {
            target: rect_id,
            anchor: Some((0.0, 30.0)),
        }));
        if let ItemKind::Shape { elbow_axis, .. } = &mut conn.kind {
            *elbow_axis = Some(preferz_core::shape::ElbowAxis::VerticalFirst);
        }
        let conn_id = conn.id;
        scene.add_item(rect);
        scene.add_item(neighbour);
        scene.add_item(conn);
        {
            let mut prz = PrzFile::create(&path).unwrap();
            prz.save_scene(&scene, &HashMap::new(), ViewportMeta::default())
                .unwrap();
        }

        let prz = PrzFile::open(&path).unwrap();
        let (loaded, _, _) = prz.load_scene().unwrap();
        match &loaded.get_item(&conn_id).unwrap().kind {
            ItemKind::Shape {
                start_binding,
                end_binding,
                elbow_axis,
                ..
            } => {
                assert!(start_binding.is_none(), "指向线类的绑定应在加载时清掉");
                assert_eq!(end_binding.as_ref().unwrap().target, rect_id);
                assert_eq!(
                    *elbow_axis,
                    Some(preferz_core::shape::ElbowAxis::HorizontalFirst),
                    "取向应由剩余合法锚点重算"
                );
            }
            _ => panic!("expected Shape"),
        }
        let _ = std::fs::remove_file(&path);
    }

    /// 旧档（无 color_space 标记）里深色主题创作的颜色在加载时转回基色空间。
    #[test]
    fn legacy_dark_colors_migrate_to_base_on_load() {
        let path = tmp_path("legacy_colors.prz");
        let dark_red = preferz_core::color_space::apply_dark_mode_filter(
            preferz_core::color_space::color_from_hex("#e03131"),
        );
        let mut scene = Scene::new();
        scene.add_item(Item::new_text(
            "红".to_string(),
            0.0,
            0.0,
            24.0,
            [dark_red[0], dark_red[1], dark_red[2], 255],
        ));
        scene.add_item(Item::new_text(
            "旧默认墨".to_string(),
            0.0,
            50.0,
            24.0,
            [240, 240, 240, 255],
        ));
        {
            let mut prz = PrzFile::create(&path).unwrap();
            prz.save_scene(&scene, &HashMap::new(), ViewportMeta::default())
                .unwrap();
        }

        // 抹掉 color_space 标记，模拟 v0.6 及以前的文件。
        {
            let conn = rusqlite::Connection::open(&path).unwrap();
            conn.execute("DELETE FROM metadata WHERE key = 'color_space'", [])
                .unwrap();
        }

        let prz = PrzFile::open(&path).unwrap();
        let (loaded, _, _) = prz.load_scene().unwrap();
        let colors: Vec<[u8; 4]> = loaded
            .items
            .iter()
            .map(|it| match &it.kind {
                ItemKind::Text { color, .. } => *color,
                _ => panic!("expected Text"),
            })
            .collect();
        assert_eq!(colors[0], [0xe0, 0x31, 0x31, 255], "色板红应还原基色");
        assert_eq!(
            colors[1],
            preferz_core::color_space::DEFAULT_INK_RGBA,
            "旧深色默认墨应还原基色墨"
        );
        let _ = std::fs::remove_file(&path);
    }

    /// 新档保存后带 color_space=base，重载不再迁移（基色原样往返）。
    #[test]
    fn saved_files_mark_color_space_and_skip_migration() {
        let path = tmp_path("color_space_flag.prz");
        let mut scene = Scene::new();
        scene.add_item(Item::new_text(
            "红".to_string(),
            0.0,
            0.0,
            24.0,
            [0xe0, 0x31, 0x31, 255],
        ));
        {
            let mut prz = PrzFile::create(&path).unwrap();
            prz.save_scene(&scene, &HashMap::new(), ViewportMeta::default())
                .unwrap();
        }
        let conn = rusqlite::Connection::open(&path).unwrap();
        let flag: String = conn
            .query_row(
                "SELECT value FROM metadata WHERE key = 'color_space'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(flag, "base");
        drop(conn);

        let prz = PrzFile::open(&path).unwrap();
        let (loaded, _, _) = prz.load_scene().unwrap();
        match &loaded.items[0].kind {
            ItemKind::Text { color, .. } => assert_eq!(*color, [0xe0, 0x31, 0x31, 255]),
            _ => panic!("expected Text"),
        }
        let _ = std::fs::remove_file(&path);
    }

    /// P2 旧档迁移：带 `transform.scale` / flip 的旧 Text 读盘后烘焙进字号
    /// （`font_size × |scale.x|`）、scale 归一 (1,1)、flip 清零；同时再次保存
    /// 不再带缩放（往返稳定）。
    #[test]
    fn legacy_text_scale_migrates_into_font_size_on_load() {
        let path = tmp_path("legacy_text_scale.prz");
        let mut scene = Scene::new();
        let mut text = Item::new_text("legacy".to_string(), 12.0, 34.0, 24.0, [0, 0, 0, 255]);
        let tid = text.id;
        text.transform.scale = CanvasVector::new(2.5, 1.0);
        text.transform.flip_h = true;
        text.transform.rotation = 0.3;
        scene.add_item(text);
        {
            let mut prz = PrzFile::create(&path).unwrap();
            prz.save_scene(&scene, &HashMap::new(), ViewportMeta::default())
                .unwrap();
        }

        let prz = PrzFile::open(&path).unwrap();
        let (loaded, _, _) = prz.load_scene().unwrap();
        let it = loaded.get_item(&tid).expect("text item 保留");
        match &it.kind {
            ItemKind::Text { font_size, .. } => assert_eq_float(*font_size, 60.0),
            _ => panic!("expected Text"),
        }
        assert_eq!(it.transform.scale, CanvasVector::new(1.0, 1.0));
        assert!(!it.transform.flip_h, "flip 应被清掉");
        assert_eq_float(it.transform.rotation, 0.3);
        assert_eq!(it.transform.pos, CanvasVector::new(12.0, 34.0));
        let _ = std::fs::remove_file(&path);
    }
}
