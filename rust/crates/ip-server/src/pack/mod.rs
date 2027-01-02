//! I.P. 包（`.ipctx`，`docs/ip/desktop.md` 第 5 节）和这台主机之间的来回：把现在的组织装进包、把包合进来。
//! 文件格式和安全检查在 `ip-pack`。

mod export;
mod http;
mod import;
mod needs;

#[cfg(test)]
mod tests;

pub use export::{
    ExportOptions, Exported, ToolNote, connect_and_list_tools, count_entries, export, listed_tools, write_file,
};
pub use http::{BackupFn, Importer};
pub(crate) use http::{Failure, admin_only, bad, check_restarted, internal, routes};
pub use import::{
    Choices, Host, Item, LocalContext, MissingPrice, Report, RoleView, State, import, preview, read_file, recover,
    remap_missing_endpoints,
};
pub(crate) use needs::{Gap, declared, gaps};

/// 这台主机当来源时的 id，第一次导出时生成，以后不变。
const SOURCE_KEY: &str = "pack.source_id";
