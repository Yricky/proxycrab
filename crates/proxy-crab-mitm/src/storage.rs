use std::{
    fs,
    io::Read,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard},
    time::Duration,
};

use anyhow::{Result, anyhow};
use brotli::Decompressor;
use flate2::read::{GzDecoder, ZlibDecoder};
use rusqlite::{
    Connection, OptionalExtension, Row, params,
    types::{FromSql, FromSqlResult, Value, ValueRef},
};
use tokio::io::AsyncWriteExt;
use ts_rs::TS;

use crate::{
    asset::AssetStore,
    dsl::SqlFilter,
    model::{
        BodyPayload, BodySourceType, CaptureDetail, CaptureError, CaptureModifications,
        CaptureOutcome, CaptureSummary, ErrorStage, HeaderValues, InterceptorExecution,
        InterceptorExecutionOrigin, InterceptorKind, InterceptorRun, InterceptorScriptContent,
        InterceptorSnapshot, Modification, RequestData, RequestTags, ResponseData,
    },
    workspace::{SESSIONS_DIRECTORY, now_millis},
};

pub(crate) const BODY_DETAIL_LIMIT: u64 = 64 * 1024;
const TOUCH_CAPTURE_SQL: &str =
    "UPDATE captures SET updated_at=MAX(updated_at + 1, ?2) WHERE id=?1";

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum BodySide {
    Request,
    Response,
}

#[derive(Debug, Clone)]
pub enum BodySourceData {
    File(PathBuf),
    Bytes(Vec<u8>),
    /// Read-time output only; the immutable file lives as long as its consumers.
    TemporaryFile(Arc<tempfile::TempPath>),
}

impl BodySourceData {
    pub fn read_all(self) -> std::io::Result<Vec<u8>> {
        match self {
            Self::File(path) => fs::read(path),
            Self::Bytes(bytes) => Ok(bytes),
            Self::TemporaryFile(path) => fs::read(path.as_ref()),
        }
    }
}

#[derive(Debug, Clone)]
pub struct BodySource {
    pub data: BodySourceData,
    pub path: Option<String>,
    pub stored_size: u64,
    pub content_type: Option<String>,
    pub content_encodings: Vec<String>,
}

pub(crate) struct CaptureBodyWriter {
    store: CaptureStore,
    id: u64,
    writer: Option<tokio::fs::File>,
    path: PathBuf,
}

impl CaptureBodyWriter {
    pub(crate) fn path(&self) -> &Path {
        &self.path
    }

    pub(crate) fn has_file(&self) -> bool {
        self.writer.is_some()
    }

    pub(crate) async fn write_all(&mut self, bytes: &[u8]) -> Result<()> {
        if bytes.is_empty() {
            return Ok(());
        }
        if self.writer.is_none() {
            self.writer = Some(tokio::fs::File::create(&self.path).await?);
        }
        let writer = self.writer.as_mut().expect("body file was created");
        writer.write_all(bytes).await?;
        // macOS 上 tokio File 的 write_all 解析后，写入对其它线程的 stat() 未必可见
        // （inode 大小滞后，实测 ~99% 概率读到 0）。flush 会等待在途写任务完成，
        // 保证 write_all 返回后 body_source 能立即读到已写入的部分（无 fsync，Idle 时为无操作）。
        writer.flush().await?;
        Ok(())
    }

    pub(crate) async fn finish(mut self) -> Result<()> {
        if let Some(writer) = &mut self.writer {
            writer.flush().await?;
        }
        self.store.touch(self.id)
    }
}

#[derive(Clone)]
pub struct CaptureStore {
    session_id: u64,
    connection: Arc<Mutex<Connection>>,
    websocket_index: Arc<Mutex<crate::websocket::RecordIndex>>,
    session_directory: PathBuf,
    workspace_root: PathBuf,
}

impl FromSql for CaptureOutcome {
    fn column_result(value: ValueRef<'_>) -> FromSqlResult<Self> {
        Ok(match value.as_str()? {
            "success" => Self::Success,
            "failed" => Self::Failed,
            "tunneled" => Self::Tunneled,
            _ => Self::InProgress,
        })
    }
}

impl CaptureStore {
    pub fn open(session_id: u64, workspace_root: &Path) -> Result<Self> {
        let session_directory = workspace_root
            .join(SESSIONS_DIRECTORY)
            .join(session_id.to_string());
        fs::create_dir_all(session_directory.join("blob"))?;
        let connection = Connection::open(session_directory.join("captures.db"))?;
        connection.busy_timeout(Duration::from_secs(5))?;
        connection.execute_batch(
            "PRAGMA foreign_keys = ON;
             PRAGMA synchronous = NORMAL;
             PRAGMA mmap_size = 134217728;",
        )?;
        let store = Self {
            session_id,
            connection: Arc::new(Mutex::new(connection)),
            websocket_index: Arc::new(Mutex::new(Default::default())),
            session_directory,
            workspace_root: workspace_root.to_path_buf(),
        };
        store.initialize()?;
        Ok(store)
    }

    pub(crate) fn websocket_body_path(&self, id: u64, side: BodySide) -> PathBuf {
        self.body_path(id, side)
    }

    pub(crate) fn link_websocket(
        &self,
        id: u64,
        handshake: u64,
        extensions: &str,
        subprotocol: Option<&str>,
    ) -> Result<()> {
        self.connection()?.execute("INSERT INTO websocket_captures (capture_id,handshake_id,extensions,subprotocol,opened_at) VALUES (?1,?2,?3,?4,?5)", params![id as i64,handshake as i64,extensions,subprotocol,now_millis() as i64])?;
        Ok(())
    }
    pub(crate) fn close_websocket(&self, id: u64) -> Result<()> {
        self.connection()?.execute(
            "UPDATE websocket_captures SET closed_at=?2 WHERE capture_id=?1",
            params![id as i64, now_millis() as i64],
        )?;
        self.connection()?.execute("UPDATE captures SET outcome=CASE WHEN error_kind IS NULL THEN 'success' ELSE 'failed' END, stage='completed', updated_at=MAX(updated_at+1,?2) WHERE id=?1",params![id as i64,now_millis() as i64])?;
        Ok(())
    }
    pub(crate) fn websocket_close_frame(
        &self,
        id: u64,
        code: Option<u16>,
        reason: &str,
    ) -> Result<()> {
        self.connection()?.execute("UPDATE websocket_captures SET close_code=COALESCE(close_code,?2),close_reason=COALESCE(close_reason,?3) WHERE capture_id=?1",params![id as i64,code,reason])?;
        Ok(())
    }
    pub(crate) fn set_websocket_interceptors(
        &self,
        id: u64,
        interceptors: &[crate::websocket::WsInterceptor],
    ) -> Result<()> {
        let mut connection = self.connection()?;
        let tx = connection.transaction()?;
        for (position, interceptor) in interceptors.iter().enumerate() {
            tx.execute("INSERT INTO websocket_interceptors(capture_id,position,execution_id) VALUES (?1,?2,?3)", params![id as i64,position as i64,interceptor.execution_id as i64])?;
        }
        tx.commit()?;
        Ok(())
    }
    pub fn websocket_info(&self, id: u64) -> Result<Option<crate::websocket::WebSocketInfo>> {
        let connection = self.connection()?;
        let mut info = connection.query_row("SELECT capture_id,handshake_id,extensions,subprotocol,opened_at,closed_at,close_code,close_reason FROM websocket_captures WHERE capture_id=?1 OR handshake_id=?1",params![id as i64],|r|Ok(crate::websocket::WebSocketInfo {
            websocket_log_id:r.get::<_,i64>(0)? as u64,handshake_log_id:r.get::<_,i64>(1)? as u64,extensions:r.get(2)?,subprotocol:r.get(3)?,opened_at:r.get::<_,i64>(4)? as u64,closed_at:r.get::<_,Option<i64>>(5)?.map(|v|v as u64),close_code:r.get(6)?,close_reason:r.get(7)?,interceptors:vec![]
        })).optional()?;
        if let Some(info) = &mut info {
            info.interceptors = connection.prepare("SELECT r.id,r.name FROM websocket_interceptors w JOIN capture_interceptor_runs r ON r.id=w.execution_id WHERE w.capture_id=?1 ORDER BY w.position")?
                .query_map(params![info.websocket_log_id as i64], |r| Ok(crate::websocket::WsInterceptor {execution_id:r.get::<_,i64>(0)? as u64,name:r.get(1)?}))?
                .collect::<std::result::Result<_,_>>()?;
        }
        Ok(info)
    }
    pub fn websocket_messages(
        &self,
        id: u64,
        side: BodySide,
        after_id: u32,
        limit: usize,
    ) -> Result<Option<crate::websocket::WebSocketPage>> {
        if !self
            .websocket_info(id)?
            .is_some_and(|i| i.websocket_log_id == id)
        {
            return Ok(None);
        }
        Ok(Some(
            self.websocket_index
                .lock()
                .map_err(|_| anyhow!("WebSocket index lock poisoned"))?
                .read(&self.body_path(id, side), after_id, limit, None)?
                .0,
        ))
    }
    pub fn websocket_message_body(
        &self,
        id: u64,
        side: BodySide,
        message_id: u32,
    ) -> Result<Option<Vec<u8>>> {
        if !self
            .websocket_info(id)?
            .is_some_and(|i| i.websocket_log_id == id)
        {
            return Ok(None);
        }
        Ok(self
            .websocket_index
            .lock()
            .map_err(|_| anyhow!("WebSocket index lock poisoned"))?
            .read(&self.body_path(id, side), 0, 1, Some(message_id))?
            .1)
    }

    pub(crate) fn session_id(&self) -> u64 {
        self.session_id
    }

    pub fn begin(&self, source: &str, request: &RequestData, stage: &str) -> Result<u64> {
        let now = now_millis();
        let connection = self.connection()?;
        connection
            .prepare_cached(
                "INSERT INTO captures (
                source, method, uri, req_version, req_headers, req_tags,
                outcome, stage, created_at, updated_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, 'in_progress', ?7, ?8, ?8)",
            )?
            .execute(params![
                source,
                request.method,
                request.uri,
                request.version,
                serde_json::to_string(&request.headers)?,
                serde_json::to_string(&request.tags)?,
                stage,
                now as i64,
            ])?;
        Ok(connection.last_insert_rowid() as u64)
    }

    pub fn contains(&self, id: u64) -> Result<bool> {
        Ok(self
            .connection()?
            .prepare_cached("SELECT EXISTS(SELECT 1 FROM captures WHERE id=?1)")?
            .query_row(params![id as i64], |row| row.get(0))?)
    }

    pub fn update_request(
        &self,
        id: u64,
        request: &RequestData,
        final_body: &BodySourceType,
    ) -> Result<()> {
        self.execute_cached(
            "UPDATE captures SET
                method=?2, uri=?3, req_version=?4, req_headers=?5, req_tags=?6,
                req_modifications=?7,
                stage='request', updated_at=MAX(updated_at + 1, ?8)
             WHERE id=?1",
            params![
                id as i64,
                request.method,
                request.uri,
                request.version,
                serde_json::to_string(&request.headers)?,
                serde_json::to_string(&request.tags)?,
                serde_json::to_string(&CaptureModifications {
                    final_body: final_body.clone(),
                })?,
                now_millis() as i64,
            ],
        )
    }

    pub fn update_tags(&self, id: u64, tags: &RequestTags) -> Result<()> {
        self.execute_cached(
            "UPDATE captures SET req_tags=?2, updated_at=MAX(updated_at + 1, ?3) WHERE id=?1",
            params![id as i64, serde_json::to_string(tags)?, now_millis() as i64,],
        )
    }

    pub fn update_response(
        &self,
        id: u64,
        response: &ResponseData,
        final_body: &BodySourceType,
    ) -> Result<()> {
        self.execute_cached(
            "UPDATE captures SET
                resp_status=?2, resp_version=?3, resp_headers=?4,
                resp_modifications=?5,
                stage='response', updated_at=MAX(updated_at + 1, ?6)
             WHERE id=?1",
            params![
                id as i64,
                response.status,
                response.version,
                serde_json::to_string(&response.headers)?,
                serde_json::to_string(&CaptureModifications {
                    final_body: final_body.clone(),
                })?,
                now_millis() as i64,
            ],
        )
    }

    pub fn complete(
        &self,
        id: u64,
        response: &ResponseData,
        final_body: &BodySourceType,
    ) -> Result<()> {
        self.execute_cached(
            "UPDATE captures SET
                resp_status=?2, resp_version=?3, resp_headers=?4,
                resp_modifications=?5,
                outcome='success', stage='completed',
                updated_at=MAX(updated_at + 1, ?6)
             WHERE id=?1",
            params![
                id as i64,
                response.status,
                response.version,
                serde_json::to_string(&response.headers)?,
                serde_json::to_string(&CaptureModifications {
                    final_body: final_body.clone(),
                })?,
                now_millis() as i64,
            ],
        )
    }

    pub fn mitm_established(&self, id: u64) -> Result<()> {
        self.connection()?.execute(
            "UPDATE captures SET
                resp_status=200, resp_version='HTTP/1.1', resp_headers='{}',
                outcome='success', stage='tls_mitm',
                updated_at=MAX(updated_at + 1, ?2)
             WHERE id=?1",
            params![id as i64, now_millis() as i64],
        )?;
        Ok(())
    }

    pub fn fail(&self, id: u64, error: &CaptureError) -> Result<()> {
        self.connection()?.execute(
            "UPDATE captures SET outcome='failed', stage=?2, error_stage=?3,
                error_kind=?4, error_message=?5,
                updated_at=MAX(updated_at + 1, ?6) WHERE id=?1",
            params![
                id as i64,
                error_stage_name(error.stage),
                error_stage_name(error.stage),
                error.kind,
                error.message,
                now_millis() as i64,
            ],
        )?;
        Ok(())
    }

    pub fn note_error(&self, id: u64, error: &CaptureError) -> Result<()> {
        self.connection()?.execute(
            "UPDATE captures SET error_stage=?2, error_kind=?3,
                error_message=?4, updated_at=MAX(updated_at + 1, ?5) WHERE id=?1",
            params![
                id as i64,
                error_stage_name(error.stage),
                error.kind,
                error.message,
                now_millis() as i64,
            ],
        )?;
        Ok(())
    }

    pub fn tunneled(&self, id: u64) -> Result<()> {
        self.connection()?.execute(
            "UPDATE captures SET outcome='tunneled', stage='tunnel',
                updated_at=MAX(updated_at + 1, ?2) WHERE id=?1",
            params![id as i64, now_millis() as i64],
        )?;
        Ok(())
    }

    pub fn discard(&self, id: u64) -> Result<()> {
        self.connection()?
            .execute("DELETE FROM captures WHERE id=?1", params![id as i64])?;
        for side in [BodySide::Request, BodySide::Response] {
            let path = self.body_path(id, side);
            if let Err(error) = fs::remove_file(path)
                && error.kind() != std::io::ErrorKind::NotFound
            {
                return Err(error.into());
            }
        }
        Ok(())
    }

    pub fn save_body(&self, id: u64, side: BodySide, bytes: &[u8]) -> Result<()> {
        if bytes.is_empty() {
            return self.touch(id);
        }
        fs::write(self.body_path(id, side), bytes)?;
        self.touch(id)
    }

    pub(crate) async fn create_body_writer(
        &self,
        id: u64,
        side: BodySide,
    ) -> Result<CaptureBodyWriter> {
        let path = self.body_path(id, side);
        let writer = None;
        Ok(CaptureBodyWriter {
            store: self.clone(),
            id,
            writer,
            path,
        })
    }

    fn touch(&self, id: u64) -> Result<()> {
        self.execute_cached(TOUCH_CAPTURE_SQL, params![id as i64, now_millis() as i64])
    }

    pub fn interceptor_snapshot(
        &self,
        capture_id: u64,
        execution_id: u64,
    ) -> Result<Option<InterceptorSnapshot>> {
        let row = self
            .connection()?
            .query_row(
                "SELECT modifications
                 FROM capture_interceptor_runs WHERE id=?1 AND capture_id=?2",
                params![execution_id as i64, capture_id as i64],
                |row| row.get::<_, String>(0),
            )
            .optional()?;
        let Some(modifications) = row else {
            return Ok(None);
        };
        let modifications: Vec<Modification> = serde_json::from_str(&modifications)?;
        Ok(modifications
            .into_iter()
            .find_map(|modification| match modification {
                Modification::Snapshot { request, response } => {
                    Some(InterceptorSnapshot { request, response })
                }
                _ => None,
            }))
    }

    pub fn interceptor_script_content(
        &self,
        capture_id: u64,
        execution_id: u64,
    ) -> Result<Option<InterceptorScriptContent>> {
        Ok(self
            .connection()?
            .query_row(
                "SELECT runs.script_hash, contents.content
                 FROM capture_interceptor_runs AS runs
                 JOIN interceptor_script_contents AS contents
                   ON contents.hash = runs.script_hash
                 WHERE runs.id=?1 AND runs.capture_id=?2",
                params![execution_id as i64, capture_id as i64],
                |row| {
                    Ok(InterceptorScriptContent {
                        hash: row.get(0)?,
                        content: row.get(1)?,
                    })
                },
            )
            .optional()?)
    }

    pub fn interceptor_snapshot_body_source(
        &self,
        capture_id: u64,
        execution_id: u64,
        side: BodySide,
    ) -> Result<Option<BodySource>> {
        let Some(snapshot) = self.interceptor_snapshot(capture_id, execution_id)? else {
            return Ok(None);
        };
        let (headers, body) = match side {
            BodySide::Request => {
                let Some(snapshot) = snapshot.request else {
                    return Ok(None);
                };
                (snapshot.headers, snapshot.body)
            }
            BodySide::Response => {
                let Some(snapshot) = snapshot.response else {
                    return Ok(None);
                };
                (snapshot.headers, snapshot.body)
            }
        };
        self.body_source_for(capture_id, side, &headers, &body)
            .map(Some)
    }

    pub fn body_source(&self, id: u64, side: BodySide) -> Result<Option<BodySource>> {
        if self
            .get_many(&[id])?
            .first()
            .is_some_and(|c| c.request.version == "WebSocket/13")
        {
            return Ok(None);
        }
        let row = self
            .connection()?
            .prepare_cached(
                "SELECT req_headers, resp_status, resp_headers,
                        req_modifications, resp_modifications
                 FROM captures WHERE id=?1",
            )?
            .query_row(params![id as i64], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, Option<u16>>(1)?,
                    row.get::<_, Option<String>>(2)?,
                    row.get::<_, String>(3)?,
                    row.get::<_, String>(4)?,
                ))
            })
            .optional()?;
        let Some((
            request_headers,
            response_status,
            response_headers,
            request_state,
            response_state,
        )) = row
        else {
            return Ok(None);
        };
        let (headers, state) = match side {
            BodySide::Request => (
                serde_json::from_str::<HeaderValues>(&request_headers)?,
                request_state,
            ),
            BodySide::Response => {
                if response_status.is_none() {
                    return Ok(None);
                }
                (
                    serde_json::from_str::<HeaderValues>(
                        response_headers.as_deref().unwrap_or("{}"),
                    )?,
                    response_state,
                )
            }
        };
        let modifications: CaptureModifications = serde_json::from_str(&state)?;
        self.body_source_for(id, side, &headers, &modifications.final_body)
            .map(Some)
    }

    fn body_source_for(
        &self,
        id: u64,
        side: BodySide,
        headers: &HeaderValues,
        source: &BodySourceType,
    ) -> Result<BodySource> {
        let (data, path, stored_size) = match source {
            BodySourceType::Original => {
                let path = self.body_path(id, side);
                match fs::metadata(&path) {
                    Ok(metadata) => (
                        BodySourceData::File(path.clone()),
                        Some(path.to_string_lossy().into_owned()),
                        metadata.len(),
                    ),
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                        (BodySourceData::Bytes(Vec::new()), None, 0)
                    }
                    Err(error) => return Err(error.into()),
                }
            }
            BodySourceType::String { content } => (
                BodySourceData::Bytes(content.as_bytes().to_vec()),
                None,
                content.len() as u64,
            ),
            BodySourceType::Asset { asset_id } => {
                let asset = AssetStore::open(&self.workspace_root)?
                    .get(asset_id)?
                    .ok_or_else(|| anyhow!("capture body asset {asset_id} not found"))?;
                (
                    BodySourceData::File(asset.path().to_path_buf()),
                    Some(asset.path().to_string_lossy().into_owned()),
                    asset.metadata.size,
                )
            }
        };
        Ok(BodySource {
            data,
            path,
            stored_size,
            content_type: first_header(headers, "content-type").map(str::to_owned),
            content_encodings: content_encodings(headers),
        })
    }

    pub fn begin_interceptor_run(&self, id: u64, run: &InterceptorRun) -> Result<u64> {
        let mut connection = self.connection()?;
        let transaction = connection.transaction()?;
        transaction.execute(
            "INSERT INTO interceptor_script_contents (hash, content)
             VALUES (?1, ?2)
             ON CONFLICT(hash) DO NOTHING",
            params![run.script_hash, run.content],
        )?;
        let stored: String = transaction.query_row(
            "SELECT content FROM interceptor_script_contents WHERE hash=?1",
            params![run.script_hash],
            |row| row.get(0),
        )?;
        if stored != run.content {
            return Err(anyhow!("interceptor script hash collision"));
        }
        transaction.execute(
            "INSERT INTO capture_interceptor_runs (
                capture_id, phase, position, origin, name, script_hash,
                modifications, error, completed, created_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![
                id as i64,
                interceptor_phase_name(run.phase),
                run.position as i64,
                interceptor_origin_name(run.origin),
                run.name,
                run.script_hash,
                serde_json::to_string(&run.modifications)?,
                run.error,
                run.completed,
                now_millis() as i64,
            ],
        )?;
        let execution_id = transaction.last_insert_rowid() as u64;
        transaction
            .prepare_cached(TOUCH_CAPTURE_SQL)?
            .execute(params![id as i64, now_millis() as i64])?;
        transaction.commit()?;
        Ok(execution_id)
    }

    pub fn update_interceptor_run(
        &self,
        execution_id: u64,
        modifications: &[Modification],
        error: Option<&str>,
        completed: bool,
    ) -> Result<()> {
        let connection = self.connection()?;
        let capture_id = connection.query_row(
            "SELECT capture_id FROM capture_interceptor_runs WHERE id=?1",
            params![execution_id as i64],
            |row| row.get::<_, i64>(0),
        )?;
        connection.execute(
            "UPDATE capture_interceptor_runs
             SET modifications=?2, error=?3, completed=?4 WHERE id=?1",
            params![
                execution_id as i64,
                serde_json::to_string(modifications)?,
                error,
                completed,
            ],
        )?;
        connection
            .prepare_cached(TOUCH_CAPTURE_SQL)?
            .execute(params![capture_id, now_millis() as i64])?;
        Ok(())
    }

    pub fn list_range(
        &self,
        limit: usize,
        min_id: Option<u64>,
        max_id: Option<u64>,
        ascending: bool,
    ) -> Result<Vec<CaptureSummary>> {
        self.list_filtered_range(limit, min_id, max_id, ascending, None)
    }

    pub fn list_filtered_range(
        &self,
        limit: usize,
        min_id: Option<u64>,
        max_id: Option<u64>,
        ascending: bool,
        filter: Option<&SqlFilter>,
    ) -> Result<Vec<CaptureSummary>> {
        self.query_range(
            "id, source, method, uri, req_version, req_headers,
             resp_status, resp_version, resp_headers, outcome, stage,
             error_stage, error_kind, error_message, created_at, updated_at, req_tags",
            limit,
            (min_id, max_id),
            ascending,
            filter,
            |row| self.summary_from_row(row),
        )
    }

    pub(crate) fn list_id_outcomes_range(
        &self,
        limit: usize,
        min_id: Option<u64>,
        max_id: Option<u64>,
        ascending: bool,
    ) -> Result<Vec<(u64, CaptureOutcome)>> {
        self.list_filtered_id_outcomes_range(limit, min_id, max_id, ascending, None)
    }

    pub(crate) fn list_filtered_id_outcomes_range(
        &self,
        limit: usize,
        min_id: Option<u64>,
        max_id: Option<u64>,
        ascending: bool,
        filter: Option<&SqlFilter>,
    ) -> Result<Vec<(u64, CaptureOutcome)>> {
        self.query_range(
            "id, outcome",
            limit,
            (min_id, max_id),
            ascending,
            filter,
            |row| Ok((row.get::<_, i64>(0)? as u64, row.get(1)?)),
        )
    }

    fn query_range<T>(
        &self,
        columns: &str,
        limit: usize,
        (min_id, max_id): (Option<u64>, Option<u64>),
        ascending: bool,
        filter: Option<&SqlFilter>,
        read_row: impl FnMut(&Row<'_>) -> rusqlite::Result<T>,
    ) -> Result<Vec<T>> {
        let bounds = match (min_id, max_id) {
            (Some(_), Some(_)) => "WHERE id > ?1 AND id < ?2",
            (Some(_), None) => "WHERE id > ?1",
            (None, Some(_)) => "WHERE id < ?2",
            (None, None) => "",
        };
        let mut bounds = bounds.to_owned();
        let mut parameters = vec![
            min_id.map_or(Value::Null, |id| Value::Integer(id as i64)),
            max_id.map_or(Value::Null, |id| Value::Integer(id as i64)),
            Value::Integer(limit as i64),
        ];
        if let Some(filter) = filter {
            bounds.push_str(if bounds.is_empty() { "WHERE " } else { " AND " });
            bounds.push('(');
            bounds.push_str(filter.clause());
            bounds.push(')');
            parameters.extend_from_slice(filter.parameters());
        }
        let order = if ascending { "ASC" } else { "DESC" };
        // LIMIT uses slot 3 in every query so the cursor bindings stay the same.
        let sql = format!("SELECT {columns} FROM captures {bounds} ORDER BY id {order} LIMIT ?3");
        let connection = self.connection()?;
        let mut statement = connection.prepare_cached(&sql)?;
        let rows = statement.query_map(rusqlite::params_from_iter(parameters), read_row)?;
        rows.collect::<rusqlite::Result<Vec<_>>>()
            .map_err(Into::into)
    }

    pub fn get_many(&self, ids: &[u64]) -> Result<Vec<CaptureSummary>> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let placeholders = std::iter::repeat_n("?", ids.len())
            .collect::<Vec<_>>()
            .join(",");
        let sql = format!(
            "SELECT id, source, method, uri, req_version, req_headers,
                    resp_status, resp_version, resp_headers, outcome, stage,
                    error_stage, error_kind, error_message, created_at, updated_at, req_tags
             FROM captures WHERE id IN ({placeholders})"
        );
        let connection = self.connection()?;
        let mut statement = connection.prepare(&sql)?;
        let values = ids.iter().map(|id| *id as i64).collect::<Vec<_>>();
        let rows = statement.query_map(rusqlite::params_from_iter(values), |row| {
            self.summary_from_row(row)
        })?;
        rows.collect::<rusqlite::Result<Vec<_>>>()
            .map_err(Into::into)
    }

    pub fn get(&self, id: u64) -> Result<Option<CaptureDetail>> {
        let summary = {
            let connection = self.connection()?;
            let mut statement = connection.prepare_cached(
                "SELECT id, source, method, uri, req_version, req_headers,
                        resp_status, resp_version, resp_headers, outcome, stage,
                        error_stage, error_kind, error_message, created_at, updated_at, req_tags
                 FROM captures WHERE id=?1",
            )?;
            statement
                .query_row(params![id as i64], |row| self.summary_from_row(row))
                .optional()?
        };
        let Some(summary) = summary else {
            return Ok(None);
        };
        let request_body = self
            .read_body_source(
                self.body_source(id, BodySide::Request).ok().flatten(),
                &summary.request.headers,
            )
            .unwrap_or(BodyPayload::Empty);
        let response_headers = summary
            .response
            .as_ref()
            .map(|response| &response.headers)
            .cloned()
            .unwrap_or_default();
        let response_body = self
            .read_body_source(
                self.body_source(id, BodySide::Response).ok().flatten(),
                &response_headers,
            )
            .unwrap_or(BodyPayload::Empty);
        Ok(Some(CaptureDetail {
            summary,
            request_body,
            response_body,
            request_interceptors: self
                .interceptor_executions(id, InterceptorKind::Request)
                .unwrap_or_default(),
            response_interceptors: self
                .interceptor_executions(id, InterceptorKind::Response)
                .unwrap_or_default(),
        }))
    }

    pub fn mark_in_progress_range_as_shutdown(&self, min_id: u64, max_id: u64) -> Result<usize> {
        let connection = self.connection()?;
        connection.execute("UPDATE websocket_captures SET closed_at=COALESCE(closed_at,?1) WHERE capture_id>=?2 AND capture_id<=?3",params![now_millis() as i64,min_id as i64,max_id as i64])?;
        Ok(connection.execute(
            "UPDATE captures SET outcome='failed', stage='connect',
                error_stage='connect', error_kind='proxy_shutdown',
                error_message='proxy stopped before the request completed',
                updated_at=MAX(updated_at + 1, ?1)
             WHERE id>=?2 AND id<=?3 AND outcome='in_progress'",
            params![now_millis() as i64, min_id as i64, max_id as i64],
        )?)
    }

    fn initialize(&self) -> Result<()> {
        let connection = self.connection()?;
        connection.execute_batch(
            "PRAGMA journal_mode = WAL;
            CREATE TABLE IF NOT EXISTS captures (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                source TEXT NOT NULL,
                method TEXT NOT NULL,
                uri TEXT NOT NULL,
                req_version TEXT NOT NULL,
                req_headers TEXT NOT NULL,
                resp_status INTEGER,
                resp_version TEXT,
                resp_headers TEXT,
                outcome TEXT NOT NULL,
                stage TEXT NOT NULL,
                error_stage TEXT,
                error_kind TEXT,
                error_message TEXT,
                created_at INTEGER NOT NULL,
                updated_at INTEGER NOT NULL,
                req_tags TEXT NOT NULL DEFAULT '{}',
                req_modifications TEXT NOT NULL DEFAULT '{\"final_body\":{\"type\":\"original\"}}',
                resp_modifications TEXT NOT NULL DEFAULT '{\"final_body\":{\"type\":\"original\"}}'
            );
            CREATE TABLE IF NOT EXISTS websocket_captures (
                capture_id INTEGER PRIMARY KEY REFERENCES captures(id) ON DELETE CASCADE,
                handshake_id INTEGER NOT NULL REFERENCES captures(id) ON DELETE CASCADE,
                extensions TEXT NOT NULL, subprotocol TEXT, opened_at INTEGER NOT NULL,
                closed_at INTEGER, close_code INTEGER, close_reason TEXT
            );
            CREATE TABLE IF NOT EXISTS websocket_interceptors (
                capture_id INTEGER NOT NULL REFERENCES captures(id) ON DELETE CASCADE,
                position INTEGER NOT NULL,
                execution_id INTEGER NOT NULL REFERENCES capture_interceptor_runs(id) ON DELETE CASCADE,
                PRIMARY KEY(capture_id,position)
            );
            CREATE INDEX IF NOT EXISTS captures_created_at ON captures(created_at);
            CREATE TABLE IF NOT EXISTS interceptor_script_contents (
                hash TEXT PRIMARY KEY,
                content TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS capture_interceptor_runs (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                capture_id INTEGER NOT NULL,
                phase TEXT NOT NULL CHECK (phase IN ('request', 'response')),
                position INTEGER NOT NULL,
                origin TEXT NOT NULL CHECK (origin IN ('saved', 'temporary')),
                name TEXT NOT NULL,
                script_hash TEXT NOT NULL,
                modifications TEXT NOT NULL DEFAULT '[]',
                error TEXT,
                completed INTEGER NOT NULL DEFAULT 1,
                created_at INTEGER NOT NULL,
                FOREIGN KEY (capture_id) REFERENCES captures(id) ON DELETE CASCADE,
                FOREIGN KEY (script_hash) REFERENCES interceptor_script_contents(hash)
            );",
        )?;
        connection.execute(
            "CREATE INDEX IF NOT EXISTS capture_interceptor_runs_capture
             ON capture_interceptor_runs(capture_id, phase, id)",
            [],
        )?;
        Ok(())
    }

    fn execute_cached(&self, sql: &'static str, params: impl rusqlite::Params) -> Result<()> {
        self.connection()?.prepare_cached(sql)?.execute(params)?;
        Ok(())
    }

    fn connection(&self) -> Result<MutexGuard<'_, Connection>> {
        self.connection
            .lock()
            .map_err(|_| anyhow!("capture database connection lock poisoned"))
    }

    fn interceptor_executions(
        &self,
        id: u64,
        phase: InterceptorKind,
    ) -> Result<Vec<InterceptorExecution>> {
        let connection = self.connection()?;
        let mut statement = connection.prepare_cached(
            "SELECT runs.id, runs.origin, runs.completed, runs.position, runs.name,
                    runs.script_hash, runs.modifications, runs.error, contents.content
             FROM capture_interceptor_runs AS runs
             LEFT JOIN interceptor_script_contents AS contents ON contents.hash=runs.script_hash
             WHERE runs.capture_id=?1 AND runs.phase=?2
             ORDER BY runs.id ASC",
        )?;
        let executions =
            statement.query_map(params![id as i64, interceptor_phase_name(phase)], |row| {
                let modifications: String = row.get(6)?;
                let mut modifications: Vec<Modification> =
                    serde_json::from_str(&modifications).unwrap_or_default();
                let has_snapshot = modifications
                    .iter()
                    .any(|modification| matches!(modification, Modification::Snapshot { .. }));
                modifications
                    .retain(|modification| !matches!(modification, Modification::Snapshot { .. }));
                Ok(InterceptorExecution {
                    execution_id: row.get::<_, i64>(0)? as u64,
                    origin: parse_interceptor_origin(&row.get::<_, String>(1)?),
                    completed: row.get(2)?,
                    phase,
                    position: row.get::<_, i64>(3)? as usize,
                    name: row.get(4)?,
                    display_name: row
                        .get::<_, Option<String>>(8)?
                        .as_deref()
                        .and_then(crate::model::script_display_name)
                        .map(str::to_owned),
                    script_hash: row.get(5)?,
                    has_snapshot,
                    modifications,
                    error: row.get(7)?,
                })
            })?;
        executions
            .collect::<rusqlite::Result<Vec<_>>>()
            .map_err(Into::into)
    }

    #[cfg(test)]
    fn interceptor_source_count(&self) -> Result<usize> {
        Ok(self.connection()?.query_row(
            "SELECT COUNT(*) FROM interceptor_script_contents",
            [],
            |row| row.get::<_, i64>(0),
        )? as usize)
    }

    fn summary_from_row(&self, row: &Row<'_>) -> rusqlite::Result<CaptureSummary> {
        let request_headers: String = row.get(5)?;
        let response_status: Option<u16> = row.get(6)?;
        let response_version: Option<String> = row.get(7)?;
        let response_headers: Option<String> = row.get(8)?;
        let error_stage: Option<String> = row.get(11)?;
        let error_kind: Option<String> = row.get(12)?;
        let error_message: Option<String> = row.get(13)?;
        let request_tags: String = row.get(16)?;

        Ok(CaptureSummary {
            id: row.get::<_, i64>(0)? as u64,
            session_id: self.session_id,
            source: row.get(1)?,
            request: RequestData {
                method: row.get(2)?,
                uri: row.get(3)?,
                version: row.get(4)?,
                headers: serde_json::from_str(&request_headers).unwrap_or_default(),
                tags: serde_json::from_str(&request_tags).unwrap_or_default(),
            },
            response: response_status.map(|status| ResponseData {
                status,
                version: response_version.unwrap_or_default(),
                headers: response_headers
                    .and_then(|headers| serde_json::from_str(&headers).ok())
                    .unwrap_or_default(),
            }),
            outcome: row.get(9)?,
            stage: row.get(10)?,
            error: match (error_stage, error_kind, error_message) {
                (Some(stage), Some(kind), Some(message)) => Some(CaptureError {
                    stage: parse_error_stage(&stage),
                    kind,
                    message,
                }),
                _ => None,
            },
            created_at: row.get::<_, i64>(14)? as u64,
            updated_at: row.get::<_, i64>(15)? as u64,
        })
    }

    fn body_path(&self, id: u64, side: BodySide) -> PathBuf {
        let side = match side {
            BodySide::Request => "request",
            BodySide::Response => "response",
        };
        self.session_directory
            .join("blob")
            .join(format!("{id}-{side}.body"))
    }

    fn read_body_source(
        &self,
        source: Option<BodySource>,
        headers: &HeaderValues,
    ) -> Result<BodyPayload> {
        let Some(source) = source else {
            return Ok(BodyPayload::Empty);
        };
        if source.stored_size > BODY_DETAIL_LIMIT {
            return Ok(BodyPayload::Large {
                size: source.stored_size,
            });
        }
        let mut bytes = source.data.read_all()?;
        if !source.content_encodings.is_empty() {
            bytes = match decode_body(
                &bytes,
                &source.content_encodings.join(","),
                BODY_DETAIL_LIMIT,
            ) {
                Ok(bytes) => bytes,
                Err(DecodeBodyError::TooLarge) => {
                    return Ok(BodyPayload::Large {
                        size: source.stored_size,
                    });
                }
                Err(DecodeBodyError::Failed) => {
                    return Ok(BodyPayload::Binary {
                        size: source.stored_size,
                    });
                }
            };
        }
        Ok(body_payload(&bytes, headers, source.stored_size))
    }
}

/// Bounded detail rendering for a read-time transformed body source.
pub fn read_body_payload(source: BodySource) -> Result<BodyPayload> {
    if source.stored_size == 0 {
        return Ok(BodyPayload::Empty);
    }
    if source.stored_size > BODY_DETAIL_LIMIT {
        return Ok(BodyPayload::Large {
            size: source.stored_size,
        });
    }
    let bytes = source.data.read_all()?;
    let bytes = if source.content_encodings.is_empty() {
        bytes
    } else {
        match decode_body(
            &bytes,
            &source.content_encodings.join(","),
            BODY_DETAIL_LIMIT,
        ) {
            Ok(bytes) => bytes,
            Err(DecodeBodyError::TooLarge) => {
                return Ok(BodyPayload::Large {
                    size: source.stored_size,
                });
            }
            Err(DecodeBodyError::Failed) => {
                return Ok(BodyPayload::Binary {
                    size: source.stored_size,
                });
            }
        }
    };
    let mut headers = HeaderValues::new();
    if let Some(content_type) = source.content_type {
        headers.insert("content-type".into(), vec![content_type]);
    }
    Ok(body_payload(&bytes, &headers, source.stored_size))
}

pub(crate) fn body_payload(bytes: &[u8], headers: &HeaderValues, stored_size: u64) -> BodyPayload {
    if bytes.len() as u64 > BODY_DETAIL_LIMIT {
        return BodyPayload::Large { size: stored_size };
    }
    if bytes.is_empty() {
        return BodyPayload::Empty;
    }
    let content_type = first_header(headers, "content-type").unwrap_or_default();
    if content_type.contains("json")
        && let Ok(content) = serde_json::from_slice(bytes)
    {
        return BodyPayload::Json {
            content,
            size: stored_size,
        };
    }
    if is_textual(content_type)
        && let Ok(content) = String::from_utf8(bytes.to_vec())
    {
        return BodyPayload::Text {
            content,
            size: stored_size,
        };
    }
    BodyPayload::Binary { size: stored_size }
}

fn first_header<'a>(headers: &'a HeaderValues, name: &str) -> Option<&'a str> {
    headers
        .iter()
        .find(|(key, _)| key.eq_ignore_ascii_case(name))
        .and_then(|(_, values)| values.first())
        .map(String::as_str)
}

fn is_textual(content_type: &str) -> bool {
    content_type.starts_with("text/")
        || ["json", "xml", "javascript", "x-www-form-urlencoded"]
            .iter()
            .any(|kind| content_type.contains(kind))
}

fn content_encodings(headers: &HeaderValues) -> Vec<String> {
    headers
        .iter()
        .filter(|(key, _)| key.eq_ignore_ascii_case("content-encoding"))
        .flat_map(|(_, values)| values)
        .flat_map(|value| value.split(','))
        .map(|value| value.trim().to_ascii_lowercase())
        .filter(|value| !value.is_empty() && value != "identity")
        .collect()
}

#[derive(Debug)]
enum DecodeBodyError {
    TooLarge,
    Failed,
}

fn decode_body(
    bytes: &[u8],
    encoding: &str,
    limit: u64,
) -> std::result::Result<Vec<u8>, DecodeBodyError> {
    let mut current = bytes.to_vec();
    let encodings = encoding
        .split(',')
        .map(|value| value.trim().to_ascii_lowercase())
        .filter(|value| !value.is_empty() && value != "identity")
        .collect::<Vec<_>>();
    for encoding in encodings.iter().rev() {
        let mut decoded = Vec::new();
        let result = match encoding.as_str() {
            "gzip" => GzDecoder::new(current.as_slice())
                .take(limit + 1)
                .read_to_end(&mut decoded)
                .map_err(anyhow::Error::from),
            "br" => Decompressor::new(current.as_slice(), 4096)
                .take(limit + 1)
                .read_to_end(&mut decoded)
                .map_err(anyhow::Error::from),
            "deflate" => ZlibDecoder::new(current.as_slice())
                .take(limit + 1)
                .read_to_end(&mut decoded)
                .map_err(anyhow::Error::from),
            "zstd" => zstd::stream::read::Decoder::new(current.as_slice())
                .map_err(anyhow::Error::from)
                .and_then(|reader| {
                    reader
                        .take(limit + 1)
                        .read_to_end(&mut decoded)
                        .map_err(anyhow::Error::from)
                })
                .map(|_| 0),
            other => {
                let _ = other;
                return Err(DecodeBodyError::Failed);
            }
        };
        result.map_err(|_| DecodeBodyError::Failed)?;
        if decoded.len() as u64 > limit {
            return Err(DecodeBodyError::TooLarge);
        }
        current = decoded;
    }
    Ok(current)
}

fn error_stage_name(stage: ErrorStage) -> &'static str {
    match stage {
        ErrorStage::Connect => "connect",
        ErrorStage::TlsHandshake => "tls_handshake",
        ErrorStage::RequestBody => "request_body",
        ErrorStage::Interceptor => "interceptor",
        ErrorStage::Upstream => "upstream",
        ErrorStage::ResponseBody => "response_body",
    }
}

fn interceptor_phase_name(phase: InterceptorKind) -> &'static str {
    match phase {
        InterceptorKind::Request => "request",
        InterceptorKind::Response => "response",
    }
}

fn interceptor_origin_name(origin: InterceptorExecutionOrigin) -> &'static str {
    match origin {
        InterceptorExecutionOrigin::Saved => "saved",
        InterceptorExecutionOrigin::Temporary => "temporary",
    }
}

fn parse_interceptor_origin(origin: &str) -> InterceptorExecutionOrigin {
    match origin {
        "temporary" => InterceptorExecutionOrigin::Temporary,
        _ => InterceptorExecutionOrigin::Saved,
    }
}

fn parse_error_stage(stage: &str) -> ErrorStage {
    match stage {
        "tls_handshake" => ErrorStage::TlsHandshake,
        "request_body" => ErrorStage::RequestBody,
        "interceptor" => ErrorStage::Interceptor,
        "upstream" => ErrorStage::Upstream,
        "response_body" => ErrorStage::ResponseBody,
        _ => ErrorStage::Connect,
    }
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use flate2::{Compression, write::GzEncoder};
    use rusqlite::{Connection, params};
    use tempfile::tempdir;

    use crate::model::{
        BodyPayload, BodySourceType, CaptureError, CaptureOutcome, ErrorStage, HeaderValues,
        InterceptorExecutionOrigin, InterceptorKind, InterceptorRun, Modification, RequestData,
        RequestInterceptorSnapshot, script_content_hash,
    };

    use super::{BodySide, BodySourceData, CaptureStore, decode_body};
    use anyhow::Result;

    impl CaptureStore {
        fn record_interceptor_run(&self, id: u64, run: &InterceptorRun) -> Result<()> {
            self.begin_interceptor_run(id, run).map(|_| ())
        }
    }

    fn request(uri: &str) -> RequestData {
        RequestData {
            method: "GET".into(),
            uri: uri.into(),
            version: "HTTP/1.1".into(),
            headers: HeaderValues::new(),
            tags: Default::default(),
        }
    }

    #[test]
    fn reads_interceptor_snapshot_string_body_by_execution_id() {
        let root = tempdir().unwrap();
        let store = CaptureStore::open(7, root.path()).unwrap();
        let id = store
            .begin("127.0.0.1", &request("https://example.com"), "request")
            .unwrap();
        let run = InterceptorRun {
            phase: InterceptorKind::Request,
            position: 0,
            origin: InterceptorExecutionOrigin::Saved,
            name: "rewrite".into(),
            script_hash: script_content_hash("req.body = 'next'"),
            content: "req.body = 'next'".into(),
            modifications: vec![Modification::Snapshot {
                request: Some(RequestInterceptorSnapshot {
                    method: "POST".into(),
                    uri: "https://example.com".into(),
                    version: "HTTP/1.1".into(),
                    headers: HeaderValues::new(),
                    body: BodySourceType::String {
                        content: "previous".into(),
                    },
                }),
                response: None,
            }],
            error: None,
            completed: true,
        };
        let execution_id = store.begin_interceptor_run(id, &run).unwrap();

        let source = store
            .interceptor_snapshot_body_source(id, execution_id, BodySide::Request)
            .unwrap()
            .unwrap();
        assert!(matches!(source.data, BodySourceData::Bytes(bytes) if bytes == b"previous"));
        assert!(
            store
                .interceptor_snapshot_body_source(id, execution_id, BodySide::Response)
                .unwrap()
                .is_none()
        );
        let snapshot = store
            .interceptor_snapshot(id, execution_id)
            .unwrap()
            .unwrap();
        assert_eq!(snapshot.request.expect("request snapshot").method, "POST");
        assert!(snapshot.response.is_none());
        let detail = store.get(id).unwrap().unwrap();
        let execution = &detail.request_interceptors[0];
        assert!(execution.has_snapshot);
        assert!(execution.modifications.is_empty());
        assert!(
            store
                .interceptor_script_content(id, execution_id)
                .unwrap()
                .is_some()
        );
    }

    #[test]
    fn clones_share_one_connection() {
        let root = tempdir().unwrap();
        let store = CaptureStore::open(7, root.path()).unwrap();

        assert!(std::sync::Arc::ptr_eq(
            &store.connection,
            &store.clone().connection,
        ));
    }

    #[test]
    fn file_backed_store_enables_mmap_and_reuses_touch_statement() -> Result<()> {
        let root = tempdir()?;
        let store = CaptureStore::open(7, root.path())?;
        let request = request("http://example.com/");
        for _ in 0..2 {
            let id = store.begin("client", &request, "request")?;
            store.touch(id)?;
        }
        let connection = store.connection()?;
        let mmap_size: i64 = connection.pragma_query_value(None, "mmap_size", |row| row.get(0))?;
        assert_eq!(mmap_size, 128 * 1024 * 1024);
        let touch = connection.prepare_cached(super::TOUCH_CAPTURE_SQL)?;
        assert_eq!(touch.get_status(rusqlite::StatementStatus::Run), 2);
        Ok(())
    }

    #[test]
    fn persists_diagnostic_failure() {
        let root = tempdir().unwrap();
        let store = CaptureStore::open(7, root.path()).unwrap();
        let request = RequestData {
            method: "CONNECT".into(),
            uri: "example.com:443".into(),
            version: "HTTP/1.1".into(),
            headers: HeaderValues::new(),
            tags: Default::default(),
        };
        let id = store.begin("127.0.0.1", &request, "connect").unwrap();
        store
            .fail(
                id,
                &CaptureError {
                    stage: ErrorStage::TlsHandshake,
                    kind: "client_rejected_ca".into(),
                    message: "unknown ca".into(),
                },
            )
            .unwrap();

        let detail = store.get(id).unwrap().unwrap();
        assert_eq!(detail.summary.outcome, CaptureOutcome::Failed);
        assert_eq!(detail.summary.error.unwrap().kind, "client_rejected_ca");
    }

    #[test]
    fn generation_shutdown_only_finalizes_ids_inside_its_range() {
        let root = tempdir().unwrap();
        let store = CaptureStore::open(7, root.path()).unwrap();
        let request = request("https://example.com/");
        let stale = store.begin("old", &request, "request").unwrap();
        let generation = store.begin("current", &request, "request").unwrap();
        let later = store.begin("later", &request, "request").unwrap();

        assert_eq!(
            store
                .mark_in_progress_range_as_shutdown(generation, generation)
                .unwrap(),
            1
        );
        assert_eq!(
            store.get(stale).unwrap().unwrap().summary.outcome,
            CaptureOutcome::InProgress
        );
        assert_eq!(
            store.get(generation).unwrap().unwrap().summary.outcome,
            CaptureOutcome::Failed
        );
        assert_eq!(
            store.get(later).unwrap().unwrap().summary.outcome,
            CaptureOutcome::InProgress
        );
    }

    #[test]
    fn compressed_body_decode_is_output_bounded() {
        let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
        encoder.write_all(&vec![b'a'; 4096]).unwrap();
        let compressed = encoder.finish().unwrap();
        assert!(decode_body(&compressed, "gzip", 128).is_err());
    }

    #[test]
    fn detail_embeds_at_most_64_kib_without_capture_path() {
        let root = tempdir().unwrap();
        let store = CaptureStore::open(7, root.path()).unwrap();
        let mut request = request("http://example.com/body");
        request.headers.insert(
            "content-type".into(),
            vec!["text/plain; charset=utf-8".into()],
        );

        let small_id = store.begin("127.0.0.1", &request, "request").unwrap();
        store
            .save_body(small_id, BodySide::Request, &vec![b'a'; 64 * 1024])
            .unwrap();
        let small = store.get(small_id).unwrap().unwrap();
        assert!(
            serde_json::to_value(&small.request_body)
                .unwrap()
                .get("path")
                .is_none()
        );
        assert!(matches!(
            small.request_body,
            BodyPayload::Text { size: 65_536, .. }
        ));

        let large_id = store.begin("127.0.0.1", &request, "request").unwrap();
        store
            .save_body(large_id, BodySide::Request, &vec![b'a'; 64 * 1024 + 1])
            .unwrap();
        let large = store.get(large_id).unwrap().unwrap();
        assert!(matches!(
            large.request_body,
            BodyPayload::Large { size: 65_537 }
        ));
    }

    #[test]
    fn range_queries_use_exclusive_bounds_in_both_directions() {
        let root = tempdir().unwrap();
        let store = CaptureStore::open(7, root.path()).unwrap();
        let ids = (0..5)
            .map(|index| {
                store
                    .begin(
                        "127.0.0.1",
                        &request(&format!("http://example.com/{index}")),
                        "request",
                    )
                    .unwrap()
            })
            .collect::<Vec<_>>();

        store.tunneled(ids[2]).unwrap();
        for (limit, min, max, ascending, expected) in [
            (
                10,
                None,
                Some(ids[4]),
                false,
                vec![ids[3], ids[2], ids[1], ids[0]],
            ),
            (10, Some(ids[1]), None, true, vec![ids[2], ids[3], ids[4]]),
            (2, Some(ids[0]), Some(ids[4]), false, vec![ids[3], ids[2]]),
            (1, None, None, false, vec![ids[4]]),
            (10, Some(ids[2]), Some(ids[2]), false, vec![]),
            (0, None, None, false, vec![]),
        ] {
            let summaries = store.list_range(limit, min, max, ascending).unwrap();
            assert_eq!(
                summaries.iter().map(|item| item.id).collect::<Vec<_>>(),
                expected
            );
            let outcomes = store
                .list_id_outcomes_range(limit, min, max, ascending)
                .unwrap();
            assert_eq!(
                outcomes,
                summaries
                    .into_iter()
                    .map(|item| (item.id, item.outcome))
                    .collect::<Vec<_>>()
            );
        }
    }

    #[test]
    fn body_writes_advance_the_log_version_monotonically() {
        let root = tempdir().unwrap();
        let store = CaptureStore::open(7, root.path()).unwrap();
        let id = store
            .begin("127.0.0.1", &request("http://example.com"), "request")
            .unwrap();
        let before = store.get(id).unwrap().unwrap().summary.updated_at;

        store.save_body(id, BodySide::Request, b"body").unwrap();
        let after = store.get(id).unwrap().unwrap().summary.updated_at;

        assert!(after > before);
    }

    #[tokio::test]
    async fn empty_original_body_writer_does_not_create_a_file() {
        let root = tempdir().unwrap();
        let store = CaptureStore::open(7, root.path()).unwrap();
        let id = store
            .begin("127.0.0.1", &request("http://example.com"), "request")
            .unwrap();
        let path = store.body_path(id, BodySide::Request);

        store
            .create_body_writer(id, BodySide::Request)
            .await
            .unwrap()
            .finish()
            .await
            .unwrap();

        assert!(!path.exists());
        let source = store.body_source(id, BodySide::Request).unwrap().unwrap();
        assert_eq!(source.path, None);
        assert_eq!(source.stored_size, 0);
        assert!(matches!(source.data, BodySourceData::Bytes(bytes) if bytes.is_empty()));
    }

    #[tokio::test]
    async fn body_writer_appends_without_a_size_limit() {
        let root = tempdir().unwrap();
        let store = CaptureStore::open(7, root.path()).unwrap();
        let id = store
            .begin("127.0.0.1", &request("http://example.com"), "request")
            .unwrap();
        store
            .update_response(
                id,
                &crate::model::ResponseData {
                    status: 200,
                    version: "HTTP/1.1".into(),
                    headers: HeaderValues::new(),
                },
                &BodySourceType::Original,
            )
            .unwrap();
        let mut writer = store
            .create_body_writer(id, BodySide::Response)
            .await
            .unwrap();
        let chunk = vec![b'x'; 1024 * 1024];
        for _ in 0..65 {
            writer.write_all(&chunk).await.unwrap();
        }
        writer.finish().await.unwrap();

        let source = store.body_source(id, BodySide::Response).unwrap().unwrap();
        assert_eq!(source.stored_size, 65 * 1024 * 1024);
    }

    #[tokio::test]
    async fn body_writer_exposes_small_appends_before_finish() {
        let root = tempdir().unwrap();
        let store = CaptureStore::open(7, root.path()).unwrap();
        let mut request = request("http://example.com");
        request
            .headers
            .insert("content-type".into(), vec!["text/plain".into()]);
        let id = store.begin("127.0.0.1", &request, "request").unwrap();
        let mut writer = store
            .create_body_writer(id, BodySide::Request)
            .await
            .unwrap();

        writer.write_all(b"partial frame").await.unwrap();

        let source = store.body_source(id, BodySide::Request).unwrap().unwrap();
        assert_eq!(source.stored_size, 13);
        let BodySourceData::File(path) = source.data else {
            panic!("streaming capture body should be backed by a file");
        };
        assert_eq!(tokio::fs::read(path).await.unwrap(), b"partial frame");
        let detail = store.get(id).unwrap().unwrap();
        assert!(matches!(
            detail.request_body,
            BodyPayload::Text { ref content, size: 13, .. } if content == "partial frame"
        ));
    }

    #[test]
    fn interceptor_source_is_deduplicated_and_runs_are_ordered() {
        let root = tempdir().unwrap();
        let store = CaptureStore::open(7, root.path()).unwrap();
        let mut request = request("http://example.com");
        request.tags.insert("team".into(), "checkout".into());
        let id = store.begin("127.0.0.1", &request, "request").unwrap();
        let source = "-- #display_name: 历史名称\nreq.headers:set(\"x-test\", \"1\")";
        let hash = script_content_hash(source);

        for (index, (origin, name)) in [
            (InterceptorExecutionOrigin::Saved, "first"),
            (InterceptorExecutionOrigin::Temporary, "临时脚本"),
            (InterceptorExecutionOrigin::Temporary, "临时脚本"),
        ]
        .into_iter()
        .enumerate()
        {
            store
                .record_interceptor_run(
                    id,
                    &InterceptorRun {
                        origin,
                        completed: true,
                        phase: InterceptorKind::Request,
                        position: 0,
                        name: name.into(),
                        script_hash: hash.clone(),
                        content: source.into(),
                        modifications: vec![crate::model::Modification::TagSet {
                            key: "run".into(),
                            value: index.to_string(),
                        }],
                        error: None,
                    },
                )
                .unwrap();
        }

        let detail = store.get(id).unwrap().unwrap();
        assert_eq!(detail.summary.request.tags["team"], "checkout");
        assert_eq!(detail.request_interceptors.len(), 3);
        assert_eq!(detail.request_interceptors[0].name, "first");
        assert_eq!(
            detail.request_interceptors[0].display_name.as_deref(),
            Some("历史名称")
        );
        assert!(!detail.request_interceptors[0].has_snapshot);
        let stored = store
            .interceptor_script_content(id, detail.request_interceptors[0].execution_id)
            .unwrap()
            .unwrap();
        assert_eq!(stored.hash, hash);
        assert_eq!(stored.content, source);
        assert_eq!(
            detail.request_interceptors[0].origin,
            InterceptorExecutionOrigin::Saved
        );
        assert_eq!(
            detail.request_interceptors[1].origin,
            InterceptorExecutionOrigin::Temporary
        );
        assert_eq!(
            detail.request_interceptors[2].origin,
            InterceptorExecutionOrigin::Temporary
        );
        assert!(
            detail
                .request_interceptors
                .iter()
                .all(|run| run.execution_id > 0)
        );
        assert_eq!(store.interceptor_source_count().unwrap(), 1);
    }

    #[test]
    fn migrates_legacy_interceptor_history_and_adds_tags() {
        let root = tempdir().unwrap();
        let session = root.path().join("sessions/1");
        std::fs::create_dir_all(&session).unwrap();
        let database_path = session.join("captures.db");
        let connection = Connection::open(&database_path).unwrap();
        connection
            .execute_batch(
                "CREATE TABLE captures (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    source TEXT NOT NULL, method TEXT NOT NULL, uri TEXT NOT NULL,
                    req_version TEXT NOT NULL, req_headers TEXT NOT NULL,
                    resp_status INTEGER, resp_version TEXT, resp_headers TEXT,
                    outcome TEXT NOT NULL, stage TEXT NOT NULL, error_stage TEXT,
                    error_kind TEXT, error_message TEXT, created_at INTEGER NOT NULL,
                    updated_at INTEGER NOT NULL, req_modifications TEXT NOT NULL DEFAULT '[]',
                    resp_modifications TEXT NOT NULL DEFAULT '[]'
                 );
                 CREATE TABLE interceptor_script_contents (
                    hash TEXT PRIMARY KEY, content TEXT NOT NULL
                 );
                 CREATE TABLE capture_interceptor_runs (
                    capture_id INTEGER NOT NULL, phase TEXT NOT NULL, position INTEGER NOT NULL,
                    name TEXT NOT NULL, script_hash TEXT NOT NULL,
                    modifications TEXT NOT NULL DEFAULT '[]', error TEXT,
                    PRIMARY KEY (capture_id, phase, position)
                 );",
            )
            .unwrap();
        let source = "req.headers:set('x-legacy', '1')";
        let hash = script_content_hash(source);
        connection
            .execute(
                "INSERT INTO captures (
                    source, method, uri, req_version, req_headers, outcome, stage,
                    created_at, updated_at
                 ) VALUES ('127.0.0.1', 'GET', 'http://example.com', 'HTTP/1.1',
                           '{}', 'success', 'completed', 1, 1)",
                [],
            )
            .unwrap();
        connection
            .execute(
                "INSERT INTO interceptor_script_contents (hash, content) VALUES (?1, ?2)",
                params![hash, source],
            )
            .unwrap();
        connection
            .execute(
                "INSERT INTO capture_interceptor_runs (
                    capture_id, phase, position, name, script_hash, modifications, error
                 ) VALUES (1, 'request', 0, 'legacy', ?1, '[]', NULL)",
                params![hash],
            )
            .unwrap();
        drop(connection);

        crate::migration::migrate_workspace(root.path()).unwrap();
        let store = CaptureStore::open(1, root.path()).unwrap();
        let detail = store.get(1).unwrap().unwrap();
        assert!(detail.summary.request.tags.is_empty());
        assert_eq!(detail.request_interceptors.len(), 1);
        assert_eq!(detail.request_interceptors[0].name, "legacy");
        let stored = store
            .interceptor_script_content(1, detail.request_interceptors[0].execution_id)
            .unwrap()
            .unwrap();
        assert_eq!(stored.hash, hash);
        assert_eq!(stored.content, source);
        assert_eq!(
            detail.request_interceptors[0].origin,
            InterceptorExecutionOrigin::Saved
        );
        assert!(detail.request_interceptors[0].completed);
    }
}
