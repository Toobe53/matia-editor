// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! Explicit whitelist: no reflective forwarding, no commit/undo methods.
use super::{api_error, failed};
use crate::{PluginError, PluginErrorCode};
use matia_presenter::plugin_api::{DocumentApi, HostDocApi, NodeView};
use serde::Deserialize;
use serde_json::{json, Value};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Get {
    id: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Update {
    id: String,
    text: String,
}

fn view(n: NodeView) -> Value {
    json!({"id":n.id, "kind":n.kind, "text":n.text, "parent":n.parent, "index":n.index,
        "unknown":n.unknown, "props":n.props})
}

pub(super) fn dispatch(api: &mut HostDocApi<'_>, msg: &Value) -> Result<Value, PluginError> {
    let params = msg
        .get("params")
        .filter(|p| p.is_object())
        .ok_or_else(failed)?;
    if msg.as_object().map(|o| o.len()) != Some(4) {
        return Err(failed());
    }
    match msg["method"].as_str() {
        Some("doc.root") if params == &json!({}) => api.root().map(view).map_err(api_error),
        Some("doc.get") => {
            let get = Get::deserialize(params).map_err(|_| failed())?;
            Ok(api
                .get(&get.id)
                .map_err(api_error)?
                .map(view)
                .unwrap_or(Value::Null))
        }
        Some("doc.update") => {
            let update = Update::deserialize(params).map_err(|_| failed())?;
            api.update(&update.id, Some(&update.text), None)
                .map_err(api_error)?;
            Ok(Value::Null)
        }
        _ => Err(PluginError::new(
            PluginErrorCode::PermissionDenied,
            "RPC method not granted",
        )),
    }
}
