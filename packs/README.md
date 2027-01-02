# 单独发布的 I.P. 包

桌面版的安装包里不带任何岗位和团队上下文（[规格](../docs/ip/desktop.md) 2.1）。这里是我们自己做的几个 I.P. 包的源文件，打成 `.ipctx` 以后单独发布，用户下载后从 App 的“导入 I.P. 包”导入。

| 目录 | 包 | 岗位 | 要接的外部工具 |
| --- | --- | --- | --- |
| `office/` | 办公 | 协调员、文档写作、数据整理 | 没有 |
| `macro/` | 宏观研究 | 协调员、宏观研究员、文档写作、数据整理；每周宏观周报（导入后停着） | `macro`，可以用本仓库的 [`macro-mcp`](../macro-mcp/README.md) |
| `math/` | 初中数学 | 协调员、数学老师 | 没有 |

三个包可以都导入。协调员、文档写作、数据整理在几个包里写得一样，后导入的会显示“没有变化”。每个包的 `context/teams.yaml` 都把包里的岗位归入 `default` 团队，单独导入或按任意顺序组合导入后，岗位记忆自动提议都会提交到 `team:default` 审核队列，批准后同队岗位即可共享。

## 打包

```sh
cd rust && cargo build --release -p ip-cli && cd ..
packs/build.sh /tmp/packs      # 写出 office.ipctx、macro.ipctx、math.ipctx；要 git，不要数据库
```

## 改的时候

- 每个目录是一份 `ip.yaml`（只写岗位、员工、路由和定时任务）和一个 `context/`（团队上下文，含 `teams.yaml`）。模型写 `glm-5.4`；用户没配这个端点时，用他在 App 里选的默认模型。
- `context/teams.yaml` 列出本包全部岗位并统一归入 `default` 团队，新增岗位或新包时保持一致，避免不同导入顺序把共享岗位拆到不同团队。
- 岗位要的外部工具只写名字、用途和说明的链接，命令、地址、密钥都不进包。`mcp_servers` 里的地址只用来生成这份声明，不会被导出。
- `build.sh` 里每个包的来源 id 发布以后不能改，改了用户再导入新版时认不出是同一个来源。
- 条目的 `id` 也不能改：再导一次时按 id 找到上次那条，内容变了才更新。
- 几个包里都有的岗位和条目要一起改，不然先后导入会互相冲突。测试 `published_packs_import_side_by_side` 会检查。

## 后续岗位

模型后训练、公司法务、AI 基础设施、财务的[示例说明](../rust/ip.example.yaml)已区分 Unix 和 Windows PowerShell 5.1（[#265](https://github.com/GgMacroFinance-dotcom/Intelligent-Position-release/issues/265)）。这四个岗位还没有单独发包。做包时沿用相应说明，在无 Python 的 Windows 环境用真模型验收。不要把评测脚本、样例或标准答案放进包和桌面安装程序。
