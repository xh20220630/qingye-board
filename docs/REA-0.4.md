# Xboard 2.3.2 与 GXboard 0.4.0 对照记录

[打开八组实机截图](compare.html) · [启动和依赖](../README.md) · [原始取证记录](REA-ANALYSIS.md)

对照基准是本机 Windows 上运行的 Xboard 2.3.2。复查时先读取安装包版本和既有前端提取目录，再核对原版窗口的层级、状态和交互。GXboard 用 Rust 实现逻辑与界面，保留独立产品名和数据目录。现在能对照七个主页面与新建向导，仍有视觉和功能差异。

## 取证范围

| 编号 | 来源、方法与可核查标识 | 适用范围 |
| --- | --- | --- |
| E1 | REA `inspect_pe_resources`，`D:\app\Xboard\x-board.exe`，56,335,360 字节，SHA-256 `3e54e9397a714401ba53dffdb6d203a11e458f5f06177569efbaa303c05e8735`。证据 `ev_07132e719851484ccb84dab479fa24ec1012596de5af2537074b6dab075a9e2a` | 直接证据，版本与文件身份可信度高。版本另与原版窗口核对 |
| E2 | REA `analyze_javascript_application`，`D:\deepseek_home\xboard-rea\extracted_frontend\assets`，目录摘要 `8e1ebc6201726d770be83c65be5eeb3f358e03c27cb30d291db556920faca95a`。父证据 `ev_16eb0c30fe11bad3e4cdd0f8bf7dc8367210949b828623a0fff0abadc5a59f13`，摘要 `ev_c783a228786940313079a54fd27e9314aa6fdb3316816d75ded3723add9f3cca` | 323 个 JavaScript 文件解析成功，0 个解析失败，访问 5,129,543 个语法树节点，4,374 条分析结果。部分大文件的语义分析受资源限制，包括 ApiView、CloudNotes 和 Combination。可直接核实文字和事件绑定，复杂行为推断可信度中等 |
| E3 | [早期 DOM、软件目录和运行窗口记录](REA-ANALYSIS.md)及同一目录的 CSS、SVG | 尺寸、色值、控件顺序、资源和清单，默认亮色窗口可信度高 |
| E4 | [本次原版与隔离运行的 GXboard 窗口截图](screenshots/0.4/) | 同一台机器下的八组画面。Xboard 截图为 1282 × 832，GXboard 为 1282 × 833，包含窗口边框。对照页顶端对齐，原版保留实际高度。未记录原版抓包内容 |
| E5 | [GXboard 代码](../src/app/)、本地测试和隔离运行 | 说明本地实现和测过的路径。外部服务的可用性、服务端语义、其他 DPI 下的像素差异仍需分别验证 |

## 复查问题

| 问题 | 结论与证据 | 状态 |
| --- | --- | --- |
| 当前比对的是哪个版本？ | E1、E4 确认本机 Xboard 2.3.2。GXboard 0.4.0 保留自己的名称 | 已确认 |
| 首页和工作台如何切换？ | E2、E3、E4。首页左栏宽 324，右侧助手常规宽 420。连接卡片单击选中，双击打开工作台，右键弹出操作菜单。底部提示每 4.2 秒轮换，悬停暂停 | 已确认主要入口 |
| 如何新建和管理连接？ | E2、E4、E5。向导宽 712，分 8 类数据库和 5 类服务器入口。数据库按类型配置。打开连接与持续保持活动会话是不同状态，当前状态主要反映工作台是否已打开 | 部分确认 |
| 软件和工具的数字从何而来？ | E2、E3、E4。39 项软件、421 个版本。工具目录含 18 类、481 条记录，按网址去重为 459。热门分类可与其他分类重复。软件已安装数量取决于运行环境。首次对照时多出的 1 项是 PATH 中的编译器，现按受管的 Rustup 安装目录识别该项。最终版与原版均为全部 39、已安装 9、运行中 0，已逐项核对这 9 项和系统版本、latest 的归类 | 本机清单已确认，探测规则部分推断 |
| 主题、导航和主页面是否一致？ | E2、E4、E5。设置左侧 204，内容区域最大宽度 888。支持 11 种预设主题色与自定义颜色、深浅模式、顶部和侧边导航。图标、字体基线、阴影、悬停和部分间距有可见差异 | 部分确认 |
| 官方账户、云端和更新是否可等价接入？ | E1 至 E4 只覆盖本地客户端和可见界面。没有原版 Rust 后端源码、官方服务端实现和授权测试环境。无法从前端入口证明服务行为 | 未确认 |

## 模块与差异

| 对照入口 | GXboard 当前可用范围 | 主要缺口或限制 |
| --- | --- | --- |
| [首页](compare.html#home) | 搜索、新建、选中和双击连接，右键管理，删除确认，AI 对话、历史和侧栏 | 模型需独立配置，当前为非流式对话。原版智能体、图表和上下文联动未完整还原 |
| [新建连接](compare.html#wizard) | 类型搜索，常规参数、URI 导入、测试与保存，MySQL 和 MariaDB 的 TLS、HTTP CONNECT，网络数据库的 SSH 隧道 | 传输方式互斥。SSH 隧道按操作建立，需已信任的主机及私钥或 SSH Agent，未覆盖全部认证组合 |
| [开发](compare.html#database) | SQLite、MySQL、MariaDB、PostgreSQL、SQL Server、Oracle、MongoDB、Redis。按类型提供表结构、查询、结果导出和键操作。SQL 编辑器支持 F5 与 Ctrl+Enter。查询结果支持 CSV、JSON、XLSX | 脚本与按主键编辑单元格限 SQLite，部分整库导出依赖外部程序。表设计、批量编辑和 Redis 可视化编辑仍有差距 |
| [运维](compare.html#ops) | 服务器、Docker、网站部署、SSL 证书、网页监控和内网穿透六页。可调用 SSH、SFTP、RDP 等工具 | 缺少完整内嵌交互终端。证书申请、通知、隧道及生产部署未用真实服务端验证 |
| [测试](compare.html#api) | 抓包调试、API 请求、接口测试、测试用例。可配置请求头、环境与 Cookie，导入导出 cURL，执行用例与查看报告 | HTTP 代理可记录请求，HTTPS CONNECT 只转发。断言为有限规则，当前压测按顺序执行，未完整实现脚本运行时与并发统计 |
| [软件服务](compare.html#software) | 版本选择、下载取消、安装目录、进程启停、配置备份、日志筛选。移除受管版本时移至 `.removed` | 仅管理本程序的受管服务。安装检测依赖本机 PATH 和所选目录，未对全部版本逐项下载安装验证 |
| [工具箱](compare.html#tools) | AI 工具目录、分类、搜索、收藏、常用开发与媒体工具、笔记和图床 | 使用可配置的 WebDAV。复杂笔记编辑、微信多开等未完整实现。端口工具仅列出占用信息。部分转换依赖外部程序 |
| [设置](compare.html#settings) | 外观、常规、数据库、AI 助手、更新管理和关于。支持托盘、开机启动与自定义更新清单 | 账户入口打开原版。没有接入官方登录、会员、支付、云同步及自动更新服务 |

## 定位原版前端和 Rust 实现

| 区域 | E2、E3 中的资源文件 | GXboard 入口 |
| --- | --- | --- |
| 框架与首页 | `index-BqaHvTSU.js`、`index-BatlB4DL.css`、`SqlAiChat-CHkjR5Sm.js` | [app.rs](../src/app.rs)、[home_ui.rs](../src/app/home_ui.rs) |
| 新建与开发 | `NewConnectionWizard-GdDEVdeB.js`、`NewConnectionWizard-oOZc3Rw1.css`、`DatabaseView-D6YJzwPZ.js` | [wizard.rs](../src/app/database_ui/wizard.rs)、[database_ui.rs](../src/app/database_ui.rs)、[db_transport.rs](../src/app/db_transport.rs) |
| 运维 | `FtpView-BIsdy4TY.js`、`SiteMonitorPanel-CVIx0aWi.js`、`TunnelView-BpUDfC0S.js` | [ops_ui.rs](../src/app/ops_ui.rs)、[ops_extra_ui.rs](../src/app/ops_extra_ui.rs) |
| 测试 | `ApiView-7iDzF--p.js` | [api_ui.rs](../src/app/api_ui.rs)、[api_cases.rs](../src/app/api_cases.rs) |
| 软件服务 | `SoftwareView-DEaoJS4Z.js` | [app.rs](../src/app.rs)、[software_runtime.rs](../src/app/software_runtime.rs) |
| 工具箱 | `ToolboxView-DIecm8VP.js`、`ToolboxView-uoi42YFY.css` | [toolbox_ui.rs](../src/app/toolbox_ui.rs)、[ai_catalog_ui.rs](../src/app/ai_catalog_ui.rs) |
| 设置 | `SettingsView-CIQ3XzqX.js` | [settings_ui.rs](../src/app/settings_ui.rs)、[theme.rs](../src/theme.rs) |

## 本地验证

交付的 `target\release\gxboard-0.4.0.exe` 与最后一次核验软件清单时启动的文件哈希相同。Release 文件为 69,451,264 字节，SHA-256 为 `8628a3c03a34c6d02342c8d19450de3c5f085229cf0fc73db646d8004c32c39b`。

| 检查 | 结果 |
| --- | --- |
| Release 构建 | `cargo build --release --locked` 通过，隔离测试实例正常退出 |
| Rust 格式与类型 | `cargo fmt --check` 和 `cargo check --all-targets --locked` 通过 |
| 自动化测试 | `cargo test --locked` 通过 22 项，覆盖连接 URI、代理转发、SQLite 修改和导出、Excel、HTTP 请求与用例、WebDAV 冲突、工具目录去重、凭据迁移和软件扫描等路径 |
| 界面操作 | 在独立配置下启动 Windows Release 程序。检查连接向导的 SSL 开关、深色标题栏和实际 SQLite 查询 |
| 离线对照页 | 验证 8 个切换入口、16 张配对图片、3 种固定位置与分隔线滑动。另附 SQLite 选区结果 |
| Clippy | 当前工具链未安装此组件，未执行 lint |

## 验证边界

- 本机使用隔离的 `LOCALAPPDATA` 启动 GXboard，观察七个主页面、新建向导、暗色外观和侧边导航。另用本地样例检查单击选中和双击进入 SQLite 工作台。F5 查询返回一行表结构，两条只读语句中仅选中第二条后按 Ctrl+Enter，得到三列样例数据。[查看选区与查询结果](screenshots/0.4/gxboard-sqlite-selection.jpeg)。没有把原版用户的连接资料或请求历史导入 GXboard。
- 对照页可以切换原版、居中和新版，拖动分隔线或按方向键比较。页面使用本地文件，不需要网络。截图只覆盖列出的状态，无法证明未打开的弹窗、菜单及长流程一致。
- 核对构建和自动测试的命令见 [README](../README.md)。本次不对外部数据库、真实账户、远程主机或网站执行部署和变更，相关操作的端到端结果仍未知。
