use super::{anthropic::anthropic_json_error, dispatch::DispatchError, json_error};
use crate::gateway::{
    effective_models, lock, model_id, peer_allowed,
    routing::{group_is_live, group_model_id},
    Gateway,
};
use axum::{
    extract::{ConnectInfo, Path, Query, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    Json,
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{collections::BTreeSet, net::SocketAddr};

#[derive(Clone, Copy)]
enum Format {
    OpenAi,
    Anthropic,
}

impl Format {
    fn for_request(headers: &HeaderMap) -> Self {
        if headers.contains_key("anthropic-version") {
            Self::Anthropic
        } else {
            Self::OpenAi
        }
    }

    fn error(self, status: StatusCode, message: &str, code: Option<&str>) -> Response {
        match self {
            Self::OpenAi => {
                let (kind, param) = if status == StatusCode::NOT_FOUND {
                    ("invalid_request_error", Some("model"))
                } else {
                    ("gateway_error", None)
                };
                json_error(status, message, kind, code, param)
            }
            Self::Anthropic => {
                let kind = match status {
                    StatusCode::UNAUTHORIZED => "authentication_error",
                    StatusCode::FORBIDDEN => "permission_error",
                    StatusCode::NOT_FOUND => "not_found_error",
                    StatusCode::BAD_REQUEST => "invalid_request_error",
                    _ => "api_error",
                };
                anthropic_json_error(status, kind, message)
            }
        }
    }
}

struct Model {
    id: String,
    owner: &'static str,
}

impl Model {
    fn json(&self, format: Format) -> Value {
        // Upstreams don't consistently provide a creation date. Use the epoch as unknown.
        match format {
            Format::OpenAi => {
                json!({"id":self.id,"object":"model","created":0,"owned_by":self.owner})
            }
            Format::Anthropic => {
                json!({"id":self.id,"type":"model","display_name":self.id,"created_at":"1970-01-01T00:00:00Z"})
            }
        }
    }
}

#[derive(Deserialize)]
pub(super) struct ListQuery {
    limit: Option<String>,
    after_id: Option<String>,
    before_id: Option<String>,
}

impl ListQuery {
    fn anthropic_page(&self, models: &[Model]) -> Result<Value, &'static str> {
        let limit = match self.limit.as_deref() {
            None => 20,
            Some(limit) => limit
                .parse::<usize>()
                .ok()
                .filter(|n| (1..=1000).contains(n))
                .ok_or("limit 须为 1 到 1000 的整数")?,
        };
        let index_of = |id: &str| {
            models
                .iter()
                .position(|model| model.id == id)
                .ok_or("分页游标不在模型清单中")
        };
        let (start, end, has_more) = match (self.after_id.as_deref(), self.before_id.as_deref()) {
            (Some(_), Some(_)) => return Err("after_id 与 before_id 只能填写一个"),
            (None, Some(id)) => {
                let end = index_of(id)?;
                let start = end.saturating_sub(limit);
                (start, end, start > 0)
            }
            (after, None) => {
                let start = after
                    .map(index_of)
                    .transpose()?
                    .map_or(0, |index| index + 1);
                let end = (start + limit).min(models.len());
                (start, end, end < models.len())
            }
        };
        let page = &models[start..end];
        Ok(json!({
            "data":page.iter().map(|model| model.json(Format::Anthropic)).collect::<Vec<_>>(),
            "first_id":page.first().map(|model| &model.id), "last_id":page.last().map(|model| &model.id),
            "has_more":has_more,
        }))
    }
}

async fn read_catalog(
    g: &Gateway,
    peer: SocketAddr,
    headers: &HeaderMap,
    format: Format,
) -> Result<Vec<Model>, Response> {
    let settings = g.access_settings();
    if !peer_allowed(peer, &settings) {
        return Err(format.error(StatusCode::FORBIDDEN, "仅允许本机或局域网访问", None));
    }
    if !g.is_authorized(headers, &settings).await {
        return Err(format.error(StatusCode::UNAUTHORIZED, "网关密钥无效", None));
    }
    let live = g.live_channels().map_err(|detail| {
        let error = DispatchError::vault(detail);
        format.error(error.status, &error.message, error.code.as_deref())
    })?;
    let mut catalog = Vec::new();
    let mut seen = BTreeSet::new();
    let mut insert = |id: String, owner| {
        if seen.insert(id.clone()) {
            catalog.push(Model { id, owner });
        }
    };
    for channel in &live {
        for id in effective_models(channel) {
            insert(model_id(channel, &id), channel.kind().as_str());
        }
    }
    for group in &lock(&g.inner).settings.groups {
        if group_is_live(group, &live) {
            insert(group_model_id(&group.id), "routing_group");
        }
    }
    Ok(catalog)
}

pub(super) async fn list_models(
    State(g): State<Gateway>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Query(query): Query<ListQuery>,
) -> Response {
    let format = Format::for_request(&headers);
    let models = match read_catalog(&g, peer, &headers, format).await {
        Ok(models) => models,
        Err(error) => return error,
    };
    match format {
        Format::OpenAi => Json(json!({"object":"list","data":models.iter().map(|model| model.json(format)).collect::<Vec<_>>()})).into_response(),
        Format::Anthropic => match query.anthropic_page(&models) {
            Ok(page) => Json(page).into_response(),
            Err(message) => format.error(StatusCode::BAD_REQUEST, message, None),
        },
    }
}

pub(super) async fn get_model(
    State(g): State<Gateway>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Response {
    let format = Format::for_request(&headers);
    let models = match read_catalog(&g, peer, &headers, format).await {
        Ok(models) => models,
        Err(error) => return error,
    };
    match models.iter().find(|model| model.id == id) {
        Some(model) => Json(model.json(format)).into_response(),
        None => format.error(
            StatusCode::NOT_FOUND,
            "模型不存在或已下架",
            Some("model_not_found"),
        ),
    }
}
