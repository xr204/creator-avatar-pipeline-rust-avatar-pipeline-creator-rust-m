#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PipelineError {
    MissingApiKey,
    InvalidInput(&'static str),
    Infrai(String),
    Transport(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AvatarPlan {
    pub aspect: String,
    pub width: u32,
    pub height: u32,
    pub format: String,
}

pub fn plan_avatar(width: u32, height: u32) -> Result<AvatarPlan, PipelineError> {
    if width == 0 || height == 0 {
        return Err(PipelineError::InvalidInput(
            "avatar dimensions must be positive",
        ));
    }
    let edge = width.min(height);
    Ok(AvatarPlan {
        aspect: "1:1".to_string(),
        width: edge.min(512),
        height: edge.min(512),
        format: "webp".to_string(),
    })
}

pub struct InfraiClient {
    key: String,
    base_url: String,
}

impl InfraiClient {
    pub fn from_env() -> Result<Self, PipelineError> {
        let key = std::env::var("INFRAI_API_KEY").map_err(|_| PipelineError::MissingApiKey)?;
        Ok(Self {
            key,
            base_url: "https://api.infrai.cc/v1".to_string(),
        })
    }

    pub async fn process_avatar(
        &self,
        user_id: &str,
        filename: &str,
        image: &str,
    ) -> Result<String, PipelineError> {
        let plan = plan_avatar(1200, 1200)?;
        let upload = self.request(
            "POST",
            "/image/upload",
            &serde_json::json!({
                "file": image, "filename": filename
            }),
        )?;
        let cropped = self.request(
            "POST",
            "/image/smart_crop",
            &serde_json::json!({
                "image": image_reference(&upload)?, "aspect": plan.aspect
            }),
        )?;
        let resized = self.request(
            "POST",
            "/image/resize",
            &serde_json::json!({
                "image": image_reference(&cropped)?, "width": plan.width,
                "height": plan.height, "fit": "cover", "enlarge": false,
                "format": plan.format, "store": true
            }),
        )?;
        let avatar = image_reference(&resized)?;
        let mut url = reqwest::Url::parse(&format!("{}/auth/user/update/", self.base_url))
            .map_err(|e| PipelineError::Transport(e.to_string()))?;
        url.path_segments_mut()
            .map_err(|_| PipelineError::InvalidInput("invalid base URL"))?
            .pop_if_empty()
            .push(user_id);
        self.request(
            "PATCH",
            url.as_str(),
            &serde_json::json!({
                "user_id": user_id, "metadata": { "avatar": avatar }
            }),
        )?;
        Ok(avatar)
    }

    fn request(
        &self,
        method: &str,
        path: &str,
        body: &serde_json::Value,
    ) -> Result<serde_json::Value, PipelineError> {
        let url = if path.starts_with("https://") || path.starts_with("http://") {
            path.to_string()
        } else {
            format!("{}{}", self.base_url, path)
        };
        let client = reqwest::blocking::Client::builder()
            .timeout(std::time::Duration::from_secs(60))
            .build()
            .map_err(|e| PipelineError::Transport(e.to_string()))?;
        let response = client
            .request(
                method
                    .parse()
                    .map_err(|_| PipelineError::InvalidInput("invalid HTTP method"))?,
                &url,
            )
            .bearer_auth(&self.key)
            .json(body)
            .send()
            .map_err(|e| PipelineError::Transport(e.to_string()))?;
        let status = response.status();
        let text = response
            .text()
            .map_err(|e| PipelineError::Transport(e.to_string()))?;
        let data = decode_envelope(&text)?;
        if !status.is_success() {
            return Err(PipelineError::Infrai(format!("HTTP {status}: {text}")));
        }
        Ok(data)
    }
}

fn decode_envelope(body: &str) -> Result<serde_json::Value, PipelineError> {
    let envelope: serde_json::Value = serde_json::from_str(body)
        .map_err(|e| PipelineError::Transport(format!("invalid response JSON: {e}: {body}")))?;
    if envelope.get("ok").and_then(|v| v.as_bool()) != Some(true) {
        return Err(PipelineError::Infrai(body.to_string()));
    }
    envelope
        .get("data")
        .cloned()
        .ok_or_else(|| PipelineError::Transport("response missing data".into()))
}

fn image_reference(data: &serde_json::Value) -> Result<String, PipelineError> {
    data.as_str()
        .or_else(|| data.get("url").and_then(|v| v.as_str()))
        .or_else(|| data.get("id").and_then(|v| v.as_str()))
        .map(str::to_owned)
        .ok_or_else(|| {
            PipelineError::Transport(format!("image response missing reference: {data}"))
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn live_transport_sends_contract_requests() {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            for (method, path, reply) in [
                ("POST", "/v1/image/upload", r#"{"id":"uploaded"}"#),
                (
                    "POST",
                    "/v1/image/smart_crop",
                    r#"{"url":"https://example.test/crop"}"#,
                ),
                (
                    "POST",
                    "/v1/image/resize",
                    r#"{"url":"https://example.test/resized"}"#,
                ),
                (
                    "PATCH",
                    "/v1/auth/user/update/test-user",
                    r#"{"id":"test-user"}"#,
                ),
            ] {
                let (mut stream, _) = listener.accept().unwrap();
                stream
                    .set_read_timeout(Some(std::time::Duration::from_secs(5)))
                    .unwrap();
                let mut bytes = Vec::new();
                let (headers_end, length) = loop {
                    let mut buf = [0; 4096];
                    let n = stream.read(&mut buf).unwrap();
                    assert!(n > 0);
                    bytes.extend_from_slice(&buf[..n]);
                    if let Some(end) = bytes.windows(4).position(|w| w == b"\r\n\r\n") {
                        let headers = String::from_utf8_lossy(&bytes[..end]).to_lowercase();
                        let length: usize = headers
                            .lines()
                            .find_map(|line| line.strip_prefix("content-length: "))
                            .unwrap()
                            .parse()
                            .unwrap();
                        break (end + 4, length);
                    }
                };
                while bytes.len() < headers_end + length {
                    let mut buf = [0; 4096];
                    let n = stream.read(&mut buf).unwrap();
                    assert!(n > 0);
                    bytes.extend_from_slice(&buf[..n]);
                }
                let headers = String::from_utf8_lossy(&bytes[..headers_end]);
                assert!(headers.starts_with(&format!("{method} {path} HTTP/1.1")));
                assert!(headers
                    .to_lowercase()
                    .contains("authorization: bearer test-key"));
                let body: serde_json::Value =
                    serde_json::from_slice(&bytes[headers_end..]).unwrap();
                if method == "PATCH" {
                    assert_eq!(
                        body,
                        serde_json::json!({"user_id":"test-user", "metadata":{"avatar":"https://example.test/resized"}})
                    );
                } else if path.ends_with("smart_crop") {
                    assert_eq!(body["image"], "uploaded");
                } else if path.ends_with("resize") {
                    assert_eq!(body["image"], "https://example.test/crop");
                }
                let response = format!(r#"{{"ok":true,"data":{reply}}}"#);
                write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    response.len(),
                    response
                )
                .unwrap();
            }
        });
        let client = InfraiClient {
            key: "test-key".into(),
            base_url: format!("http://{address}/v1"),
        };
        let mut future =
            std::pin::pin!(client.process_avatar("test-user", "avatar.png", "base64-data"));
        struct Noop;
        impl std::task::Wake for Noop {
            fn wake(self: std::sync::Arc<Self>) {}
        }
        let waker = std::task::Waker::from(std::sync::Arc::new(Noop));
        let mut context = std::task::Context::from_waker(&waker);
        assert_eq!(
            std::future::Future::poll(future.as_mut(), &mut context),
            std::task::Poll::Ready(Ok("https://example.test/resized".into()))
        );
        server.join().unwrap();
    }

    #[test]
    fn envelopes_preserve_data_and_reject_api_errors() {
        let data =
            decode_envelope(r#"{"ok":true,"data":{"url":"https://example.test/avatar.webp"}}"#)
                .unwrap();
        assert_eq!(
            image_reference(&data).unwrap(),
            "https://example.test/avatar.webp"
        );
        assert!(matches!(
            decode_envelope(r#"{"ok":false,"error":{"code":"NOT_FOUND"}}"#),
            Err(PipelineError::Infrai(_))
        ));
        assert!(decode_envelope("not json").is_err());
    }

    #[test]
    fn square_avatar_is_capped_and_written_as_webp() {
        let plan = plan_avatar(1200, 900).expect("valid dimensions");
        assert_eq!(
            plan,
            AvatarPlan {
                aspect: "1:1".into(),
                width: 512,
                height: 512,
                format: "webp".into()
            }
        );
    }
}
