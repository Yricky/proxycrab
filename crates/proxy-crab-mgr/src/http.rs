mod auth;
#[cfg(test)]
#[path = "http/test.rs"]
mod tests;

use std::{io, net::SocketAddr, pin::Pin, sync::Arc};

use async_compression::tokio::bufread::{
    BrotliDecoder, GzipDecoder, GzipEncoder, ZlibDecoder, ZlibEncoder, ZstdDecoder,
};
use axum::{
    Extension, Json, Router,
    body::Body,
    extract::{
        ConnectInfo, FromRequest, FromRequestParts, MatchedPath, Path, Query, Request, State,
    },
    http::{
        HeaderMap, HeaderValue, StatusCode,
        header::{
            ACCEPT_ENCODING, CACHE_CONTROL, CONTENT_DISPOSITION, CONTENT_ENCODING, CONTENT_LENGTH,
            CONTENT_TYPE, VARY,
        },
        request::Parts,
    },
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{get, post, put},
};
use bytes::Bytes;
use futures::{StreamExt, stream};
use proxy_crab_mitm::model::{InterceptorKind, InterceptorScriptContent};
use proxy_crab_mitm::storage::{BodySide, BodySource, BodySourceData};
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::{Value, json};
use tokio::io::{AsyncRead, BufReader};
use tokio::task::JoinHandle;
use tokio_util::{
    io::{ReaderStream, StreamReader},
    sync::CancellationToken,
};

use crate::{
    clash_subscription::{EnableClashSubscriptionRequest, SaveClashConfigRequest},
    dto::{
        ActiveSession, AssetQuery, BodyQuery, BreakpointQuery, BypassQuery, CreateSessionRequest,
        DeleteBypassRequest, ErrorCode, ExecuteTemporaryScriptRequest, ExtendBreakpointRequest,
        InterceptorCreateRequest, InterceptorUpdateRequest, LogIdsRequest, LogViewsRequest,
        ManagerError, ManagerResult, ReplaceSessionInterceptorsRequest, ReplaceSessionViewRequest,
        ReplayRequestPayload, RoutingSelection, ScriptRequest, SessionQuery, SystemInfo,
        SystemLogsQuery, UpdateScriptRequest, UpdateSessionRequest, WebSocketQuery,
        default_body_max_size,
    },
    manager::ProxyCrabManager,
    permission::{
        ManagementCredential, PermissionAction, PermissionDenied, PermissionDeniedStatus,
        PermissionManager, api_actions, find_api_action,
    },
    session_share::{EnableSessionShareRequest, SessionShareService},
};

type ManagerState = Arc<dyn ProxyCrabManager>;
type ApiResult = Result<Json<Value>, ApiError>;

#[cfg(test)]
#[derive(Clone, Copy)]
struct InProcessLocalRequest;

struct ReadManager(ManagerState);
impl FromRequestParts<ManagerState> for ReadManager {
    type Rejection = ApiError;
    async fn from_request_parts(
        parts: &mut Parts,
        state: &ManagerState,
    ) -> Result<Self, Self::Rejection> {
        let name = parts
            .extensions
            .get::<crate::dto::RedactionBinding>()
            .and_then(|b| b.redaction_script.as_deref());
        let api = parts
            .extensions
            .get::<MatchedPath>()
            .map(|p| p.as_str())
            .unwrap_or(parts.uri.path());
        Ok(Self(state.reader(name, api)?))
    }
}

struct ApiJson<T>(T);
struct ApiPath<T>(T);
struct ApiQuery<T>(T);

impl<T, S> FromRequest<S> for ApiJson<T>
where
    T: DeserializeOwned,
    S: Send + Sync,
{
    type Rejection = ApiError;

    async fn from_request(request: Request, state: &S) -> Result<Self, Self::Rejection> {
        Json::<T>::from_request(request, state)
            .await
            .map(|Json(value)| Self(value))
            .map_err(|error| ApiError(ManagerError::bad_request(error.body_text())))
    }
}

impl<T, S> FromRequestParts<S> for ApiPath<T>
where
    T: DeserializeOwned + Send,
    S: Send + Sync,
{
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        Path::<T>::from_request_parts(parts, state)
            .await
            .map(|Path(value)| Self(value))
            .map_err(|error| ApiError(ManagerError::bad_request(error.body_text())))
    }
}

impl<T, S> FromRequestParts<S> for ApiQuery<T>
where
    T: DeserializeOwned + Send,
    S: Send + Sync,
{
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        Query::<T>::from_request_parts(parts, state)
            .await
            .map(|Query(value)| Self(value))
            .map_err(|error| ApiError(ManagerError::bad_request(error.body_text())))
    }
}

pub struct HttpServerHandle {
    pub host: String,
    pub port: u16,
    cancellation: CancellationToken,
    task: JoinHandle<()>,
}

impl HttpServerHandle {
    pub fn is_running(&self) -> bool {
        !self.task.is_finished()
    }

    pub async fn shutdown(self) {
        self.cancellation.cancel();
        let _ = self.task.await;
    }
}

pub async fn start_http_server_with_routes<F>(
    manager: ManagerState,
    permissions: Arc<dyn PermissionManager>,
    shares: Arc<SessionShareService>,
    extra_routes: F,
) -> Result<HttpServerHandle, ManagerError>
where
    F: FnOnce() -> Router,
{
    let config = manager.config().await?;
    let address = std::net::SocketAddr::from((std::net::Ipv4Addr::UNSPECIFIED, config.api_port));
    let listener = tokio::net::TcpListener::bind(&address)
        .await
        .map_err(|error| ManagerError::internal(format!("failed to bind {address}: {error}")))?;
    let cancellation = CancellationToken::new();
    let server_shutdown = cancellation.clone();
    let extra = extra_routes();
    let app = secured_router_with_extra(manager, permissions, shares, extra)
        .layer(Extension(cancellation.clone()));
    let task = tokio::spawn(async move {
        if let Err(error) = axum::serve(
            listener,
            app.into_make_service_with_connect_info::<SocketAddr>(),
        )
        .with_graceful_shutdown(async move { server_shutdown.cancelled().await })
        .await
        {
            tracing::error!("management HTTP server failed: {error}");
        }
    });
    Ok(HttpServerHandle {
        host: std::net::Ipv4Addr::UNSPECIFIED.to_string(),
        port: config.api_port,
        cancellation,
        task,
    })
}

#[cfg(test)]
pub(crate) fn router(manager: ManagerState, permissions: Arc<dyn PermissionManager>) -> Router {
    router_with_extra(
        manager,
        permissions,
        SessionShareService::new(),
        Router::new(),
    )
    .layer(Extension(InProcessLocalRequest))
}

fn router_with_extra(
    manager: ManagerState,
    permissions: Arc<dyn PermissionManager>,
    shares: Arc<SessionShareService>,
    extra: Router,
) -> Router {
    shares.set_permissions(permissions.clone());
    let downloads = Router::new()
        .route("/ca.crt", get(download_certificate))
        .with_state(manager.clone())
        .merge(crate::clash_subscription::router(manager.clone()));
    Router::new()
        .route(
            "/api/redaction-scripts",
            get(redaction_scripts).post(create_redaction_script),
        )
        .route(
            "/api/redaction-scripts/{name}",
            get(redaction_script)
                .put(update_redaction_script)
                .delete(delete_redaction_script),
        )
        .route("/api/agents.md", get(agents_markdown))
        .route("/api/assets", get(assets))
        .route("/api/assets/{*asset_id}", get(asset).post(upload_asset))
        .route(
            "/api/session-pages",
            get(session_pages)
                .post(import_session_page)
                .layer(axum::extract::DefaultBodyLimit::max(128 * 1024 * 1024)),
        )
        .route(
            "/api/session-pages/{id}",
            get(export_session_page).delete(delete_session_page),
        )
        .route("/api/replay", post(replay))
        .route("/api/config", get(get_config))
        .route("/api/info", get(system_info))
        .route("/api/proxy/status", get(proxy_status))
        .route("/api/proxy/start", post(start_proxy))
        .route("/api/proxy/stop", post(stop_proxy))
        .route("/api/sessions", get(sessions).post(create_session))
        .route("/api/archived-sessions", get(archived_sessions))
        .route("/api/sessions/{id}/archive", post(archive_session))
        .route("/api/sessions/{id}/filter", put(replace_session_filter))
        .route("/api/archived-sessions/{id}/restore", post(restore_session))
        .route(
            "/api/archived-sessions/{id}",
            axum::routing::delete(delete_archived_session),
        )
        .route("/api/active-session", put(replace_active_session))
        .route(
            "/api/imports",
            post(import_bundle).layer(axum::extract::DefaultBodyLimit::max(129 * 1024 * 1024)),
        )
        .route("/api/imports/{id}/resolve", post(resolve_bundle))
        .route("/api/sessions/{id}", put(update_session))
        .route(
            "/api/session-shares",
            get(list_session_shares).post(enable_session_share),
        )
        .route(
            "/api/session-shares/{id}",
            get(get_session_share).delete(disable_session_share),
        )
        .route("/api/logs/ids", post(log_ids))
        .route("/api/logs/views", post(log_views))
        .route("/api/logs/{id}/body", get(log_body))
        .route("/api/logs/{id}/websocket/messages", get(websocket_messages))
        .route(
            "/api/logs/{id}/websocket/messages/{message_id}/body",
            get(websocket_message_body),
        )
        .route(
            "/api/logs/{id}/interceptors/{execution_id}/content",
            get(log_interceptor_content),
        )
        .route(
            "/api/logs/{id}/interceptors/{execution_id}/snapshot",
            get(log_interceptor_snapshot),
        )
        .route("/api/logs/{id}", get(log))
        .route("/api/breakpoints", get(breakpoints))
        .route("/api/breakpoints/{id}/body", get(breakpoint_body))
        .route("/api/breakpoints/{id}", get(breakpoint))
        .route("/api/breakpoints/{id}/extend", post(extend_breakpoint))
        .route("/api/breakpoints/{id}/release", post(release_breakpoint))
        .route(
            "/api/breakpoints/{id}/execute",
            post(execute_breakpoint_script),
        )
        .route(
            "/api/session-view",
            get(session_view).put(replace_session_view),
        )
        .route(
            "/api/session-interceptors",
            get(session_interceptors).put(replace_session_interceptors),
        )
        .route(
            "/api/column-scripts",
            get(column_scripts).post(create_column_script),
        )
        .route(
            "/api/column-scripts/{name}",
            get(column_script)
                .put(update_column_script)
                .delete(delete_column_script),
        )
        .route(
            "/api/filter-scripts",
            get(filter_scripts).post(create_filter_script),
        )
        .route(
            "/api/filter-scripts/{name}",
            get(filter_script)
                .put(update_filter_script)
                .delete(delete_filter_script),
        )
        .route(
            "/api/routing-scripts",
            get(routing_scripts).post(create_routing_script),
        )
        .route(
            "/api/routing-scripts/{name}",
            get(routing_script)
                .put(update_routing_script)
                .delete(delete_routing_script),
        )
        .route(
            "/api/routing-script-selection",
            get(routing_selection).put(replace_routing_selection),
        )
        .route(
            "/api/interceptors",
            get(interceptors).post(create_interceptor),
        )
        .route(
            "/api/interceptors/{kind}/{name}",
            get(interceptor)
                .put(update_interceptor)
                .delete(delete_interceptor),
        )
        .route(
            "/api/clash-subscription",
            get(clash_subscription)
                .put(enable_clash_subscription)
                .delete(disable_clash_subscription),
        )
        .route(
            "/api/clash-config",
            get(clash_config)
                .put(save_clash_config)
                .delete(reset_clash_config),
        )
        .route(
            "/api/system-logs",
            get(system_logs).delete(clear_system_logs),
        )
        .route(
            "/api/bypass",
            get(bypass_entries).delete(clear_bypass_entries),
        )
        .route("/api/bypass/delete", post(delete_bypass_entries))
        .route_layer(middleware::from_fn_with_state(
            permissions.clone(),
            authorize_request,
        ))
        .with_state(manager)
        .layer(Extension(shares))
        .layer(Extension(permissions))
        .merge(extra)
        .merge(downloads)
        .fallback(not_found)
}

#[cfg(test)]
fn secured_router(manager: ManagerState, permissions: Arc<dyn PermissionManager>) -> Router {
    secured_router_with_extra(
        manager,
        permissions,
        SessionShareService::new(),
        Router::new(),
    )
}

fn secured_router_with_extra(
    manager: ManagerState,
    permissions: Arc<dyn PermissionManager>,
    shares: Arc<SessionShareService>,
    extra: Router,
) -> Router {
    router_with_extra(manager, permissions, shares, extra)
        .layer(middleware::from_fn(auth::prepare_management_request))
}

const BODY_PREVIEW_LIMIT: usize = 16 * 1024;

async fn authorize_request(
    State(permissions): State<Arc<dyn PermissionManager>>,
    request: Request,
    next: Next,
) -> Response {
    let route_template = request
        .extensions()
        .get::<MatchedPath>()
        .map(|path| path.as_str().to_owned());
    let Some(route_template) = route_template else {
        return next.run(request).await;
    };
    let Some(action) = find_api_action(request.method().as_str(), &route_template) else {
        let known_template = api_actions()
            .iter()
            .any(|action| action.route_template == route_template);
        if known_template || !route_template.starts_with("/api/") {
            return next.run(request).await;
        }
        return permission_denied_response(PermissionDenied::internal(
            "permission_check_failed",
            "management API route is missing from the permission catalog",
        ));
    };

    let credential = match request.extensions().get::<ManagementCredential>().cloned() {
        Some(credential) => Ok(credential),
        None => match auth::resolve_management_credential(&request) {
            Err(error)
                if error.code == "remote_auth_required"
                    && accepts_in_process_local_request(&request) =>
            {
                Ok(ManagementCredential::LocalLoopback)
            }
            result => result,
        },
    };
    let credential = match credential {
        Ok(credential) => credential,
        Err(error) => return permission_denied_response(error),
    };
    let source = request
        .extensions()
        .get::<ConnectInfo<SocketAddr>>()
        .map(|value| value.0);
    let content_type = request
        .headers()
        .get(CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .map(str::to_owned);
    let content_length = request
        .headers()
        .get(CONTENT_LENGTH)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.parse().ok());
    let actual_path = request.uri().path().to_owned();
    let query = request.uri().query().map(str::to_owned);
    let (request, body_preview, body_preview_truncated) =
        preview_request_body(request, content_type.as_deref()).await;

    let permission = PermissionAction {
        action,
        credential: credential.clone(),
        actual_path,
        query,
        source,
        content_type,
        content_length,
        body_preview,
        body_preview_truncated: body_preview_truncated
            || content_length.is_some_and(|length| length > BODY_PREVIEW_LIMIT as u64),
    };
    if let Some(denied) = permissions.check_permission(permission).await {
        return permission_denied_response(denied);
    }
    let binding = match permissions.redaction_script(&credential).await {
        Ok(redaction_script) => crate::dto::RedactionBinding { redaction_script },
        Err(error) => return permission_denied_response(error),
    };
    let mut request = request;
    request.extensions_mut().insert(binding);
    request.extensions_mut().insert(credential);
    next.run(request).await
}

fn accepts_in_process_local_request(request: &Request) -> bool {
    #[cfg(test)]
    {
        request
            .extensions()
            .get::<InProcessLocalRequest>()
            .is_some()
    }
    #[cfg(not(test))]
    {
        let _ = request;
        false
    }
}

async fn preview_request_body(
    request: Request,
    content_type: Option<&str>,
) -> (Request, Option<String>, bool) {
    let textual = content_type.is_some_and(|value| {
        value.starts_with("text/")
            || value.contains("json")
            || value.contains("xml")
            || value.contains("x-www-form-urlencoded")
    });
    if !textual {
        return (request, None, false);
    }
    let (parts, body) = request.into_parts();
    let mut stream = body.into_data_stream();
    let mut buffered = Vec::new();
    let mut preview = Vec::new();
    let mut truncated = false;
    while !truncated {
        let Some(item) = stream.next().await else {
            break;
        };
        match item {
            Ok(bytes) => {
                let remaining = BODY_PREVIEW_LIMIT - preview.len();
                let has_bytes = !bytes.is_empty();
                preview.extend_from_slice(&bytes[..bytes.len().min(remaining)]);
                truncated |= bytes.len() > remaining;
                buffered.push(Ok::<Bytes, axum::Error>(bytes));
                if remaining == 0 && has_bytes {
                    truncated = true;
                }
            }
            Err(error) => {
                buffered.push(Err(error));
                break;
            }
        }
    }
    let body = Body::from_stream(stream::iter(buffered).chain(stream));
    let preview = String::from_utf8(preview).ok();
    (Request::from_parts(parts, body), preview, truncated)
}

fn permission_denied_response(denied: PermissionDenied) -> Response {
    let status = match denied.status {
        PermissionDeniedStatus::Unauthorized => StatusCode::UNAUTHORIZED,
        PermissionDeniedStatus::Forbidden => StatusCode::FORBIDDEN,
        PermissionDeniedStatus::Internal => StatusCode::INTERNAL_SERVER_ERROR,
    };
    (
        status,
        Json(json!({
            "ok": false,
            "error": { "code": denied.code, "message": denied.message }
        })),
    )
        .into_response()
}

#[derive(Debug, Deserialize)]
struct ReplayQuery {
    session: u64,
}

async fn assets(State(manager): State<ManagerState>) -> ApiResult {
    success(manager.assets().await?)
}

async fn replay(
    State(manager): State<ManagerState>,
    ApiQuery(query): ApiQuery<ReplayQuery>,
    Json(request): Json<ReplayRequestPayload>,
) -> ApiResult {
    success(manager.replay(query.session, request).await?)
}

async fn get_config(State(manager): State<ManagerState>) -> ApiResult {
    success(manager.config().await?)
}

async fn system_info() -> ApiResult {
    success(SystemInfo::current())
}

async fn agents_markdown(State(manager): State<ManagerState>) -> Result<Response, ApiError> {
    let markdown = manager.agents_markdown().await?;
    Ok(([(CONTENT_TYPE, "text/plain; charset=utf-8")], markdown).into_response())
}

async fn proxy_status(State(manager): State<ManagerState>) -> ApiResult {
    success(manager.proxy_status().await?)
}

async fn start_proxy(State(manager): State<ManagerState>) -> ApiResult {
    success(manager.start_proxy().await?)
}

async fn stop_proxy(State(manager): State<ManagerState>) -> ApiResult {
    success(manager.stop_proxy().await?)
}

async fn sessions(State(manager): State<ManagerState>) -> ApiResult {
    success(manager.sessions().await?)
}

async fn archived_sessions(State(manager): State<ManagerState>) -> ApiResult {
    success(manager.archived_sessions().await?)
}

async fn session_pages(State(manager): State<ManagerState>) -> ApiResult {
    success(manager.session_pages().await?)
}
#[derive(Deserialize)]
struct PageImportQuery {
    #[serde(default)]
    replace: bool,
}
async fn import_session_page(
    State(manager): State<ManagerState>,
    ApiQuery(query): ApiQuery<PageImportQuery>,
    bytes: bytes::Bytes,
) -> ApiResult {
    success(
        manager
            .import_session_page(bytes.to_vec(), query.replace)
            .await?,
    )
}
async fn export_session_page(
    State(manager): State<ManagerState>,
    ApiPath(id): ApiPath<String>,
) -> Result<Response, ApiError> {
    crate::session_page::valid_id(&id)?;
    Ok((
        [
            (CONTENT_TYPE, "application/zip"),
            (
                axum::http::header::CONTENT_DISPOSITION,
                &format!("attachment; filename={id}.zip"),
            ),
        ],
        manager.export_session_page(id).await?,
    )
        .into_response())
}
async fn delete_session_page(
    State(manager): State<ManagerState>,
    ApiPath(id): ApiPath<String>,
) -> ApiResult {
    manager.delete_session_page(id).await?;
    success(())
}
async fn import_bundle(
    State(manager): State<ManagerState>,
    mut multipart: axum::extract::Multipart,
) -> ApiResult {
    let mut bytes = None;
    let mut accepted = None;
    while let Some(field) = multipart
        .next_field()
        .await
        .map_err(|e| ManagerError::bad_request(e.to_string()))?
    {
        match field.name() {
            Some("file") if bytes.is_none() => {
                bytes = Some(
                    field
                        .bytes()
                        .await
                        .map_err(|e| ManagerError::bad_request(e.to_string()))?
                        .to_vec(),
                )
            }
            Some("accepted_intent_ids") if accepted.is_none() => {
                accepted = Some(
                    serde_json::from_str::<Vec<String>>(
                        &field
                            .text()
                            .await
                            .map_err(|e| ManagerError::bad_request(e.to_string()))?,
                    )
                    .map_err(|e| ManagerError::bad_request(e.to_string()))?,
                )
            }
            _ => {
                return Err(
                    ManagerError::bad_request("unexpected or duplicate import field").into(),
                );
            }
        }
    }
    success(
        manager
            .import_bundle(
                bytes.ok_or_else(|| ManagerError::bad_request("missing file"))?,
                accepted.ok_or_else(|| ManagerError::bad_request("missing accepted_intent_ids"))?,
            )
            .await?,
    )
}
async fn resolve_bundle(
    State(manager): State<ManagerState>,
    ApiPath(id): ApiPath<String>,
    ApiJson(resolutions): ApiJson<Vec<crate::bundle::Resolution>>,
) -> ApiResult {
    success(manager.resolve_bundle(id, resolutions).await?)
}

async fn replace_active_session(
    State(manager): State<ManagerState>,
    ApiJson(active): ApiJson<ActiveSession>,
) -> ApiResult {
    success(manager.replace_active_session(active).await?)
}

async fn create_session(
    State(manager): State<ManagerState>,
    ApiJson(request): ApiJson<CreateSessionRequest>,
) -> ApiResult {
    success(manager.create_session(request).await?)
}

async fn update_session(
    State(manager): State<ManagerState>,
    ApiPath(id): ApiPath<u64>,
    ApiJson(request): ApiJson<UpdateSessionRequest>,
) -> ApiResult {
    success(manager.update_session(id, request).await?)
}

async fn enable_session_share(
    State(manager): State<ManagerState>,
    Extension(shares): Extension<Arc<SessionShareService>>,
    Extension(permissions): Extension<Arc<dyn PermissionManager>>,
    Extension(credential): Extension<ManagementCredential>,
    ApiJson(request): ApiJson<EnableSessionShareRequest>,
) -> ApiResult {
    let identity = permissions
        .share_identity(&credential)
        .await
        .map_err(|error| {
            ApiError(ManagerError::new(
                ErrorCode::ShareRedactionForbidden,
                error.message,
            ))
        })?;
    success(
        shares
            .enable_for_identity(
                &manager,
                request.session_id,
                request.session_share_config,
                identity,
            )
            .await?,
    )
}

async fn list_session_shares(
    State(manager): State<ManagerState>,
    Extension(shares): Extension<Arc<SessionShareService>>,
) -> ApiResult {
    success(shares.list(&manager).await?)
}

async fn get_session_share(
    State(manager): State<ManagerState>,
    Extension(shares): Extension<Arc<SessionShareService>>,
    ApiPath(id): ApiPath<u64>,
) -> ApiResult {
    success(shares.status(&manager, id).await?)
}

async fn disable_session_share(
    State(manager): State<ManagerState>,
    Extension(shares): Extension<Arc<SessionShareService>>,
    ApiPath(id): ApiPath<u64>,
) -> ApiResult {
    success(shares.disable(&manager, id).await?)
}

async fn archive_session(
    State(manager): State<ManagerState>,
    ApiPath(id): ApiPath<u64>,
) -> ApiResult {
    success(manager.archive_session(id).await?)
}

async fn restore_session(
    State(manager): State<ManagerState>,
    ApiPath(id): ApiPath<u64>,
) -> ApiResult {
    success(manager.restore_session(id).await?)
}

async fn delete_archived_session(
    State(manager): State<ManagerState>,
    Extension(shares): Extension<Arc<SessionShareService>>,
    ApiPath(id): ApiPath<u64>,
) -> ApiResult {
    shares.delete_archived_session(&manager, id).await?;
    success(json!({}))
}

async fn log_ids(
    ReadManager(manager): ReadManager,
    ApiJson(request): ApiJson<LogIdsRequest>,
) -> ApiResult {
    success(manager.log_ids(request).await?)
}

async fn log_views(
    ReadManager(manager): ReadManager,
    ApiJson(request): ApiJson<LogViewsRequest>,
) -> ApiResult {
    success(manager.log_views(request).await?)
}

async fn upload_asset(
    State(manager): State<ManagerState>,
    ApiPath(asset_id): ApiPath<String>,
    request: Request,
) -> Result<Response, ApiError> {
    let content_type = request
        .headers()
        .get(CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .unwrap_or("application/octet-stream")
        .trim()
        .to_owned();
    let mut upload = manager.begin_asset_upload(asset_id, content_type).await?;
    let mut body = request.into_body().into_data_stream();
    while let Some(bytes) = body.next().await {
        let bytes = bytes.map_err(|error| {
            ApiError(ManagerError::new(
                ErrorCode::AssetStoreFailed,
                format!("failed to read asset upload: {error}"),
            ))
        })?;
        upload.write(&bytes).await.map_err(|error| {
            ApiError(ManagerError::new(
                ErrorCode::AssetStoreFailed,
                error.to_string(),
            ))
        })?;
    }
    let metadata = upload.finish().await.map_err(|error| {
        let error = match error {
            proxy_crab_mitm::asset::AssetError::AlreadyExists(id) => ManagerError::new(
                ErrorCode::AssetAlreadyExists,
                format!("asset {id} already exists"),
            ),
            proxy_crab_mitm::asset::AssetError::PathConflict(id) => ManagerError::new(
                ErrorCode::AssetPathConflict,
                format!("asset path conflicts with an existing file or directory: {id}"),
            ),
            other => ManagerError::new(ErrorCode::AssetStoreFailed, other.to_string()),
        };
        ApiError(error)
    })?;
    Ok((
        StatusCode::CREATED,
        Json(json!({ "ok": true, "data": metadata })),
    )
        .into_response())
}

async fn asset(
    State(manager): State<ManagerState>,
    ApiPath(asset_id): ApiPath<String>,
    ApiQuery(query): ApiQuery<AssetQuery>,
) -> Result<Response, ApiError> {
    let asset = manager.asset(asset_id).await?;
    match query.format.as_deref() {
        None => Ok(Json(json!({ "ok": true, "data": asset.metadata })).into_response()),
        Some("raw") => {
            let filename = asset
                .metadata
                .id
                .rsplit('/')
                .next()
                .expect("validated asset id has a filename");
            let file = tokio::fs::File::open(asset.path()).await.map_err(|error| {
                ApiError(ManagerError::new(
                    ErrorCode::AssetStoreFailed,
                    format!("failed to open asset: {error}"),
                ))
            })?;
            let stream = ReaderStream::new(file);
            let mut response = Response::new(Body::from_stream(stream));
            let headers = response.headers_mut();
            headers.insert(
                CONTENT_TYPE,
                HeaderValue::from_str(&asset.metadata.content_type).map_err(|error| {
                    ApiError(ManagerError::new(
                        ErrorCode::AssetStoreFailed,
                        error.to_string(),
                    ))
                })?,
            );
            headers.insert(
                CONTENT_LENGTH,
                HeaderValue::from_str(&asset.metadata.size.to_string())
                    .expect("u64 is always a valid Content-Length"),
            );
            headers.insert(
                CONTENT_DISPOSITION,
                HeaderValue::from_str(&format!("attachment; filename=\"{filename}\""))
                    .expect("validated asset filenames are safe header values"),
            );
            headers.insert(
                "x-proxycrab-asset-sha256",
                HeaderValue::from_str(&asset.metadata.sha256)
                    .expect("SHA-256 hex is a safe header value"),
            );
            Ok(response)
        }
        Some(_) => Err(ApiError(ManagerError::new(
            ErrorCode::InvalidAssetFormat,
            "asset format must be raw when present",
        ))),
    }
}

async fn log(
    ReadManager(manager): ReadManager,
    ApiPath(id): ApiPath<u64>,
    ApiQuery(query): ApiQuery<SessionQuery>,
) -> ApiResult {
    success(manager.log(query.session_id, id).await?)
}

async fn websocket_messages(
    ReadManager(manager): ReadManager,
    ApiPath(id): ApiPath<u64>,
    ApiQuery(query): ApiQuery<WebSocketQuery>,
) -> ApiResult {
    success(
        manager
            .websocket_messages(
                query.session_id,
                id,
                query.body_side()?,
                query.after_id,
                query.limit.unwrap_or(500),
            )
            .await?,
    )
}
async fn websocket_message_body(
    ReadManager(manager): ReadManager,
    ApiPath((id, message_id)): ApiPath<(u64, u32)>,
    ApiQuery(query): ApiQuery<WebSocketQuery>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    let source = manager
        .websocket_message_body(
            query.session_id,
            id,
            query.body_side()?,
            message_id,
            query.max_size.unwrap_or_else(default_body_max_size),
        )
        .await?;
    let mut response = body_response(source, &headers, query.max_size)
        .await
        .map_err(ApiError)?;
    response
        .headers_mut()
        .insert("cache-control", HeaderValue::from_static("no-store"));
    Ok(response)
}

async fn log_body(
    ReadManager(manager): ReadManager,
    ApiPath(id): ApiPath<u64>,
    ApiQuery(query): ApiQuery<BodyQuery>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    let side = parse_body_side(&query.side)?;
    validate_body_query(&query)?;
    let source = match query.execution_id {
        Some(execution_id) => {
            manager
                .interceptor_snapshot_body_source(query.session_id, id, execution_id, side)
                .await?
        }
        None => manager.log_body_source(query.session_id, id, side).await?,
    };
    body_response(source, &headers, query.max_size)
        .await
        .map_err(ApiError)
}

async fn log_interceptor_content(
    State(manager): State<ManagerState>,
    ApiPath((id, execution_id)): ApiPath<(u64, u64)>,
    ApiQuery(query): ApiQuery<SessionQuery>,
) -> Result<Response, ApiError> {
    let script = manager
        .interceptor_script_content(query.session_id, id, execution_id)
        .await?;
    Ok(interceptor_script_response(script))
}

pub(crate) fn interceptor_script_response(
    InterceptorScriptContent { hash, content }: InterceptorScriptContent,
) -> Response {
    let length = content.len();
    let mut response = Response::new(Body::from(content));
    let headers = response.headers_mut();
    headers.insert(
        CONTENT_TYPE,
        HeaderValue::from_static("text/plain; charset=utf-8"),
    );
    headers.insert(
        CONTENT_LENGTH,
        HeaderValue::from_str(&length.to_string()).expect("usize is always a valid Content-Length"),
    );
    headers.insert(
        "x-proxycrab-script-sha256",
        HeaderValue::from_str(&hash).expect("SHA-256 hex is a safe header value"),
    );
    response
}

async fn log_interceptor_snapshot(
    ReadManager(manager): ReadManager,
    ApiPath((id, execution_id)): ApiPath<(u64, u64)>,
    ApiQuery(query): ApiQuery<SessionQuery>,
) -> ApiResult {
    success(
        manager
            .interceptor_snapshot(query.session_id, id, execution_id)
            .await?,
    )
}

async fn breakpoints(
    ReadManager(manager): ReadManager,
    ApiQuery(query): ApiQuery<BreakpointQuery>,
) -> ApiResult {
    success(manager.breakpoints(query).await?)
}

async fn breakpoint(ReadManager(manager): ReadManager, ApiPath(id): ApiPath<u64>) -> ApiResult {
    success(manager.breakpoint(id).await?)
}

async fn breakpoint_body(
    ReadManager(manager): ReadManager,
    ApiPath(id): ApiPath<u64>,
    ApiQuery(query): ApiQuery<BodyQuery>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    let side = parse_body_side(&query.side)?;
    validate_body_query(&query)?;
    let source = manager.breakpoint_body_source(id, side).await?;
    body_response(source, &headers, query.max_size)
        .await
        .map_err(ApiError)
}

async fn extend_breakpoint(
    ReadManager(manager): ReadManager,
    ApiPath(id): ApiPath<u64>,
    ApiJson(request): ApiJson<ExtendBreakpointRequest>,
) -> ApiResult {
    success(manager.extend_breakpoint(id, request).await?)
}

async fn release_breakpoint(
    State(manager): State<ManagerState>,
    ApiPath(id): ApiPath<u64>,
) -> ApiResult {
    manager.release_breakpoint(id).await?;
    success(json!({}))
}

async fn execute_breakpoint_script(
    ReadManager(manager): ReadManager,
    ApiPath(id): ApiPath<u64>,
    ApiJson(request): ApiJson<ExecuteTemporaryScriptRequest>,
) -> ApiResult {
    success(manager.execute_breakpoint_script(id, request).await?)
}

async fn session_view(
    State(manager): State<ManagerState>,
    ApiQuery(query): ApiQuery<SessionQuery>,
) -> ApiResult {
    success(manager.session_view(query.session_id).await?)
}

async fn replace_session_view(
    State(manager): State<ManagerState>,
    ApiQuery(query): ApiQuery<SessionQuery>,
    ApiJson(request): ApiJson<ReplaceSessionViewRequest>,
) -> ApiResult {
    success(
        manager
            .replace_session_view(query.session_id, request)
            .await?,
    )
}

async fn replace_session_filter(
    State(manager): State<ManagerState>,
    ApiPath(id): ApiPath<u64>,
    ApiJson(request): ApiJson<crate::dto::ApplyFilterRequest>,
) -> ApiResult {
    success(manager.apply_filter(id, request, true).await?)
}

async fn session_interceptors(
    State(manager): State<ManagerState>,
    ApiQuery(query): ApiQuery<SessionQuery>,
) -> ApiResult {
    success(manager.session_interceptors(query.session_id).await?)
}

async fn replace_session_interceptors(
    State(manager): State<ManagerState>,
    ApiQuery(query): ApiQuery<SessionQuery>,
    ApiJson(request): ApiJson<ReplaceSessionInterceptorsRequest>,
) -> ApiResult {
    success(
        manager
            .replace_session_interceptors(query.session_id, request)
            .await?,
    )
}

async fn column_scripts(State(manager): State<ManagerState>) -> ApiResult {
    success(manager.column_scripts().await?)
}

async fn create_column_script(
    State(manager): State<ManagerState>,
    ApiJson(request): ApiJson<ScriptRequest>,
) -> ApiResult {
    manager.create_column_script(request).await?;
    success(json!({}))
}

async fn column_script(
    State(manager): State<ManagerState>,
    ApiPath(name): ApiPath<String>,
) -> ApiResult {
    success(manager.column_script(name).await?)
}

async fn update_column_script(
    State(manager): State<ManagerState>,
    ApiPath(name): ApiPath<String>,
    ApiJson(request): ApiJson<UpdateScriptRequest>,
) -> ApiResult {
    manager.update_column_script(name, request).await?;
    success(json!({}))
}

async fn delete_column_script(
    State(manager): State<ManagerState>,
    ApiPath(name): ApiPath<String>,
) -> ApiResult {
    manager.delete_column_script(name).await?;
    success(json!({}))
}

async fn filter_scripts(State(manager): State<ManagerState>) -> ApiResult {
    success(manager.filter_scripts().await?)
}

async fn create_filter_script(
    State(manager): State<ManagerState>,
    ApiJson(request): ApiJson<ScriptRequest>,
) -> ApiResult {
    manager.create_filter_script(request).await?;
    success(json!({}))
}

async fn filter_script(
    State(manager): State<ManagerState>,
    ApiPath(name): ApiPath<String>,
) -> ApiResult {
    success(manager.filter_script(name).await?)
}

async fn update_filter_script(
    State(manager): State<ManagerState>,
    ApiPath(name): ApiPath<String>,
    ApiJson(request): ApiJson<UpdateScriptRequest>,
) -> ApiResult {
    manager.update_filter_script(name, request).await?;
    success(json!({}))
}

async fn delete_filter_script(
    State(manager): State<ManagerState>,
    ApiPath(name): ApiPath<String>,
) -> ApiResult {
    manager.delete_filter_script(name).await?;
    success(json!({}))
}

async fn routing_scripts(State(manager): State<ManagerState>) -> ApiResult {
    success(manager.routing_scripts().await?)
}

async fn create_routing_script(
    State(manager): State<ManagerState>,
    ApiJson(request): ApiJson<ScriptRequest>,
) -> ApiResult {
    manager.create_routing_script(request).await?;
    success(json!({}))
}

async fn routing_script(
    State(manager): State<ManagerState>,
    ApiPath(name): ApiPath<String>,
) -> ApiResult {
    success(manager.routing_script(name).await?)
}

async fn update_routing_script(
    State(manager): State<ManagerState>,
    ApiPath(name): ApiPath<String>,
    ApiJson(request): ApiJson<UpdateScriptRequest>,
) -> ApiResult {
    manager.update_routing_script(name, request).await?;
    success(json!({}))
}

async fn delete_routing_script(
    State(manager): State<ManagerState>,
    ApiPath(name): ApiPath<String>,
) -> ApiResult {
    manager.delete_routing_script(name).await?;
    success(json!({}))
}

async fn routing_selection(State(manager): State<ManagerState>) -> ApiResult {
    success(manager.routing_selection().await?)
}

async fn replace_routing_selection(
    State(manager): State<ManagerState>,
    ApiJson(selection): ApiJson<RoutingSelection>,
) -> ApiResult {
    success(manager.replace_routing_selection(selection).await?)
}

#[derive(Deserialize)]
struct KindQuery {
    kind: InterceptorKind,
}

async fn interceptors(
    State(manager): State<ManagerState>,
    ApiQuery(query): ApiQuery<KindQuery>,
) -> ApiResult {
    success(manager.interceptors(query.kind).await?)
}

async fn create_interceptor(
    State(manager): State<ManagerState>,
    ApiJson(request): ApiJson<InterceptorCreateRequest>,
) -> ApiResult {
    manager.create_interceptor(request).await?;
    success(json!({}))
}

async fn interceptor(
    State(manager): State<ManagerState>,
    ApiPath((kind, name)): ApiPath<(String, String)>,
) -> ApiResult {
    let kind = parse_kind(&kind)?;
    success(manager.interceptor(kind, name).await?)
}

async fn update_interceptor(
    State(manager): State<ManagerState>,
    ApiPath((kind, name)): ApiPath<(String, String)>,
    ApiJson(request): ApiJson<InterceptorUpdateRequest>,
) -> ApiResult {
    manager
        .update_interceptor(parse_kind(&kind)?, name, request)
        .await?;
    success(json!({}))
}

async fn delete_interceptor(
    State(manager): State<ManagerState>,
    ApiPath((kind, name)): ApiPath<(String, String)>,
) -> ApiResult {
    manager.delete_interceptor(parse_kind(&kind)?, name).await?;
    success(json!({}))
}

async fn clash_subscription(State(manager): State<ManagerState>) -> ApiResult {
    success(manager.clash_subscription().await?)
}

async fn enable_clash_subscription(
    State(manager): State<ManagerState>,
    ApiJson(request): ApiJson<EnableClashSubscriptionRequest>,
) -> ApiResult {
    success(manager.enable_clash_subscription(request).await?)
}

async fn disable_clash_subscription(State(manager): State<ManagerState>) -> ApiResult {
    success(manager.disable_clash_subscription().await?)
}

async fn clash_config(State(manager): State<ManagerState>) -> ApiResult {
    success(manager.clash_config().await?)
}

async fn save_clash_config(
    State(manager): State<ManagerState>,
    ApiJson(request): ApiJson<SaveClashConfigRequest>,
) -> ApiResult {
    success(manager.save_clash_config(request).await?)
}

async fn reset_clash_config(State(manager): State<ManagerState>) -> ApiResult {
    success(manager.reset_clash_config().await?)
}

async fn download_certificate(State(manager): State<ManagerState>) -> Response {
    let mut response = match manager.certificate().await {
        Ok(certificate) => (
            [
                (CONTENT_TYPE, "application/x-x509-ca-cert"),
                (
                    CONTENT_DISPOSITION,
                    "attachment; filename=\"proxycrab-ca.crt\"",
                ),
            ],
            certificate.pem,
        )
            .into_response(),
        Err(error) => ApiError(error).into_response(),
    };
    response
        .headers_mut()
        .insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}

async fn system_logs(
    State(manager): State<ManagerState>,
    ApiQuery(query): ApiQuery<SystemLogsQuery>,
) -> ApiResult {
    success(manager.system_logs(query).await?)
}

async fn clear_system_logs(State(manager): State<ManagerState>) -> ApiResult {
    manager.clear_system_logs().await?;
    success(json!({}))
}

async fn bypass_entries(
    ReadManager(manager): ReadManager,
    ApiQuery(query): ApiQuery<BypassQuery>,
) -> ApiResult {
    success(manager.bypass_entries(query).await?)
}

async fn delete_bypass_entries(
    State(manager): State<ManagerState>,
    ApiJson(request): ApiJson<DeleteBypassRequest>,
) -> ApiResult {
    success(manager.delete_bypass_entries(request.ids).await?)
}

async fn clear_bypass_entries(State(manager): State<ManagerState>) -> ApiResult {
    success(manager.clear_bypass_entries().await?)
}

async fn not_found() -> ApiResult {
    Err(ApiError(ManagerError::not_found("api endpoint not found")))
}

fn parse_kind(kind: &str) -> Result<InterceptorKind, ApiError> {
    match kind {
        "request" => Ok(InterceptorKind::Request),
        "response" => Ok(InterceptorKind::Response),
        _ => Err(ApiError(ManagerError::bad_request(
            "interceptor kind must be request or response",
        ))),
    }
}

fn parse_body_side(side: &str) -> Result<BodySide, ApiError> {
    match side {
        "request" => Ok(BodySide::Request),
        "response" => Ok(BodySide::Response),
        _ => Err(ApiError(ManagerError::bad_request(
            "body side must be request or response",
        ))),
    }
}

fn validate_body_query(query: &BodyQuery) -> Result<(), ApiError> {
    if query.max_size == Some(0) {
        Err(ApiError(ManagerError::bad_request(
            "max_size must be greater than zero",
        )))
    } else {
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BodyResponseEncoding {
    Original,
    Gzip,
    Deflate,
    Identity,
}

#[derive(Debug)]
struct EncodingPreference {
    name: String,
    allowed: bool,
}

#[derive(Debug, Default)]
struct AcceptedEncodings {
    values: Vec<EncodingPreference>,
}

impl AcceptedEncodings {
    fn from_headers(headers: &HeaderMap) -> Self {
        let values = headers
            .get_all(ACCEPT_ENCODING)
            .iter()
            .filter_map(|value| value.to_str().ok())
            .flat_map(|value| value.split(','))
            .filter_map(parse_encoding_preference)
            .collect();
        Self { values }
    }

    fn allows(&self, name: &str) -> bool {
        if let Some(allowed) = self.explicit(name) {
            return allowed;
        }
        if name.eq_ignore_ascii_case("identity") {
            // RFC 9110 §12.5.3：未显式列出的 identity 受 `*` 约束，
            // `*;q=0` 与 `identity;q=0` 等价地禁止 identity。
            return self.explicit("*").unwrap_or(true);
        }
        self.explicit("*").unwrap_or(false)
    }

    fn explicit(&self, name: &str) -> Option<bool> {
        let mut found = false;
        let mut allowed = true;
        for value in &self.values {
            if value.name.eq_ignore_ascii_case(name) {
                found = true;
                allowed &= value.allowed;
            }
        }
        found.then_some(allowed)
    }

    fn select(&self, source: &BodySource) -> Result<BodyResponseEncoding, ManagerError> {
        let original_allowed = if source.content_encodings.is_empty() {
            self.allows("identity")
        } else {
            source
                .content_encodings
                .iter()
                .all(|encoding| self.allows(encoding))
        };
        if original_allowed {
            return Ok(BodyResponseEncoding::Original);
        }
        for (name, encoding) in [
            ("gzip", BodyResponseEncoding::Gzip),
            ("deflate", BodyResponseEncoding::Deflate),
            ("identity", BodyResponseEncoding::Identity),
        ] {
            if self.allows(name) {
                return Ok(encoding);
            }
        }
        Err(ManagerError::new(
            ErrorCode::NotAcceptableEncoding,
            "the client prohibited every available response content encoding",
        ))
    }
}

fn parse_encoding_preference(value: &str) -> Option<EncodingPreference> {
    let mut parts = value.split(';');
    let name = parts.next()?.trim();
    if !is_encoding_token(name) {
        return None;
    }
    let mut allowed = true;
    let mut quality_seen = false;
    for parameter in parts {
        let (key, value) = parameter.split_once('=')?;
        if !key.trim().eq_ignore_ascii_case("q") {
            return None;
        }
        if quality_seen {
            return None;
        }
        quality_seen = true;
        allowed = parse_quality(value.trim())?;
    }
    Some(EncodingPreference {
        name: name.to_ascii_lowercase(),
        allowed,
    })
}

fn parse_quality(value: &str) -> Option<bool> {
    let (whole, fractional) = value.split_once('.').unwrap_or((value, ""));
    if fractional.len() > 3 || !fractional.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    match whole {
        "0" => Some(fractional.bytes().any(|byte| byte != b'0')),
        "1" if fractional.bytes().all(|byte| byte == b'0') => Some(true),
        _ => None,
    }
}

fn is_encoding_token(value: &str) -> bool {
    !value.is_empty()
        && value.bytes().all(|byte| {
            byte.is_ascii_alphanumeric()
                || matches!(
                    byte,
                    b'!' | b'#'
                        | b'$'
                        | b'%'
                        | b'&'
                        | b'\''
                        | b'*'
                        | b'+'
                        | b'-'
                        | b'.'
                        | b'^'
                        | b'_'
                        | b'`'
                        | b'|'
                        | b'~'
                )
        })
}

pub type DynBodyReader = Pin<Box<dyn AsyncRead + Send>>;

/// Open a Body stream for HTTP responses or trusted host file downloads.
pub async fn body_reader(
    source: &BodySource,
    decompress: bool,
) -> Result<DynBodyReader, ManagerError> {
    let mut reader: DynBodyReader = match &source.data {
        BodySourceData::File(path) => Box::pin(
            tokio::fs::File::open(path)
                .await
                .map_err(|error| ManagerError::new(ErrorCode::BodyReadFailed, error.to_string()))?,
        ),
        BodySourceData::TemporaryFile(path) => {
            let guard = path.clone();
            let file = tokio::fs::File::open(path.as_ref())
                .await
                .map_err(|error| ManagerError::new(ErrorCode::BodyReadFailed, error.to_string()))?;
            let stream = ReaderStream::new(file).map(move |chunk| {
                let _ = &guard;
                chunk
            });
            Box::pin(StreamReader::new(stream))
        }
        BodySourceData::Bytes(bytes) => {
            let stream = stream::once({
                let bytes = Bytes::copy_from_slice(bytes);
                async move { Ok::<Bytes, io::Error>(bytes) }
            });
            Box::pin(StreamReader::new(stream))
        }
    };
    if !decompress {
        return Ok(reader);
    }
    for encoding in source.content_encodings.iter().rev() {
        let buffered = BufReader::new(reader);
        reader = match encoding.as_str() {
            "gzip" => Box::pin(GzipDecoder::new(buffered)),
            "br" => Box::pin(BrotliDecoder::new(buffered)),
            "deflate" => Box::pin(ZlibDecoder::new(buffered)),
            "zstd" => Box::pin(ZstdDecoder::new(buffered)),
            other => {
                return Err(ManagerError::new(
                    ErrorCode::BodyDecodeFailed,
                    format!("unsupported content encoding {other}"),
                ));
            }
        };
    }
    Ok(reader)
}

pub(crate) async fn body_response(
    source: BodySource,
    request_headers: &HeaderMap,
    max_size: Option<u64>,
) -> ManagerResult<Response> {
    let max_size = max_size.unwrap_or_else(default_body_max_size);
    if source.stored_size > max_size {
        return Err(ManagerError::body_too_large(source.stored_size, max_size));
    }

    let encoding = AcceptedEncodings::from_headers(request_headers).select(&source)?;
    let reader: DynBodyReader = match encoding {
        BodyResponseEncoding::Original => body_reader(&source, false).await?,
        BodyResponseEncoding::Identity => body_reader(&source, true).await?,
        BodyResponseEncoding::Gzip => {
            let reader = body_reader(&source, true).await?;
            Box::pin(GzipEncoder::new(BufReader::new(reader)))
        }
        BodyResponseEncoding::Deflate => {
            let reader = body_reader(&source, true).await?;
            Box::pin(ZlibEncoder::new(BufReader::new(reader)))
        }
    };
    let stream = ReaderStream::new(reader);
    let mut response = Response::new(Body::from_stream(stream));
    *response.status_mut() = StatusCode::OK;
    let content_type = source
        .content_type
        .as_deref()
        .and_then(|value| HeaderValue::from_str(value).ok())
        .unwrap_or_else(|| HeaderValue::from_static("application/octet-stream"));
    response.headers_mut().insert(CONTENT_TYPE, content_type);
    if encoding == BodyResponseEncoding::Original {
        response.headers_mut().insert(
            CONTENT_LENGTH,
            HeaderValue::from_str(&source.stored_size.to_string())
                .expect("u64 is always a valid Content-Length"),
        );
        if !source.content_encodings.is_empty() {
            response.headers_mut().insert(
                CONTENT_ENCODING,
                HeaderValue::from_str(&source.content_encodings.join(", ")).map_err(|error| {
                    ManagerError::new(ErrorCode::BodyReadFailed, error.to_string())
                })?,
            );
        }
    } else if let Some(value) = match encoding {
        BodyResponseEncoding::Gzip => Some(HeaderValue::from_static("gzip")),
        BodyResponseEncoding::Deflate => Some(HeaderValue::from_static("deflate")),
        BodyResponseEncoding::Original | BodyResponseEncoding::Identity => None,
    } {
        response.headers_mut().insert(CONTENT_ENCODING, value);
    }
    response
        .headers_mut()
        .insert(VARY, HeaderValue::from_static("Accept-Encoding"));
    response.headers_mut().insert(
        "x-proxycrab-body-size",
        HeaderValue::from_str(&source.stored_size.to_string())
            .expect("u64 is always a valid header value"),
    );
    Ok(response)
}

fn success(value: impl serde::Serialize) -> ApiResult {
    Ok(Json(json!({ "ok": true, "data": value })))
}

impl ErrorCode {
    /// 错误码对应的 HTTP 状态码。穷尽匹配：新增错误码必须在编译期决定状态码。
    pub fn http_status(self) -> StatusCode {
        match self {
            Self::RedactionManagementDisabled
            | Self::MessageContentHidden
            | Self::ShareRedactionForbidden
            | Self::PageNotAuthorized => StatusCode::FORBIDDEN,
            Self::MessageContentUnavailable => StatusCode::UNPROCESSABLE_ENTITY,
            Self::BadRequest | Self::InvalidAssetId | Self::InvalidAssetFormat => {
                StatusCode::BAD_REQUEST
            }
            Self::InvalidApiKey | Self::InvalidUiToken | Self::InvalidShareToken => {
                StatusCode::UNAUTHORIZED
            }
            Self::NotFound
            | Self::LogNotFound
            | Self::BodyNotFound
            | Self::AssetNotFound
            | Self::ExecutionNotFound
            | Self::SnapshotNotFound
            | Self::SnapshotBodyNotFound
            | Self::ShareSessionUnavailable => StatusCode::NOT_FOUND,
            Self::Conflict
            | Self::ProxyRunning
            | Self::ProxyNotRunning
            | Self::SessionInUse
            | Self::AssetAlreadyExists
            | Self::AssetPathConflict => StatusCode::CONFLICT,
            Self::BodyTooLarge => StatusCode::PAYLOAD_TOO_LARGE,
            Self::BodyDecodeFailed => StatusCode::UNPROCESSABLE_ENTITY,
            Self::NotAcceptableEncoding => StatusCode::NOT_ACCEPTABLE,
            Self::InternalError
            | Self::BodyReadFailed
            | Self::AssetStoreFailed
            | Self::ReplayFailed
            | Self::RedactionFailed => StatusCode::INTERNAL_SERVER_ERROR,
        }
    }
}

struct ApiError(ManagerError);

impl From<ManagerError> for ApiError {
    fn from(error: ManagerError) -> Self {
        Self(error)
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let varies_on_accept_encoding = self.0.code == ErrorCode::NotAcceptableEncoding;
        let status = self.0.code.http_status();
        let mut response = (
            status,
            Json(json!({
                "ok": false,
                "error": self.0
            })),
        )
            .into_response();
        if varies_on_accept_encoding {
            response
                .headers_mut()
                .insert(VARY, HeaderValue::from_static("Accept-Encoding"));
        }
        response
    }
}

async fn redaction_scripts(State(manager): State<ManagerState>) -> ApiResult {
    success(manager.redaction_scripts().await?)
}

async fn create_redaction_script(
    State(manager): State<ManagerState>,
    ApiJson(request): ApiJson<ScriptRequest>,
) -> ApiResult {
    manager.create_redaction_script(request).await?;
    success(json!({}))
}

async fn redaction_script(
    State(manager): State<ManagerState>,
    ApiPath(name): ApiPath<String>,
) -> ApiResult {
    success(manager.redaction_script(name).await?)
}

async fn update_redaction_script(
    State(manager): State<ManagerState>,
    ApiPath(name): ApiPath<String>,
    ApiJson(request): ApiJson<UpdateScriptRequest>,
) -> ApiResult {
    manager.update_redaction_script(name, request).await?;
    success(json!({}))
}

async fn delete_redaction_script(
    State(manager): State<ManagerState>,
    ApiPath(name): ApiPath<String>,
) -> ApiResult {
    manager.delete_redaction_script(name).await?;
    success(json!({}))
}
