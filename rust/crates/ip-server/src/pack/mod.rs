//! I.P. 包（`.ipctx`，`docs/ip/desktop.md` 第 5 节）和这台主机之间的来回：把现在的组织装进包、把包合进来。
//! 文件格式和安全检查在 `ip-pack`。

mod export;
mod http;
mod import;

#[cfg(test)]
mod tests;

pub use export::{ExportOptions, Exported, ToolNote, connect_and_list_tools, export, listed_tools, write_file};
pub use http::{BackupFn, FillModels, Importer};
pub(crate) use http::{check_restarted, routes};
pub use import::{Choices, Host, Item, MissingPrice, Report, RoleView, State, import, preview, recover};

/// 把本机没有的端点换成默认模型（桌面版启动时做的那一步）。
pub type FillFn = dyn Fn(&mut crate::Config) + Send + Sync;

/// 这台主机当来源时的 id，第一次导出时生成，以后不变。
const SOURCE_KEY: &str = "pack.source_id";
