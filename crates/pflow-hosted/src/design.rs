//! `design_cid` in `cid`'s answer, as hosted `pflow_cid` gives it
//! (`pflow_canon`, docs/design-cid.md). Its own file, so that `cid.rs`, which
//! pflow-engine is built from, does not change with it.

use serde_json::{json, Value};

use crate::net::net_arg;

/// Hosted `pflow_cid`: [`crate::cid::run`]'s answer, with its `design_cid` for a
/// net given as itself (an answer with a `kind` is a composition's, a plan's or
/// a wrapper's). Left out when the net has no design.
pub(crate) fn cid(args: &Value) -> Result<Value, String> {
    let out = crate::cid::run(args)?;
    if out.get("kind").is_some() {
        return Ok(out);
    }
    with_design(out, args)
}

/// `{design_cid}` of a net, or `{}` when it has none: what the local server adds
/// to a CID it already holds, without sealing the net again.
pub(crate) fn only(args: &Value) -> Result<Value, String> {
    with_design(json!({}), args)
}

fn with_design(mut out: Value, args: &Value) -> Result<Value, String> {
    if let Ok(d) = pflow_canon::design(&Value::Object(net_arg(args)?)) {
        out["design_cid"] = json!(d.design_cid);
    }
    Ok(out)
}
