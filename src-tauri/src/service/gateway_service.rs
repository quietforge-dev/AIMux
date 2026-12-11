use std::time::{Duration, Instant};

use axum::{
    body::{Body, Bytes},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use futures_util::{Stream, StreamExt};
use serde_json::{json, Value};
use sqlx::SqlitePool;
use uuid::Uuid;

use crate::{
    config::Settings,
    dao::account_dao,
    error::AppError,
    gateway::dto,
    model::usage_record::UsageRecord,
    service::{
        account_service, model_service, scheduler_service, usage_metrics_service::UsageMetrics,
    },
    upstream::{error::response_body, first_token::FirstTokenDeadline},
    utils::time::{elapsed_millis, utc_datetime_string, utc_now_string},
};

pub async fn forward(
    pool: &SqlitePool,
    settings: &Settings,
    cache_priority: &crate::service::cache_priority_service::SharedCachePriority,
    account_metrics: &crate::service::account_metrics_service::AccountMetricsUpdater,
    body: Value,
    endpoint: &str,
    kind: &str,
    headers: HeaderMap,
) -> Result<Response, AppError> {
    let requested = dto::model(&body).map(str::to_owned);
    let reasoning_effort = dto::reasoning_effort(&body);
    let max_attempts = i64::from(scheduler_service::retry_limit(
        settings.request_retry_attempts,
    ));
    let trace_id = Uuid::new_v4().to_string();
    let mut last = (
        StatusCode::BAD_GATEWAY,
        "upstream_error".to_owned(),
        "上游请求失败".to_owned(),
    );
    for attempt in 1..=max_attempts {
        let (account, cache_ticket) = {
            let mut tracker = cache_priority.lock().await;
            let Some(account) = account_dao::pick_one(pool, requested.as_deref(), kind).await?
            else {
                break;
            };
            let ticket = tracker.begin(&account.id, settings);
            (account, ticket)
        };
        account_dao::mark_used(pool, &account.id).await?;
        // Keep the client request immutable. A model mapping belongs only to this
        // account and must not leak into a later retry with another account.
        let mut upstream_body = body.clone();
        if let Some(upstream) = account_service::mapping(&account, requested.as_deref()) {
            if let Some(object) = upstream_body.as_object_mut() {
                object.insert("model".into(), Value::String(upstream));
            }
        }
        let started = Instant::now();
        let stream_requested = upstream_body
            .get("stream")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let first_token_deadline = FirstTokenDeadline::from_start(
            started,
            Duration::from_secs(settings.first_token_timeout_seconds.max(1)),
        );
        let passthrough = crate::gateway::auth::passthrough(
            &headers,
            if kind == "anthropic" {
                &[
                    "anthropic-beta",
                    "anthropic-dangerous-direct-browser-access",
                ]
            } else {
                &["openai-beta", "idempotency-key"]
            },
        );
        let mut first_token_timeout = false;
        let response = match if stream_requested {
            match first_token_deadline
                .run(crate::upstream::client::post(
                    &account,
                    endpoint,
                    &upstream_body,
                    settings,
                    &passthrough,
                ))
                .await
            {
                Ok(result) => result,
                Err(_) => {
                    first_token_timeout = true;
                    Err(AppError::UpstreamTimeout("等待上游首字超时".into()))
                }
            }
        } else {
            crate::upstream::client::post(
                &account,
                endpoint,
                &upstream_body,
                settings,
                &passthrough,
            )
            .await
        } {
            Ok(value) => value,
            Err(error) => {
                cache_priority.lock().await.reset(cache_ticket.as_ref());
                tracing::error!(
                    trace_id = %trace_id,
                    account_id = %account.id,
                    account_name = %account.name,
                    attempt,
                    %error,
                    "网关上游请求失败"
                );
                let error_code = if first_token_timeout {
                    "first_token_timeout"
                } else if matches!(error, AppError::UpstreamTimeout(_)) {
                    "upstream_timeout"
                } else {
                    "upstream_connection_error"
                };
                last = (
                    if first_token_timeout || matches!(error, AppError::UpstreamTimeout(_)) {
                        StatusCode::GATEWAY_TIMEOUT
                    } else {
                        StatusCode::BAD_GATEWAY
                    },
                    error_code.into(),
                    error.to_string(),
                );
                record(
                    pool,
                    account_metrics,
                    &trace_id,
                    &account,
                    requested.as_deref(),
                    endpoint,
                    false,
                    false,
                    Some(last.0.as_u16() as i64),
                    Some(&last.1),
                    Some(&last.2),
                    attempt,
                    started,
                    None,
                    reasoning_effort.as_deref(),
                    None,
                )
                .await?;
                account_service::record_failure(
                    pool,
                    &account.id,
                    settings,
                    Some(&last.1),
                    Some(&last.2),
                )
                .await?;
                pause_before_retry(attempt, max_attempts, &trace_id).await;
                continue;
            }
        };
        let status = response.status();
        let content_type = response
            .headers()
            .get("content-type")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("application/json")
            .to_owned();
        if !status.is_success() {
            cache_priority.lock().await.reset(cache_ticket.as_ref());
            let bytes = response.bytes().await.unwrap_or_default();
            let message = response_body(&bytes);
            tracing::error!(
                trace_id = %trace_id,
                account_id = %account.id,
                account_name = %account.name,
                attempt,
                status_code = status.as_u16(),
                "网关上游响应失败"
            );
            last = (
                StatusCode::from_u16(status.as_u16()).unwrap_or(StatusCode::BAD_GATEWAY),
                "upstream_error".into(),
                message.clone(),
            );
            record(
                pool,
                account_metrics,
                &trace_id,
                &account,
                requested.as_deref(),
                endpoint,
                false,
                false,
                Some(status.as_u16() as i64),
                Some("upstream_error"),
                Some(&message),
                attempt,
                started,
                None,
                reasoning_effort.as_deref(),
                None,
            )
            .await?;
            account_service::record_failure(
                pool,
                &account.id,
                settings,
                Some("upstream_error"),
                Some(&message),
            )
            .await?;
            pause_before_retry(attempt, max_attempts, &trace_id).await;
            continue;
        }
        if stream_requested {
            let mut upstream = response.bytes_stream();
            let first_chunk = match wait_for_first_chunk(&mut upstream, &first_token_deadline).await
            {
                Ok(chunk) => chunk,
                Err(error) => {
                    cache_priority.lock().await.reset(cache_ticket.as_ref());
                    let error_code = error.error_code();
                    let status_code = error.status_code();
                    let message = error.message();
                    tracing::error!(
                        trace_id = %trace_id,
                        account_id = %account.id,
                        account_name = %account.name,
                        attempt,
                        error_code,
                        %message,
                        "网关上游首字读取失败"
                    );
                    last = (status_code, error_code.into(), message.clone());
                    record(
                        pool,
                        account_metrics,
                        &trace_id,
                        &account,
                        requested.as_deref(),
                        endpoint,
                        true,
                        false,
                        Some(status_code.as_u16() as i64),
                        Some(error_code),
                        Some(&message),
                        attempt,
                        started,
                        None,
                        reasoning_effort.as_deref(),
                        None,
                    )
                    .await?;
                    account_service::record_failure(
                        pool,
                        &account.id,
                        settings,
                        Some(error_code),
                        Some(&message),
                    )
                    .await?;
                    pause_before_retry(attempt, max_attempts, &trace_id).await;
                    continue;
                }
            };
            // 每条使用记录对应一次上游尝试，首字耗时必须从该次尝试开始计算。
            let first_token_ms = Some(elapsed_millis(started));
            let stream_record = UsageRecord {
                id: Uuid::new_v4().to_string(),
                trace_id: trace_id.clone(),
                started_at: started_at(started),
                ended_at: None,
                duration_ms: None,
                first_token_ms,
                account_id: Some(account.id.clone()),
                account_name: Some(account.name.clone()),
                account_type: Some(account.r#type.clone()),
                model: requested.clone(),
                reasoning_effort: reasoning_effort.clone(),
                endpoint: Some(endpoint.to_owned()),
                stream: true,
                success: false,
                status_code: Some(status.as_u16() as i64),
                error_code: None,
                error_message: None,
                input_tokens: None,
                output_tokens: None,
                total_tokens: None,
                cached_tokens: None,
                cache_rate: None,
                throughput: None,
                client_ip: None,
                attempts: attempt,
            };
            let stream_record_id = stream_record.id.clone();
            let stream_record_id =
                match super::usage_service::create(pool, stream_record, account_metrics).await {
                    Ok(_) => Some(stream_record_id),
                    Err(error) => {
                        tracing::error!(
                            trace_id = %trace_id,
                            account_id = %account.id,
                            %error,
                            "流式使用记录初始写入失败"
                        );
                        None
                    }
                };
            let pool_for_stream = pool.clone();
            let settings_for_stream = settings.clone();
            let cache_priority_for_stream = cache_priority.clone();
            let account_metrics_for_stream = account_metrics.clone();
            let account_for_stream = account.clone();
            let trace_for_stream = trace_id.clone();
            let model_for_stream = requested.clone();
            let endpoint_for_stream = endpoint.to_owned();
            let started_for_stream = started;
            let status_for_stream = status.as_u16() as i64;
            let reasoning_for_stream = reasoning_effort.clone();
            let stream_timeout =
                std::time::Duration::from_secs(settings.upstream_timeout_seconds.max(1));
            let (tx, mut rx) =
                tokio::sync::mpsc::channel::<Result<axum::body::Bytes, std::io::Error>>(16);
            tokio::spawn(async move {
                let mut captured = first_chunk.to_vec();
                let mut stream_error = None;
                let mut upstream_timed_out = false;
                let mut downstream_failed = false;
                let mut stream_complete = false;
                let sent = tokio::time::timeout(stream_timeout, tx.send(Ok(first_chunk))).await;
                if !matches!(sent, Ok(Ok(()))) {
                    downstream_failed = true;
                    stream_error = Some("下游客户端已断开或读取超时".to_owned());
                }
                if stream_error.is_none() {
                    if let Some(outcome) = dto::framed_stream_outcome(&captured) {
                        if outcome {
                            stream_complete = true;
                        } else {
                            stream_error = Some(dto::stream_failure_message(&captured));
                        }
                    }
                }
                while stream_error.is_none() && !stream_complete {
                    let next = tokio::time::timeout(stream_timeout, upstream.next()).await;
                    match next {
                        Ok(Some(Ok(chunk))) => {
                            captured.extend_from_slice(&chunk);
                            let sent =
                                tokio::time::timeout(stream_timeout, tx.send(Ok(chunk))).await;
                            if !matches!(sent, Ok(Ok(()))) {
                                downstream_failed = true;
                                stream_error = Some("下游客户端已断开或读取超时".to_owned());
                                break;
                            }
                            if let Some(outcome) = dto::framed_stream_outcome(&captured) {
                                if outcome {
                                    stream_complete = true;
                                } else {
                                    stream_error = Some(dto::stream_failure_message(&captured));
                                }
                                break;
                            }
                        }
                        Ok(Some(Err(error))) => {
                            upstream_timed_out = error.is_timeout();
                            let message = error.to_string();
                            stream_error = Some(message.clone());
                            let _ = tx.try_send(Err(std::io::Error::other(message)));
                            break;
                        }
                        Ok(None) => break,
                        Err(_) => {
                            upstream_timed_out = true;
                            let message = "上游流读取超时".to_owned();
                            stream_error = Some(message.clone());
                            let _ = tx.try_send(Err(std::io::Error::other(message)));
                            break;
                        }
                    }
                }
                if stream_error.is_none() && !stream_complete {
                    let message = "上游流在完整结束事件到达前关闭".to_owned();
                    stream_error = Some(message.clone());
                    let _ = tx.try_send(Err(std::io::Error::other(message)));
                }
                let tokens = dto::usage_from_sse(&captured);
                let success = stream_error.is_none();
                let error_message = stream_error.as_deref();
                let error_code = if success {
                    None
                } else if downstream_failed {
                    Some("client_disconnected")
                } else if upstream_timed_out {
                    Some("upstream_timeout")
                } else {
                    Some("stream_read_error")
                };
                let metrics = if let Some(id) = stream_record_id.as_deref() {
                    match super::usage_service::finish_stream(
                        &pool_for_stream,
                        id,
                        &utc_now_string(),
                        elapsed_millis(started_for_stream),
                        first_token_ms,
                        success,
                        Some(status_for_stream),
                        error_code,
                        error_message,
                        tokens,
                        &account_metrics_for_stream,
                    )
                    .await
                    {
                        Ok(metrics) => {
                            if let Some(total) = tokens.2 {
                                if let Err(error) = account_dao::add_total_tokens(
                                    &pool_for_stream,
                                    &account_for_stream.id,
                                    total,
                                )
                                .await
                                {
                                    tracing::error!(
                                        trace_id = %trace_for_stream,
                                        account_id = %account_for_stream.id,
                                        %error,
                                        "流式请求累计账号 Token 失败"
                                    );
                                }
                            }
                            Some(metrics)
                        }
                        Err(error) => {
                            tracing::error!(
                                trace_id = %trace_for_stream,
                                account_id = %account_for_stream.id,
                                %error,
                                "流式使用记录更新失败"
                            );
                            None
                        }
                    }
                } else {
                    match record(
                        &pool_for_stream,
                        &account_metrics_for_stream,
                        &trace_for_stream,
                        &account_for_stream,
                        model_for_stream.as_deref(),
                        &endpoint_for_stream,
                        true,
                        success,
                        Some(status_for_stream),
                        error_code,
                        error_message,
                        attempt,
                        started_for_stream,
                        first_token_ms,
                        reasoning_for_stream.as_deref(),
                        Some(tokens),
                    )
                    .await
                    {
                        Ok(metrics) => Some(metrics),
                        Err(error) => {
                            tracing::error!(%error, "流式使用记录写入失败");
                            None
                        }
                    }
                };
                if let Some(metrics) = metrics.filter(|_| success) {
                    if let Err(error) = cache_priority_for_stream
                        .lock()
                        .await
                        .finish_success_with_throughput(
                            &pool_for_stream,
                            &account_for_stream.id,
                            cache_ticket.as_ref(),
                            tokens.0,
                            tokens.3,
                            first_token_ms,
                            metrics.throughput,
                        )
                        .await
                    {
                        tracing::error!(account_id = %account_for_stream.id, %error, "流式请求更新策略优先级失败");
                    }
                } else {
                    cache_priority_for_stream
                        .lock()
                        .await
                        .reset(cache_ticket.as_ref());
                    if !success && !downstream_failed {
                        let _ = account_service::record_failure(
                            &pool_for_stream,
                            &account_for_stream.id,
                            &settings_for_stream,
                            error_code,
                            error_message,
                        )
                        .await;
                    }
                }
            });
            let streamed: futures_util::stream::BoxStream<
                'static,
                Result<axum::body::Bytes, std::io::Error>,
            > = async_stream::stream! {
                while let Some(item) = rx.recv().await {
                    yield item;
                }
            }
            .boxed();
            let response = Response::builder()
                .status(status)
                .header("content-type", content_type)
                .body(Body::from_stream(streamed))
                .map_err(|e| AppError::Internal(e.to_string()))?;
            return Ok(response);
        }
        let bytes = match response.bytes().await {
            Ok(bytes) => bytes,
            Err(error) => {
                cache_priority.lock().await.reset(cache_ticket.as_ref());
                let (status, code) = if error.is_timeout() {
                    (StatusCode::GATEWAY_TIMEOUT, "upstream_timeout")
                } else {
                    (StatusCode::BAD_GATEWAY, "upstream_read_error")
                };
                let message = error.to_string();
                record(
                    pool,
                    account_metrics,
                    &trace_id,
                    &account,
                    requested.as_deref(),
                    endpoint,
                    false,
                    false,
                    Some(status.as_u16() as i64),
                    Some(code),
                    Some(&message),
                    attempt,
                    started,
                    None,
                    reasoning_effort.as_deref(),
                    None,
                )
                .await?;
                account_service::record_failure(
                    pool,
                    &account.id,
                    settings,
                    Some(code),
                    Some(&message),
                )
                .await?;
                last = (status, code.into(), message);
                pause_before_retry(attempt, max_attempts, &trace_id).await;
                continue;
            }
        };
        let payload = serde_json::from_slice::<Value>(&bytes).unwrap_or(Value::Null);
        let tokens = dto::usage(&payload);
        let metrics = record(
            pool,
            account_metrics,
            &trace_id,
            &account,
            requested.as_deref(),
            endpoint,
            false,
            true,
            Some(status.as_u16() as i64),
            None,
            None,
            attempt,
            started,
            None,
            reasoning_effort.as_deref(),
            Some(tokens),
        )
        .await?;
        cache_priority
            .lock()
            .await
            .finish_success_with_throughput(
                pool,
                &account.id,
                cache_ticket.as_ref(),
                tokens.0,
                tokens.3,
                None,
                metrics.throughput,
            )
            .await?;
        return Response::builder()
            .status(status)
            .header("content-type", content_type)
            .body(Body::from(bytes))
            .map_err(|e| AppError::Internal(e.to_string()));
    }
    Ok((
        last.0,
        axum::Json(json!({"error":{"message":last.2,"type":last.1}})),
    )
        .into_response())
}

async fn pause_before_retry(attempt: i64, max_attempts: i64, trace_id: &str) {
    if attempt >= max_attempts {
        return;
    }
    tracing::info!(
        trace_id,
        attempt,
        next_attempt = attempt + 1,
        delay_seconds = 1,
        "上游失败，等待后重试"
    );
    tokio::time::sleep(Duration::from_secs(1)).await;
}

async fn record(
    pool: &SqlitePool,
    account_metrics: &crate::service::account_metrics_service::AccountMetricsUpdater,
    trace_id: &str,
    account: &crate::model::account::Account,
    model: Option<&str>,
    endpoint: &str,
    stream: bool,
    success: bool,
    status: Option<i64>,
    code: Option<&str>,
    message: Option<&str>,
    attempt: i64,
    started: Instant,
    first_token_ms: Option<i64>,
    reasoning_effort: Option<&str>,
    tokens: Option<(Option<i64>, Option<i64>, Option<i64>, Option<i64>)>,
) -> Result<UsageMetrics, AppError> {
    let (input, output, total, cached) = tokens.unwrap_or((None, None, None, None));
    let duration_ms = elapsed_millis(started);
    let ended_at = utc_now_string();
    let started_at = started_at(started);
    let record = UsageRecord {
        id: Uuid::new_v4().to_string(),
        trace_id: trace_id.into(),
        started_at,
        ended_at: Some(ended_at),
        duration_ms: Some(duration_ms),
        first_token_ms,
        account_id: Some(account.id.clone()),
        account_name: Some(account.name.clone()),
        account_type: Some(account.r#type.clone()),
        model: model.map(str::to_owned),
        reasoning_effort: reasoning_effort.map(str::to_owned),
        endpoint: Some(endpoint.into()),
        stream,
        success,
        status_code: status,
        error_code: code.map(str::to_owned),
        error_message: message.map(str::to_owned),
        input_tokens: input,
        output_tokens: output,
        total_tokens: total,
        cached_tokens: cached,
        cache_rate: None,
        throughput: None,
        client_ip: None,
        attempts: attempt,
    };
    let metrics = super::usage_service::create(pool, record, account_metrics).await?;
    if let Some(tokens) = total {
        account_dao::add_total_tokens(pool, &account.id, tokens).await?;
    }
    Ok(metrics)
}

fn started_at(started: Instant) -> String {
    utc_datetime_string(
        chrono::Utc::now()
            .checked_sub_signed(chrono::Duration::milliseconds(elapsed_millis(started)))
            .unwrap_or_else(chrono::Utc::now),
    )
}

#[derive(Debug)]
pub enum FirstChunkError {
    Timeout,
    Upstream(String),
    Ended,
}

impl FirstChunkError {
    pub fn error_code(&self) -> &'static str {
        match self {
            Self::Timeout => "first_token_timeout",
            Self::Upstream(_) => "first_token_upstream_error",
            Self::Ended => "stream_ended_before_first_token",
        }
    }

    pub fn status_code(&self) -> StatusCode {
        match self {
            Self::Timeout => StatusCode::GATEWAY_TIMEOUT,
            Self::Upstream(_) | Self::Ended => StatusCode::BAD_GATEWAY,
        }
    }

    pub fn message(&self) -> String {
        match self {
            Self::Timeout => "等待上游首字超时".to_owned(),
            Self::Upstream(error) => format!("上游首字读取失败：{error}"),
            Self::Ended => "上游流在首字前结束".to_owned(),
        }
    }
}

pub async fn wait_for_first_chunk<S, E>(
    upstream: &mut S,
    deadline: &FirstTokenDeadline,
) -> Result<Bytes, FirstChunkError>
where
    S: Stream<Item = Result<Bytes, E>> + Unpin,
    E: std::fmt::Display,
{
    loop {
        match deadline.next(upstream).await {
            Ok(Some(Ok(chunk))) if chunk.is_empty() => continue,
            Ok(Some(Ok(chunk))) => return Ok(chunk),
            Ok(Some(Err(error))) => return Err(FirstChunkError::Upstream(error.to_string())),
            Ok(None) => return Err(FirstChunkError::Ended),
            Err(_) => return Err(FirstChunkError::Timeout),
        }
    }
}

#[cfg(test)]
mod first_chunk_tests {
    use super::*;

    #[tokio::test]
    async fn responses_preserves_split_terminal_event_and_rejects_truncated_eof() {
        use axum::{body::to_bytes, response::IntoResponse, routing::post, Json, Router};
        async fn upstream(Json(body): Json<Value>) -> axum::response::Response {
            let truncated = body["input"] == "truncated";
            let stream = async_stream::stream! {
                yield Ok::<_, std::io::Error>(axum::body::Bytes::from_static(
                    b"event: response.completed\ndata: {\"type\":\"response.completed\",\"response\":{\"usage\":{\"input_tokens\":10,\"output_tokens\":1}}}"
                ));
                tokio::time::sleep(std::time::Duration::from_millis(30)).await;
                if !truncated {
                    yield Ok(axum::body::Bytes::from_static(b"\n\n"));
                }
            };
            (
                [("content-type", "text/event-stream")],
                Body::from_stream(stream),
            )
                .into_response()
        }
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let upstream_task = tokio::spawn(async move {
            axum::serve(
                listener,
                Router::new().route("/v1/responses", post(upstream)),
            )
            .await
            .unwrap();
        });
        let pool = sqlx::sqlite::SqlitePoolOptions::new()
            .max_connections(1)
            .connect("sqlite::memory:")
            .await
            .unwrap();
        sqlx::migrate!("./migrations").run(&pool).await.unwrap();
        let settings = Settings {
            upstream_proxy_enabled: false,
            ..Settings::default()
        };
        let cache = std::sync::Arc::new(tokio::sync::Mutex::new(
            crate::service::cache_priority_service::CachePriorityTracker::new(&settings),
        ));
        account_dao::create(&pool, serde_json::from_value(json!({
            "name":"fixture", "type":"openai", "base_url":format!("{origin}/v1"), "api_key":"fake-key"
        })).unwrap()).await.unwrap();
        for input in ["complete", "truncated"] {
            let response = forward(
                &pool,
                &settings,
                &cache,
                &Default::default(),
                json!({"model":"same-model","input":input,"stream":true}),
                "/v1/responses",
                "openai",
                HeaderMap::new(),
            )
            .await
            .unwrap();
            assert_eq!(response.status(), StatusCode::OK);
            let body = to_bytes(response.into_body(), usize::MAX).await;
            if input == "complete" {
                assert!(body.unwrap().ends_with(b"\n\n"));
            } else {
                assert!(
                    body.is_err(),
                    "truncated upstream must not become clean EOF"
                );
            }
        }
        let (rows, _) =
            crate::dao::usage_dao::list(&pool, 0, 20, None, None, None, None, None, None)
                .await
                .unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows.iter().filter(|r| r.success).count(), 1);
        assert_eq!(
            rows.iter()
                .filter(|r| r.error_code.as_deref() == Some("stream_read_error"))
                .count(),
            1
        );
        upstream_task.abort();
    }

    #[tokio::test]
    async fn expired_request_deadline_rejects_an_already_available_chunk() {
        let mut upstream = futures_util::stream::iter([Ok::<_, &'static str>(Bytes::from_static(
            b"data: first token",
        ))]);
        let deadline = FirstTokenDeadline::from_start(
            Instant::now() - Duration::from_millis(1),
            Duration::ZERO,
        );

        assert!(matches!(
            wait_for_first_chunk(&mut upstream, &deadline).await,
            Err(FirstChunkError::Timeout)
        ));
    }

    #[tokio::test]
    async fn first_nonempty_chunk_before_deadline_is_returned() {
        let expected = Bytes::from_static(b"data: first token");
        let mut upstream =
            futures_util::stream::iter([Ok::<_, &'static str>(Bytes::new()), Ok(expected.clone())]);

        let deadline = FirstTokenDeadline::from_start(Instant::now(), Duration::from_secs(1));
        let result = wait_for_first_chunk(&mut upstream, &deadline).await;

        assert_eq!(result.unwrap(), expected);
    }
}

pub async fn models(pool: &SqlitePool, kind: &str) -> Result<Value, AppError> {
    let items = model_service::list(pool, Some(kind)).await?;
    Ok(
        json!({"object":"list","data":items.into_iter().map(|model|json!({"id":model.name,"object":"model","owned_by":"aimux"})).collect::<Vec<_>>() }),
    )
}
