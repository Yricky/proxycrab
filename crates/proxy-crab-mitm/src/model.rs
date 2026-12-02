use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use ts_rs::TS;

use crate::hex::hex_lower;

pub type HeaderValues = BTreeMap<String, Vec<String>>;
pub type RequestTags = BTreeMap<String, String>;
pub const MAX_SESSION_INTERCEPTORS_PER_KIND: usize = 12;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[ts(export)]
pub struct AppConfig {
    #[serde(default = "default_proxy_host")]
    pub proxy_host: String,
    #[serde(default = "default_proxy_port")]
    pub proxy_port: u16,
    #[serde(default = "default_api_port")]
    pub api_port: u16,
    #[serde(default)]
    pub routing_script_name: Option<String>,
    #[serde(default)]
    pub active_session_id: Option<u64>,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            proxy_host: default_proxy_host(),
            proxy_port: default_proxy_port(),
            api_port: default_api_port(),
            routing_script_name: None,
            active_session_id: None,
        }
    }
}

fn default_proxy_host() -> String {
    "0.0.0.0".into()
}

const fn default_proxy_port() -> u16 {
    8089
}

const fn default_api_port() -> u16 {
    18089
}

pub fn default_columns() -> Vec<Column> {
    vec![
        Column::Method { width: 50.0 },
        Column::Uri { width: 300.0 },
        Column::Code { width: 50.0 },
        Column::Source { width: 100.0 },
    ]
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[ts(export)]
pub struct SessionView {
    #[serde(default = "default_columns")]
    pub columns: Vec<Column>,
    #[serde(default)]
    pub filter: SessionFilter,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Hash, TS)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[ts(export)]
pub enum FilterColumn {
    Method,
    Uri,
    Code,
    Source,
    Stage,
    Script { script_name: String },
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[ts(export)]
pub enum FilterOption {
    Dsl,
    Column {
        column: FilterColumn,
        #[serde(default)]
        regex: bool,
    },
    Script {
        script_name: String,
    },
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq, TS)]
#[ts(export)]
pub struct SessionFilter {
    pub option: Option<FilterOption>,
    pub input: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[ts(export)]
pub struct SessionInterceptor {
    pub name: String,
    pub enabled: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq, TS)]
#[ts(export)]
pub struct SessionInterceptors {
    #[serde(default)]
    pub request: Vec<SessionInterceptor>,
    #[serde(default)]
    pub response: Vec<SessionInterceptor>,
}

impl Default for SessionView {
    fn default() -> Self {
        Self {
            columns: default_columns(),
            filter: SessionFilter::default(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[ts(export)]
pub enum Column {
    Method { width: f32 },
    Uri { width: f32 },
    Code { width: f32 },
    Source { width: f32 },
    Stage { width: f32 },
    CreatedAt { width: f32 },
    UpdatedAt { width: f32 },
    Script { width: f32, script_name: String },
}

impl Column {
    pub fn width(&self) -> f32 {
        match self {
            Self::Method { width }
            | Self::Uri { width }
            | Self::Code { width }
            | Self::Source { width }
            | Self::Stage { width }
            | Self::CreatedAt { width }
            | Self::UpdatedAt { width }
            | Self::Script { width, .. } => *width,
        }
    }

    pub fn name(&self) -> &str {
        match self {
            Self::Method { .. } => "method",
            Self::Uri { .. } => "uri",
            Self::Code { .. } => "code",
            Self::Source { .. } => "source",
            Self::Stage { .. } => "stage",
            Self::CreatedAt { .. } => "created_at",
            Self::UpdatedAt { .. } => "updated_at",
            Self::Script { script_name, .. } => script_name,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[ts(export)]
pub struct SessionMetadata {
    pub id: u64,
    pub name: String,
    pub created_at: u64,
    pub description: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct NewSession {
    pub name: Option<String>,
    pub description: Option<String>,
    pub view: Option<SessionView>,
    pub interceptors: Option<SessionInterceptors>,
}

#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
pub struct Script {
    pub name: String,
    pub content: String,
}

/// Metadata belongs to the leading single-line comments, never to executable Lua.
pub fn script_display_name(content: &str) -> Option<&str> {
    for line in content.trim_start_matches('\u{feff}').lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let comment = line.strip_prefix("--")?;
        // A Lua long comment ends the single-line header, including --[=[...]=].
        if comment
            .strip_prefix('[')
            .is_some_and(|rest| rest.trim_start_matches('=').starts_with('['))
        {
            return None;
        }
        if let Some((key, value)) = comment.split_once(':')
            && key.trim() == "#display_name"
        {
            let value = value.trim();
            return (!value.is_empty()).then_some(value);
        }
    }
    None
}

impl Serialize for Script {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeStruct;
        let display_name = script_display_name(&self.content);
        let mut value =
            serializer.serialize_struct("Script", if display_name.is_some() { 3 } else { 2 })?;
        value.serialize_field("name", &self.name)?;
        value.serialize_field("content", &self.content)?;
        if let Some(display_name) = display_name {
            value.serialize_field("display_name", display_name)?;
        }
        value.end()
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ScriptKind {
    Redaction,
    Column,
    Filter,
    Routing,
    RequestInterceptor,
    ResponseInterceptor,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum InterceptorKind {
    Request,
    Response,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ResolvedSessionInterceptor {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display_name: Option<String>,
    pub enabled: bool,
    pub valid: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ResolvedSessionInterceptors {
    pub session_id: u64,
    pub request: Vec<ResolvedSessionInterceptor>,
    pub response: Vec<ResolvedSessionInterceptor>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[ts(export)]
pub struct InterceptorLibraryItem {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub display_name: Option<String>,
    pub usage_count: usize,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum CaptureOutcome {
    InProgress,
    Success,
    Failed,
    Tunneled,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum ErrorStage {
    Connect,
    TlsHandshake,
    RequestBody,
    Interceptor,
    Upstream,
    ResponseBody,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[ts(export)]
pub struct CaptureError {
    pub stage: ErrorStage,
    pub kind: String,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RequestData {
    pub method: String,
    pub uri: String,
    /// Protocol and version, e.g. HTTP/1.1, HTTP/2, or WebSocket/13.
    pub version: String,
    pub headers: HeaderValues,
    #[serde(default)]
    pub tags: RequestTags,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ResponseData {
    pub status: u16,
    pub version: String,
    pub headers: HeaderValues,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[serde(tag = "type", rename_all = "snake_case")]
#[ts(export)]
pub enum BodyPayload {
    Empty,
    Text {
        content: String,
        size: u64,
    },
    Json {
        #[ts(type = "unknown")]
        content: serde_json::Value,
        size: u64,
    },
    Binary {
        size: u64,
    },
    Large {
        size: u64,
    },
}

/// Where a request/response Body comes from: the original network bytes, an inline replacement
/// string, or a workspace Asset. Shared by the final Body after interceptors and by the Body
/// captured in interceptor-entry snapshots.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[serde(tag = "type", rename_all = "snake_case")]
#[ts(export)]
pub enum BodySourceType {
    Original,
    String { content: String },
    Asset { asset_id: String },
}

impl Default for BodySourceType {
    fn default() -> Self {
        Self::Original
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct CaptureModifications {
    pub final_body: BodySourceType,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[ts(export)]
pub struct RequestInterceptorSnapshot {
    pub method: String,
    pub uri: String,
    pub version: String,
    pub headers: HeaderValues,
    pub body: BodySourceType,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[ts(export)]
pub struct ResponseInterceptorSnapshot {
    pub status: u16,
    pub version: String,
    pub headers: HeaderValues,
    pub body: BodySourceType,
}

/// The complete request and/or response state captured on entry to one interceptor execution.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq, TS)]
#[ts(export)]
pub struct InterceptorSnapshot {
    pub request: Option<RequestInterceptorSnapshot>,
    pub response: Option<ResponseInterceptorSnapshot>,
}

/// The exact source executed by one interceptor execution, with its stored SHA-256.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[ts(export)]
pub struct InterceptorScriptContent {
    pub hash: String,
    pub content: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[ts(export)]
pub enum Modification {
    Snapshot {
        request: Option<RequestInterceptorSnapshot>,
        response: Option<ResponseInterceptorSnapshot>,
    },
    MethodSet {
        method: String,
    },
    UriSet {
        uri: String,
    },
    StatusSet {
        status: u16,
    },
    HeaderAppend {
        name: String,
        value: String,
    },
    HeaderSet {
        name: String,
        value: String,
    },
    HeaderRemove {
        name: String,
        values: Vec<String>,
    },
    BodyReplaceString {
        content: String,
    },
    BodyReplaceAsset {
        asset_id: String,
    },
    TagSet {
        key: String,
        value: String,
    },
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum InterceptorExecutionOrigin {
    Saved,
    Temporary,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[ts(export)]
pub struct InterceptorExecution {
    pub execution_id: u64,
    pub origin: InterceptorExecutionOrigin,
    pub completed: bool,
    pub phase: InterceptorKind,
    pub position: usize,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub display_name: Option<String>,
    pub script_hash: String,
    pub has_snapshot: bool,
    pub modifications: Vec<Modification>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InterceptorRun {
    pub origin: InterceptorExecutionOrigin,
    pub completed: bool,
    pub phase: InterceptorKind,
    pub position: usize,
    pub name: String,
    pub script_hash: String,
    pub content: String,
    pub modifications: Vec<Modification>,
    pub error: Option<String>,
}

pub fn script_content_hash(content: &str) -> String {
    hex_lower(&Sha256::digest(content.as_bytes()))
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CaptureSummary {
    pub id: u64,
    pub session_id: u64,
    pub source: String,
    pub request: RequestData,
    pub response: Option<ResponseData>,
    pub outcome: CaptureOutcome,
    pub stage: String,
    pub error: Option<CaptureError>,
    pub created_at: u64,
    pub updated_at: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CaptureDetail {
    #[serde(flatten)]
    pub summary: CaptureSummary,
    pub request_body: BodyPayload,
    pub response_body: BodyPayload,
    pub request_interceptors: Vec<InterceptorExecution>,
    pub response_interceptors: Vec<InterceptorExecution>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[ts(export)]
pub struct BreakpointSummary {
    pub id: u64,
    pub session_id: u64,
    pub capture_id: u64,
    pub phase: InterceptorKind,
    pub position: usize,
    pub interceptor_name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub display_name: Option<String>,
    pub method: String,
    pub uri: String,
    pub created_at: u64,
    pub expires_at: u64,
    pub remaining_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BreakpointListFilter {
    pub session_id: u64,
    pub phase: Option<InterceptorKind>,
    pub interceptor_name: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct BreakpointDetail {
    pub breakpoint: BreakpointSummary,
    pub capture: CaptureDetail,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[ts(export)]
pub struct TemporaryExecutionResult {
    pub execution: InterceptorExecution,
    pub breakpoint: BreakpointSummary,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[serde(tag = "status", rename_all = "snake_case")]
#[ts(export)]
pub enum ProxyStatus {
    Stopped,
    Starting,
    Running {
        host: String,
        port: u16,
        started_at: u64,
        #[ts(type = "Record<string, number[]>")]
        active_netlog: BTreeMap<u64, Vec<u64>>,
        #[ts(type = "Record<string, number>")]
        latest_netlog_id: BTreeMap<u64, u64>,
        active_bypass_count: usize,
    },
    Stopping,
    Failed {
        message: String,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[ts(export)]
pub struct SystemLogEntry {
    pub seq: u64,
    pub timestamp: u64,
    pub level: String,
    pub message: String,
}

#[cfg(test)]
mod tests {
    #[test]
    fn display_name_only_reads_the_leading_single_line_comment_header() {
        for (source, expected) in [
            ("-- #display_name:鉴权token\nreturn 1", Some("鉴权token")),
            (
                "\u{feff}\r\n -- description\r\n\t-- #display_name :  鉴权token  \r\nreturn 1",
                Some("鉴权token"),
            ),
            (
                "-- #other: ignored\n-- #display_name: First: value\n-- #display_name: second",
                Some("First: value"),
            ),
            ("-- #display_name:  \n-- #display_name: second", None),
            ("return 1\n-- #display_name: too late", None),
            ("local value = [[\n-- #display_name: string\n]]", None),
            ("--[[\n-- #display_name: long comment\n]]", None),
            ("--[==[\n-- #display_name: long comment\n]==]", None),
            ("-- unrelated\n\nreturn 1", None),
            ("", None),
        ] {
            assert_eq!(super::script_display_name(source), expected, "{source:?}");
        }
    }

    #[test]
    fn script_metadata_is_derived_from_source_and_cannot_replace_its_identity() {
        let script: super::Script = serde_json::from_value(serde_json::json!({
            "name": "auth-token", "content": "-- #display_name: 鉴权token\nreturn 'ok'",
            "display_name": "ignored client value"
        }))
        .unwrap();
        let mut value = serde_json::to_value(&script).unwrap();
        assert_eq!(value["name"], "auth-token");
        assert_eq!(value["display_name"], "鉴权token");
        value = serde_json::to_value(super::Script {
            content: "return 'ok'".into(),
            ..script
        })
        .unwrap();
        assert!(value.get("display_name").is_none());
    }

    use super::{AppConfig, Column, FilterColumn, FilterOption, default_columns};

    #[test]
    fn legacy_api_host_is_ignored_and_not_serialized() {
        let config: AppConfig = serde_json::from_str(
            r#"{"proxy_host":"0.0.0.0","proxy_port":8089,"api_host":"127.0.0.1","api_port":18089,"routing_script_name":null,"active_session_id":null}"#,
        )
        .unwrap();
        let value = serde_json::to_value(config).unwrap();
        assert_eq!(value["api_port"], 18089);
        assert!(value.get("api_host").is_none());
    }

    #[test]
    fn obsolete_case_sensitive_field_is_ignored() {
        let option: FilterOption = serde_json::from_str(
            r#"{"kind":"column","column":{"kind":"uri"},"case_sensitive":false}"#,
        )
        .unwrap();

        assert_eq!(
            option,
            FilterOption::Column {
                column: FilterColumn::Uri,
                regex: false,
            }
        );
    }

    #[test]
    fn time_columns_use_snake_case_kinds_without_changing_defaults() {
        let columns = vec![
            Column::CreatedAt { width: 200.0 },
            Column::UpdatedAt { width: 200.0 },
        ];

        assert_eq!(
            serde_json::to_value(&columns).unwrap(),
            serde_json::json!([
                { "kind": "created_at", "width": 200.0 },
                { "kind": "updated_at", "width": 200.0 }
            ])
        );
        assert_eq!(
            serde_json::from_value::<Vec<Column>>(serde_json::to_value(&columns).unwrap()).unwrap(),
            columns
        );
        assert!(
            default_columns().iter().all(|column| !matches!(
                column,
                Column::CreatedAt { .. } | Column::UpdatedAt { .. }
            ))
        );
    }
}
