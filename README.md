# qingye_board

在「工具箱 → 青野投屏」打开局域网接收窗口，手机安装 [Android 客户端](packages/qingye-cast/README.md)，首次扫码配对，之后可从已配对电脑直接发起屏幕共享。也可通过 `--cast` 启动。当前支持画面投屏，帧率上限 120 FPS。

qingye_board 是用 Rust 和 GPUI 编写的 Windows 个人工作台。首页汇集最近使用与收藏的数据库、请求、服务器、工具和笔记。

在项目根目录运行 `cargo ui` 即可查看[首页与组件预览](docs/DEVELOPMENT.md#首页与组件预览)。在「工作区」查看接口请求、数据库和服务器的组合示例，在「组件库」查看单个控件，在「主题」核对配色、字体和动效。预览只使用示例数据。

[新版体验与验收](docs/UX-ACCEPTANCE.md) · [0.8.1 菜单与快捷操作](docs/RELEASE-0.8.1.md) · [0.8 笔记本与验证](docs/RELEASE-0.8.md) · [0.7 新功能与验证](docs/RELEASE-0.7.md) · [0.6 使用指南](docs/RELEASE-0.6.md) · [历史原型](GXboard.html) · [界面与动效](docs/DESIGN.md) · [资源来源](docs/ATTRIBUTION.md)

## 启动

日常开发在仓库根目录运行一次 `cargo dev`。保存 Rust 代码后会自动编译并重启开发窗口，保存 `assets/themes/*.json` 则原地刷新。开发数据保存在 `%LOCALAPPDATA%\GXboard-dev`，按 Ctrl+C 结束监听。热补丁安装和调试方法见[本地开发指南](docs/DEVELOPMENT.md)。

Cargo 包名与原有数据目录沿用旧名称。原有 0.8.1 压缩包请先解压，再运行其中的 `gxboard-0.8.1.exe`。各版本共享本地配置，切换版本前请保存工作并从托盘退出原程序。图标、插画和组件资源已经嵌入程序。使用 Rust stable MSVC 构建时，Cargo 默认生成 `target\release\gxboard-studio.exe`，可与旧版文件共存。

```powershell
cargo build --locked --release
cargo run --locked --release
```

点击工作台「新建 → SQL 练习场」，按 F5 就能查询本地示例库里六个服务的延迟和请求数。切换到「图表」比较指标，编辑 SQL 后，原结果会提示过期。重新运行，再点「存为笔记」，核对标题、来源、查询语句和数据范围后保存。

按 Ctrl+K 搜索操作、连接、工具、软件、笔记和草稿正文，用方向键选择，回车打开，Esc 返回。Ctrl+N 打开连接向导。Ctrl+1 至 Ctrl+8 依次进入工作台、数据库、服务器、接口测试、软件服务、工具箱、笔记和设置。按 Ctrl+, 也可以打开设置。

按 Ctrl+7 进入笔记本。文档库的「草稿」分组可以恢复未保存的内容。草稿暂存在 `%LOCALAPPDATA%\GXboard\note-drafts.json`，受当前 Windows 账户保护，手动同步只包含已保存的文档。在「撰写」正文输入 / 打开 Quiet.md 的块菜单，选中文字使用浮动工具栏，Ctrl+S 保存。分栏左侧可以编辑 Markdown，右侧使用 Quiet.md 阅读组件。直接修改源码会按 Markdown 重建正文，可能丢失部分格式。应用还用同一组件显示对话回答和另存的查询结果。

新版 [系统助手使用与接入指南](docs/ASSISTANT.md) 适用于源码构建的 `target\release\gxboard-studio.exe`。在「设置 → AI 助手」保存模型后，程序会检测 Function Calling 与流式响应。可用 `@` 引用资源、`/` 查找内置命令。外部模型会收到问题和相关上下文，敏感结果发送前可预览和授权。

## 主要入口

| 入口 | 可用操作 |
| --- | --- |
| 工作台 | 搜索和收藏资源，按类型筛选，配置快捷工具，打开本地 SQLite 文件，切换外观，展开 AI 侧栏 |
| 数据库 | 连接向导、URI 导入、表和字段浏览、查询标签、格式化、结果排序、脚本、图表、会话历史、多引擎表设计、主键批量修改、对象查询、CSV 导入、结果导出、Redis 表单 |
| 服务器 | SSH 与跳板机、隧道、SFTP 文件编辑、Docker、网站部署、SSL 证书、网页监控、内网穿透 |
| 接口测试 | HTTP 代理、请求预览和发送快照、集合与历史、JavaScript 前后置脚本、用例与断言、并发测试和延迟分布 |
| 软件服务 | 搜索 39 项软件，管理版本、服务、配置文件、日志和安装目录 |
| 工具箱和笔记 | AI 工具集、收藏、图床、Quiet.md 富文本编辑、Markdown 源码与分栏预览、阅读、WebDAV |
| 设置 | 外观、常规与托盘、数据库、AI 助手、更新管理、关于我们 |

## 数据与外部程序

- 设置存储在 `%LOCALAPPDATA%\GXboard\state-v8.json`。首次启动依次查找 `state-v7.json`、`state-v6.json`、`state-v5.json`、`state-v4.json`、`state.json`，首次保存时另写新版文件。旧文件保留，两版后续修改独立保存。旧版默认靛紫会迁移到墨色。密码、密钥、对话正文等字段通过 Windows DPAPI 保护。笔记、存为笔记的对话和查询结果、练习库及一般配置是本地明文。
- 默认软件安装目录为 `%LOCALAPPDATA%\GXboard\soft-services`。移除受管版本时，目录会移入同级的 `.removed`。与旧版共用安装目录时请避免同时操作同一服务。
- HTTP 请求使用 Windows 的 `curl.exe`。远程访问依赖本机 OpenSSH。数据库隧道需要已信任的主机以及密码、私钥或 SSH Agent。SQL Server 使用 Windows SqlClient，Oracle 需要 64 位 ODBC 驱动。MySQL 和 PostgreSQL 整库导出分别需要 `mysqldump.exe` 和 `pg_dump.exe`。
- AI 工具目录内置，进入目录时按需加载原版目录中的 HTTPS 图标。设置环境变量 `GXBOARD_OFFLINE=1` 可停用这部分图标下载。这个选项不影响用户主动发起的网络请求。
- WebDAV 笔记同步、图床、监控通知和模型调用需要自行配置。证书申请和续期依赖 Certbot。使用 Cloudflare 隧道时会按需获取 cloudflared。
- 左下角「个人空间」可修改称呼、注册独立账号、使用兑换码和同步笔记。自托管服务可选配 Stripe Checkout，详见 [0.7 使用指南](docs/RELEASE-0.7.md)。独立账号与 Xboard 官方账号、会员和云数据不互通。更新检查可读取 `GXBOARD_UPDATE_FEED` 指向的 HTTPS 清单，字段为 `version` 和 `url`，不自动执行下载文件。

## Cargo 工作区

在仓库根目录运行 Cargo。默认成员是桌面应用，日常运行和打包沿用上面的命令。用 `-p` 指定包名，或用 `--workspace` 选择全部成员。

| 包名 | 目录 | 职责 |
| --- | --- | --- |
| `gxboard` | `.` | 桌面应用，生成 `gxboard-studio` |
| `quiet-md-editor` | `packages/quiet-md` | Markdown 编辑与渲染 |
| `gxboard-menu-tests` | `tests/gpui` | 菜单与弹窗的虚拟窗口测试 |
| `xtask` | `tools/xtask` | 开发命令、文件监听和进程管理 |

根目录的 `Cargo.toml` 通过 `[patch.crates-io]` 统一使用 `packages/gpui` 和 `packages/gpui-component`。这两个上游源码包缺少部分上游测试资源，因此作为本地依赖参与构建，工作区测试只运行本仓库维护的测试。

新增成员时将路径加入 `workspace.members`，通过 `workspace = true` 继承共享依赖，在使用方声明额外特性。所有成员共用根目录的构建配置、`Cargo.lock` 和 `target/`。修改依赖后在根目录运行 `cargo check --workspace`，检查并一并提交锁文件变更。

## 验证与历史

```powershell
cargo fmt -p gxboard --check
cargo check --locked --all-targets
cargo test --locked
cargo test --locked -p gxboard-menu-tests
cargo check --locked --workspace --all-targets
```

使用独立测试库和回环 SSH 服务时，参考[数据库、SSH 与 SFTP 集成测试](tests/README.md)。

[原版取证记录](docs/REA-ANALYSIS.md) · [0.3.0 功能记录](docs/FUNCTIONALITY.md) · [0.4.0 对照记录](docs/REA-0.4.md) · [0.4.0 八组界面对照](docs/compare.html) · [0.5.0 验证范围](docs/RELEASE-0.5.md)
