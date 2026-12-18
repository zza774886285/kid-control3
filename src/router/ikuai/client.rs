//! 爱快 REST API 客户端（v4.0）。
//!
//! 认证用 `Authorization: Bearer <token>`；爱快默认自签证书，需要跳过校验。
//! 响应外层统一是 `{"code":0,"message":"Success","results":{...}}`，
//! 非 0 的 code 表示失败（HTTP 状态有时仍是 200 或 500，都会带 JSON body）。

use std::time::Duration;

use reqwest::Method;
use serde_json::Value;
use tracing::{debug, error};

pub struct IkuaiClient {
    http: reqwest::Client,
    base_url: String,
    token: String,
}

impl IkuaiClient {
    pub fn new(base_url: &str, token: &str) -> Self {
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(15))
            .danger_accept_invalid_certs(true)
            .no_proxy()
            .build()
            .expect("failed to build ikuai http client");
        Self {
            http,
            base_url: base_url.trim_end_matches('/').to_string(),
            token: token.to_string(),
        }
    }

    /// GET，返回 `results` 节点（无 results 时返回原始 body）。
    pub async fn get(&self, path: &str) -> Option<Value> {
        self.request(Method::GET, path, None).await
    }

    /// POST（新建），返回 `rowid` 或 `results`。
    pub async fn post(&self, path: &str, body: &Value) -> Option<Value> {
        self.request(Method::POST, path, Some(body)).await
    }

    /// PUT（按 body 里的 id 更新）。
    pub async fn put(&self, path: &str, body: &Value) -> Option<Value> {
        self.request(Method::PUT, path, Some(body)).await
    }

    /// DELETE（路径带 id）。
    pub async fn delete(&self, path: &str) -> Option<Value> {
        self.request(Method::DELETE, path, None).await
    }

    async fn request(&self, method: Method, path: &str, body: Option<&Value>) -> Option<Value> {
        let url = format!("{}/api/v4.0{}", self.base_url, path);
        let mut req = self
            .http
            .request(method.clone(), &url)
            .header("Authorization", format!("Bearer {}", self.token))
            .header("Content-Type", "application/json");
        if let Some(payload) = body {
            req = req.json(payload);
        }

        let resp = match req.send().await {
            Ok(r) => r,
            Err(e) => {
                error!("爱快 API 请求失败 {} {}: {}", method, path, e);
                return None;
            }
        };

        let raw = match resp.text().await {
            Ok(t) => t,
            Err(e) => {
                error!("爱快 API 读取响应失败 {}: {}", path, e);
                return None;
            }
        };

        let value: Value = match serde_json::from_str(&raw) {
            Ok(v) => v,
            Err(_) => {
                error!("爱快 API 返回非 JSON {}: {}", path, &raw[..200.min(raw.len())]);
                return None;
            }
        };

        let code = value.get("code").and_then(|c| c.as_i64()).unwrap_or(-1);
        if code != 0 {
            let message = value.get("message").and_then(|m| m.as_str()).unwrap_or("");
            error!("爱快 API 业务错误 {}: code={} message={}", path, code, message);
            return None;
        }

        debug!("爱快 API {} {} → ok", method, path);
        Some(value.get("results").cloned().unwrap_or(value))
    }
}

#[cfg(test)]
mod tests {
    use super::IkuaiClient;
    use std::io::{Read, Write};
    use std::net::TcpListener;

    fn serve_once(body: &'static str) -> (u16, tokio::task::JoinHandle<()>) {
        let listener = TcpListener::bind(("127.0.0.1", 0)).expect("绑定测试端口");
        let port = listener.local_addr().expect("读取端口").port();
        let handle = tokio::task::spawn_blocking(move || {
            let (mut stream, _) = listener.accept().expect("接受请求");
            let mut buf = [0_u8; 2048];
            let _ = stream.read(&mut buf);
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            stream.write_all(resp.as_bytes()).expect("写响应");
        });
        (port, handle)
    }

    #[tokio::test]
    async fn unwraps_results_node() {
        let (port, server) = serve_once(r#"{"code":0,"message":"Success","results":{"data":[{"id":1}],"total":1}}"#);
        let client = IkuaiClient::new(&format!("http://127.0.0.1:{}", port), "test-token");
        let value = client.get("/security/mac-rules").await.expect("应取到 results");
        assert_eq!(value.get("total").and_then(|v| v.as_i64()), Some(1));
        server.await.expect("等待测试服务结束");
    }

    #[tokio::test]
    async fn non_zero_code_is_failure() {
        let (port, server) = serve_once(r#"{"code":2006,"message":"写入数据失败,请检查你的配置!"}"#);
        let client = IkuaiClient::new(&format!("http://127.0.0.1:{}", port), "test-token");
        assert!(client.put("/security/mac-rules", &serde_json::json!({})).await.is_none());
        server.await.expect("等待测试服务结束");
    }
}