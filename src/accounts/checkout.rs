use super::{Connection, OptionalExtension, Result, db_error, params};
use serde_json::Value;

fn config(key: &str) -> Result<String> {
    std::env::var(key)
        .ok()
        .filter(|s| !s.trim().is_empty() && !s.contains(['\n', '\r']))
        .ok_or_else(|| "服务端未配置支付".into())
}

pub(super) fn configured() -> bool {
    config("GXBOARD_STRIPE_SECRET").is_ok()
        && config("GXBOARD_STRIPE_PRICE").is_ok()
        && config("GXBOARD_CHECKOUT_RETURN")
            .is_ok_and(|s| url::Url::parse(&s).is_ok_and(|u| u.scheme() == "https"))
}

fn stripe(id: &str, body: &str) -> Result<Value> {
    let key = config("GXBOARD_STRIPE_SECRET")?;
    let mut url = "https://api.stripe.com/v1/checkout/sessions".to_string();
    if !id.is_empty() {
        if !id.starts_with("cs_") || !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
            return Err("订单格式无效".into());
        }
        url.push('/');
        url.push_str(id);
    }
    let res = crate::net::request_bytes(
        if id.is_empty() { "POST" } else { "GET" },
        &url,
        &format!("Authorization: Bearer {key}\nContent-Type: application/x-www-form-urlencoded"),
        body.as_bytes(),
        20,
        false,
    );
    if res.error.is_some() || res.status != Some(200) {
        return Err("无法连接收银台，请检查服务端支付配置".into());
    }
    serde_json::from_str(&res.body).map_err(|_| "收银台响应格式无效".into())
}

fn pending(db: &Connection, name: &str) -> Result<Option<(String, String, i64)>> {
    db.query_row("SELECT id,url,created FROM orders WHERE name=?1 AND redeemed=0 ORDER BY created DESC LIMIT 1",
        [name],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))).optional().map_err(db_error)
}
pub(super) fn start(db: &mut Connection, name: &str, now: i64) -> Result<String> {
    if let Some((id, url, created)) = pending(db, name)? {
        if now < created + 30 {
            return Ok(url);
        }
        let session = stripe(&id, "")?;
        if session["status"] == "open" {
            return Ok(url);
        }
        if session["status"] != "expired" {
            return Err("已有订单，请点击核对付款".into());
        }
        db.execute(
            "UPDATE orders SET redeemed=-1,url='' WHERE id=? AND redeemed=0",
            [&id],
        )
        .map_err(db_error)?;
    }
    let price = config("GXBOARD_STRIPE_PRICE")?;
    let success = config("GXBOARD_CHECKOUT_RETURN")?;
    let body = url::form_urlencoded::Serializer::new(String::new())
        .append_pair("mode", "payment")
        .append_pair("success_url", &success)
        .append_pair("line_items[0][price]", &price)
        .append_pair("line_items[0][quantity]", "1")
        .finish();
    let session = stripe("", &body)?;
    let id = session["id"].as_str().ok_or("收银台创建订单失败")?;
    let url = session["url"]
        .as_str()
        .filter(|s| s.starts_with("https://checkout.stripe.com/"))
        .ok_or("收银台地址无效")?;
    db.execute(
        "INSERT INTO orders (id,name,url,created) VALUES(?1,?2,?3,?4)",
        params![id, name, url, now],
    )
    .map_err(db_error)?;
    Ok(url.into())
}
pub(super) fn verify(db: &mut Connection, name: &str, now: i64) -> Result<()> {
    let (id, _, _) = pending(db, name)?.ok_or("没有待核对的订单")?;
    let session = stripe(&id, "")?;
    apply(db, name, now, &id, &session)
}

fn apply(db: &mut Connection, name: &str, now: i64, id: &str, session: &Value) -> Result<()> {
    if session["id"] != id
        || session["mode"] != "payment"
        || session["status"] != "complete"
        || session["payment_status"] != "paid"
        || session["amount_total"].as_i64().unwrap_or_default() <= 0
    {
        return Err("尚未确认付款，请在支付完成后重试".into());
    }
    let tx = db.transaction().map_err(db_error)?;
    if tx
        .execute(
            "UPDATE orders SET redeemed=1,url='' WHERE id=?1 AND name=?2 AND redeemed=0",
            params![id, name],
        )
        .map_err(db_error)?
        != 1
    {
        return Err("无效订单或订单已入账".into());
    }
    super::extend(&tx, name, 30, now)?;
    tx.commit().map_err(db_error)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn checkout_applies_once_to_owner_only() {
        let dir = tempfile::tempdir().unwrap();
        let mut db = super::super::open(dir.path()).unwrap();
        db.execute_batch(
            "INSERT INTO users(name,salt,hash) VALUES('alex','salt','hash');
            INSERT INTO orders(id,name,url,created) VALUES('cs_test','alex','',1)",
        )
        .unwrap();
        let mut status = serde_json::json!({"id":"cs_test","mode":"payment","status":"complete","payment_status":"unpaid","amount_total":100});
        assert!(apply(&mut db, "alex", 10, "cs_test", &status).is_err());
        status["payment_status"] = "paid".into();
        assert!(apply(&mut db, "bob", 10, "cs_test", &status).is_err());
        assert!(apply(&mut db, "alex", 10, "wrong", &status).is_err());
        apply(&mut db, "alex", 10, "cs_test", &status).unwrap();
        assert!(apply(&mut db, "alex", 10, "cs_test", &status).is_err());
        assert_eq!(
            db.query_row("SELECT expires FROM users WHERE name='alex'", [], |r| r
                .get::<_, i64>(0))
                .unwrap(),
            10 + 30 * 86400
        );
    }
}
