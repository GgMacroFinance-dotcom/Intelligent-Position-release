//! 单机桌面没有总控。只有本机设置页打开时才需要采样，复用节点的 HostStatus 格式。

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use axum::{Json, Router, http::StatusCode, routing::get};

use crate::App;
use crate::host_status::{HostStatus, STATUS_EVERY_SECS, Sampler};

struct LocalStatus {
    sampler: Sampler,
    last: Option<(Instant, HostStatus)>,
}

impl LocalStatus {
    fn read(&mut self) -> HostStatus {
        if let Some((at, status)) = &self.last
            && at.elapsed() < Duration::from_secs(STATUS_EVERY_SECS)
        {
            return status.clone();
        }
        let status = self.sampler.sample(ip_core::now_ms());
        self.last = Some((Instant::now(), status.clone()));
        status
    }
}

pub(crate) fn routes(app: &App) -> Router {
    let local = Arc::new(Mutex::new(LocalStatus {
        sampler: Sampler::primed(app.disk_path()),
        last: None,
    }));
    Router::new()
        .route(
            "/host-status",
            get(move || {
                let local = Arc::clone(&local);
                async move {
                    // 数据目录可能位于慢盘，避免阻塞处理对话的异步线程。
                    tokio::task::spawn_blocking(move || {
                        let mut state = local.lock().unwrap_or_else(|e| e.into_inner());
                        Json(state.read())
                    })
                    .await
                    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)
                }
            }),
        )
        .layer(axum::middleware::from_fn_with_state(
            app.clone(),
            crate::pack::admin_only,
        ))
}

#[cfg(test)]
mod tests {
    #[tokio::test]
    async fn server_mode_does_not_expose_the_desktop_status_endpoint() {
        let server = crate::ws_tests::start(Some("admin")).await;
        let response = reqwest::Client::new()
            .get(format!("http://{}/host-status", server.addr))
            .bearer_auth("admin")
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), 404);
    }
}
