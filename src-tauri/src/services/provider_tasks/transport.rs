//! V2 network effects. Only the reviewed template selects a destination,
//! method and authentication policy. No gateway middleware, cookies or proxy.
use super::super::provider_runtime::failure;
use super::TaskScope;
use crate::error::AppError;
use crate::models::account_provider::RequestTemplate;
use serde_json::Value;
use std::collections::BTreeMap;
use std::net::{IpAddr, SocketAddr};
use url::Url;

const RESPONSE_LIMIT: usize = 1024 * 1024;

fn invalid_request() -> AppError {
    failure("provider.request_invalid", "请求与此功能的授权模板不符。")
}
fn network() -> AppError {
    failure("provider.network", "供应商网络请求未完成。")
}
fn invalid_response() -> AppError {
    failure(
        "provider.response_invalid",
        "供应商响应超限或格式不符合声明。",
    )
}

// No Debug or serialization. This object is never a script input.
pub(super) struct HostRequest<'a> {
    pub(super) url: Url,
    method: reqwest::Method,
    pub(super) bearer: Option<&'a str>,
    scope: &'a TaskScope,
}
impl<'a> HostRequest<'a> {
    pub(super) fn build(
        scope: &'a TaskScope,
        template_id: &str,
        params: BTreeMap<String, String>,
    ) -> Result<(Self, &'a RequestTemplate), AppError> {
        let template = scope
            .feature()
            .requests
            .iter()
            .find(|r| r.id == template_id)
            .ok_or_else(invalid_request)?;
        let mut url = Url::parse(&template.origin).map_err(|_| invalid_request())?;
        url.set_path(&template.path);
        if url.scheme() != "https"
            || url.origin().ascii_serialization() != template.origin
            || url.path() != template.path
            || url.domain().is_none()
            || url.port().is_some()
        {
            return Err(invalid_request());
        }
        for (key, value) in params {
            if !template
                .params
                .get(&key)
                .is_some_and(|allowed| allowed.contains(&value))
            {
                return Err(invalid_request());
            }
            url.query_pairs_mut().append_pair(&key, &value);
        }
        let method = match (scope.feature().kind.as_str(), template.method.as_str()) {
            ("action", "POST") => reqwest::Method::POST,
            ("balance" | "models" | "usage", "GET") => reqwest::Method::GET,
            _ => return Err(invalid_request()),
        };
        let bearer = match template.auth.as_str() {
            "none" => None,
            "api_key" => Some(scope.api_key().ok_or_else(invalid_request)?),
            _ => return Err(invalid_request()),
        };
        Ok((
            Self {
                url,
                method,
                bearer,
                scope,
            },
            template,
        ))
    }
}

#[async_trait::async_trait]
pub(super) trait Transport: Send + Sync {
    async fn send(&self, request: HostRequest<'_>) -> Result<Value, AppError>;
}

pub(super) fn validate_peer(ip: IpAddr) -> Result<(), AppError> {
    // Additionally deny protocol assignments, relay/transition networks and
    // IPv6 outside global unicast. Don't reinterpret mapped IPv6 as public.
    let reserved = match ip {
        IpAddr::V4(v) => matches!(v.octets(), [192, 0, 0, _] | [192, 88, 99, _]),
        IpAddr::V6(v) => {
            let [a, b, ..] = v.segments();
            a & 0xe000 != 0x2000
                || (a == 0x2001 && b < 0x200)
                || a == 0x2002
                || (a == 0x3fff && b < 0x1000)
        }
    };
    if reserved || !super::super::plugin_middleware::is_public_ip(ip) {
        return Err(failure(
            "provider.destination_denied",
            "供应商请求仅允许公网目标。",
        ));
    }
    Ok(())
}

pub(super) fn validate_response(status: u16, bytes: usize) -> Result<(), AppError> {
    if !(200..300).contains(&status) {
        return Err(failure(
            "provider.http_error",
            "供应商未返回成功响应，不跟随跳转。",
        ));
    }
    if bytes > RESPONSE_LIMIT {
        return Err(invalid_response());
    }
    Ok(())
}

pub(super) struct DirectHttps;
#[async_trait::async_trait]
impl Transport for DirectHttps {
    async fn send(&self, request: HostRequest<'_>) -> Result<Value, AppError> {
        let host = request.url.domain().ok_or_else(invalid_request)?;
        let addresses: Vec<SocketAddr> = tokio::net::lookup_host((host, 443))
            .await
            .map_err(|_| network())?
            .collect();
        if addresses.is_empty() {
            return Err(network());
        }
        for addr in &addresses {
            validate_peer(addr.ip())?;
        }
        // One fresh client for this request only. Retain the DNS name for TLS,
        // but connect only to this checked snapshot, even if DNS later changes.
        let client = reqwest::Client::builder()
            .https_only(true)
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .retry(reqwest::retry::never())
            .resolve_to_addrs(host, &addresses)
            .timeout(super::TASK_TIMEOUT)
            .build()
            .map_err(|_| network())?;
        let mut builder = client
            .request(request.method, request.url)
            .header(reqwest::header::ACCEPT, "application/json");
        if let Some(key) = request.bearer {
            builder = builder.bearer_auth(key);
        }
        // DNS can be slow. Recheck immediately before dispatch, without holding
        // a lifecycle guard, account transaction or JS context across I/O.
        request.scope.check().await?;
        if super::super::proxy_service::proxy_configured() {
            return Err(failure(
                "provider.proxy_unsupported",
                "专属功能需要可验证的直连，不能使用应用代理。",
            ));
        }
        let response = builder.send().await.map_err(|_| network())?;
        let peer = response.remote_addr().ok_or_else(network)?;
        validate_peer(peer.ip())?;
        if !addresses.contains(&peer) {
            return Err(network());
        }
        read_json(response).await
    }
}

async fn read_json(mut response: reqwest::Response) -> Result<Value, AppError> {
    let status = response.status().as_u16();
    validate_response(
        status,
        response
            .content_length()
            .unwrap_or(0)
            .try_into()
            .map_err(|_| invalid_response())?,
    )?;
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| network())? {
        validate_response(status, bytes.len().saturating_add(chunk.len()))?;
        bytes.extend_from_slice(&chunk);
    }
    serde_json::from_slice(&bytes).map_err(|_| invalid_response())
}

/// Project scalar leaves only. `data[].id` and `data[].owner` merge at the
/// same indices. An object at a leaf never implicitly grants its children.
pub(super) fn project(
    source: &Value,
    fields: &[String],
    key: Option<&str>,
) -> Result<Value, AppError> {
    fn copy(
        src: &Value,
        dst: &mut Value,
        path: &str,
        key: Option<&str>,
        budget: &mut usize,
    ) -> Result<(), AppError> {
        *budget = budget.checked_sub(1).ok_or_else(invalid_response)?;
        if path.is_empty() {
            if src.is_object()
                || src.is_array()
                || key.is_some_and(|secret| src.as_str().is_some_and(|s| s.contains(secret)))
            {
                return Err(invalid_response());
            }
            *dst = src.clone();
            return Ok(());
        }
        let (head, rest) = path.split_once('.').unwrap_or((path, ""));
        let name = head.strip_suffix("[]").unwrap_or(head);
        let Some(child) = src.get(name) else {
            return Ok(());
        };
        if dst.is_null() {
            *dst = Value::Object(Default::default());
        }
        let out = dst
            .as_object_mut()
            .ok_or_else(invalid_response)?
            .entry(name)
            .or_insert(Value::Null);
        if head != name {
            let items = child
                .as_array()
                .filter(|a| a.len() <= 1000)
                .ok_or_else(invalid_response)?;
            if out.is_null() {
                *out = Value::Array(vec![Value::Null; items.len()]);
            }
            let array = out
                .as_array_mut()
                .filter(|a| a.len() == items.len())
                .ok_or_else(invalid_response)?;
            for (row, dest) in items.iter().zip(array) {
                copy(row, dest, rest, key, budget)?;
            }
        } else {
            copy(child, out, rest, key, budget)?;
        }
        Ok(())
    }
    let mut data = Value::Object(Default::default());
    let mut budget = 64_000;
    for field in fields {
        copy(source, &mut data, field, key, &mut budget)?;
    }
    if data.as_object().is_none_or(|o| o.is_empty())
        || serde_json::to_vec(&data)
            .map_err(|_| invalid_response())?
            .len()
            > RESPONSE_LIMIT
    {
        return Err(invalid_response());
    }
    Ok(data)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn provider_runtime_limits_chunked_responses_even_without_a_length() {
        let response = |status, parts| {
            let body = reqwest::Body::wrap_stream(futures_util::stream::iter(parts));
            let response = axum::http::Response::builder()
                .status(status)
                .body(body)
                .unwrap();
            reqwest::Response::from(response)
        };
        let ok = || {
            vec![
                Ok::<_, std::io::Error>(b"{\"amount\":".to_vec()),
                Ok(b"0}".to_vec()),
            ]
        };
        assert_eq!(
            read_json(response(200_u16, ok())).await.unwrap()["amount"],
            0
        );
        assert_eq!(
            read_json(response(307_u16, ok())).await.unwrap_err().code(),
            "provider.http_error"
        );
        let too_large = response(
            200_u16,
            vec![Ok(vec![b' '; RESPONSE_LIMIT - 1]), Ok(b"{}".to_vec())],
        );
        assert_eq!(too_large.content_length(), None);
        assert_eq!(
            read_json(too_large).await.unwrap_err().code(),
            "provider.response_invalid"
        );
    }
}
