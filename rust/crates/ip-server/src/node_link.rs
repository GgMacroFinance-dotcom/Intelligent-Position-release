//! 节点连总控（`docs/ip/multi-node.md`，`docs/ip/m2-spec.md` D-68）：主动连总控的 `/node`，
//! 执行总控转来的请求，把自己的运行时事件推给总控；断了按 1 秒起翻倍、最多 30 秒重连，被吊销后 10 分钟试一次。
//!
//! 接口骨架，实现见 [`spawn`] 的说明（多节点第 1 步）。

use crate::App;
use crate::config::NodeConfig;

/// 节点连总控要用的东西，挂在 [`App`] 上（`app.node_link`）。
pub struct NodeLink {
    pub config: NodeConfig,
    /// 节点令牌（从 `node.token_env` 读出），不进日志。
    pub token: String,
}

impl std::fmt::Debug for NodeLink {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NodeLink")
            .field("hub_url", &self.config.hub_url)
            .field("token", &"<隐去>")
            .finish()
    }
}

/// 起连总控的后台任务，服务关闭（`app.closing`）时停下。
pub fn spawn(_app: App, _link: std::sync::Arc<NodeLink>) {}
