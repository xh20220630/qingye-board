# GXboard 0.3.0 功能矩阵与验证记录

新版本的对照说明见 [GXboard 0.4.0 实机与功能记录](REA-0.4.md)。

本文件记录 GXboard 0.3.0 的实现状态。实现参考了 REA 解包出的原始前端
（`extracted_frontend/assets`）及 `index` 中的 Tauri 命令包装；软件目录和 AI
工具集数据是从原包中直接提取的。任何没有可用外部服务/凭据、因而未做端到端
验证的模块都在“边界”中标注。

## 1. 软件服务

| 能力 | 状态 |
| --- | --- |
| 39 项目录、图标、筛选、搜索、抽屉、版本表、状态持久化 | 已实现 |
| zip/7z/tar.gz 下载 + tar/PowerShell 解压，独立 exe、npm、ps 条目 | 已实现（software_runtime.rs） |
| Python 官方安装器静默安装；Rustup 安装器调用 | 已实现（未做这些大包的端到端验证） |
| 启动：Nginx/Apache/Caddy/FrankenPHP/miniserve/Redis/MongoDB/MySQL/MariaDB/PostgreSQL/Memcached/MinIO 等配置生成与进程 | 已实现；仅 miniserve 本机实测 |
| 停止：taskkill /T /F + 状态写回 | 已实现；miniserve 实测 |
| 数据库服务首次启动时 initdb / initialize-insecure | 已实现（需要实际安装后才能验证） |
| Tomcat/Neo4j/RabbitMQ 等依赖 JAVA_HOME/Erlang/额外配置的适配 | 已尝试通用 .bat 启动；未端到端实测 |
| 原版的配置编辑、日志读取/清空、取消安装、卸载、安装根目录管理、环境版本切换界面 | 本轮未逐一完成（部分后端函数已在软件运行时中） |

## 2. 数据库

| 能力 | 状态 |
| --- | --- |
| SQLite 查询、建表、表列表、结果表 | 已实现并通过本地演示库实测（4 行 SELECT） |
| MySQL 驱动、表列表、查询、影响行 | 已实现（mysql 28）；无服务实例实测 |
| PostgreSQL 驱动、表列表、查询、CommandComplete | 已实现（postgres 0.19）；无服务实例实测 |
| MongoDB 驱动、集合列表、JSON find/runCommand | 已实现（mongodb 3.11 sync）；无服务实例实测 |
| Redis 工作区：DB 选择、SCAN、TYPE/TTL、string/hash/list/set/zset/stream 查看、SET 覆盖、DEL | 已实现；无 Redis 服务实例实测 |
| MySQL/PostgreSQL/Redis/MongoDB 档案持久化与真实 test_connection | 已实现 |
| 原版 SQL AI、表数据编辑、DDL 导出、Redis 全类型编辑器、其他数据库（Neo4j/Qdrant 等） | 未逐项移植 |

## 3. 运维

| 能力 | 状态 |
| --- | --- |
| SSH 档案、ssh.exe 远程命令、测试连接、stderr/exit code/耗时 | 已实现 |
| Docker 远程预设 ps/images/compose ls/version | 已实现（需要远端 docker + 可登录 SSH） |
| SFTP 列出目录/下载/上传/新建目录/删除 | 连接时预读默认目录，使用 OpenSSH 与 russh-sftp 保持目录会话。每个会话缓存最近 32 个目录，可选每 10 秒刷新当前目录。传输和写入使用系统 sftp.exe 批处理 |
| 网站档案持久化、本地预览 Python http.server、打开预览 | 已实现（有 Python 即可；未用 GUI 步骤做端到端） |
| 远程部署：SFTP put -r 到 SSH 服务器 | 已实现（需要远端 SSH、可写目录） |
| SSL：rcgen 生成真实自签名 X.509 + PEM 私钥 | 已实现并验证生成文件（localhost.crt / localhost.key） |
| 云隧道：cloudflared Quick Tunnel，解析 trycloudflare URL；Token 模式 | 已实现；本机未完成端到端连接验证 |
| 网页监控：真实 GET、状态/耗时/关键字、持久化 | 已实现并通过 HTTP 429/异常结果保存验证 |
| 公共 ACME 受信任证书签发、SFTP 密码自动登录、原版 SFTP 编辑器完整 UI、隧道命名配置管理、网站模板/Nginx 配置下发 | 未实现/未验证 |

## 4. 测试

| 能力 | 状态 |
| --- | --- |
| API 请求真实 curl，状态/耗时/响应头/响应体 | 已实现；example.com HTTP 200 实测 |
| 测试集/测试用例持久化、保存当前请求、增删步骤 | 已实现，state.json `api_suites` 实测 |
| 断言：期望状态（200/2xx/200-299 等）、响应体包含 | 已实现 |
| 顺序运行全部并写 PASS/FAIL 日志 | 已实现；`1. PASS GET · https://example.com/ · 1906 ms` |
| 抓包调试：本地 HTTP 代理 127.0.0.1:8888，记录请求/响应 | 已实现；curl --proxy 实测，界面出现 GET example.com 200 |
| HTTPS CONNECT 转发 | 已实现透明隧道；只记录主机，不解密 |
| HTTPS MITM 解密、系统代理自动设置、原版接口测试/用例完整页面 | 未实现/未还原 |

## 5. 工具箱

| 能力 | 状态 |
| --- | --- |
| AI 工具集：从原 ToolboxView `J` 数据提取 481 条（18 类，复核后为 459 个不同网址）到 assets/ai-tools.json | 已实现 |
| 工具集分类 chips、搜索、卡片、浏览器打开 | 已实现 |
| 云笔记 CRUD 与持久化 | 已实现 |
| JSON/Base64/URL/SHA256/UUID/时间戳/正则/文本处理 | 已实现 |
| 原版其余本地工具（TOTP、二维码、地址生成、端口、Chmod、Cron、Diff、WebSocket、图片/PDF/视频/文件转换等） | 未逐项移植 |

## 6. 设置、主题与托盘

| 能力 | 状态 |
| --- | --- |
| 亮/暗/跟随系统、8 强调色即时生效 + 持久化 | 已实现；暗色切换实测 |
| 外观布局偏好持久化 | 已实现；不改变导航布局 |
| AI 设置 + 连接测试 | 已实现（需用户 API Key） |
| Win32 托盘图标、右键菜单、双击显示、关闭到托盘、最小化到托盘 | 已实现（tray.rs）；本轮未逐项自动化测试 |
| 开机启动 HKCU Run 项 | 已实现写入/删除 |
| 原版全部外观/托盘选项的逐项视觉一致、更新通道 | 未完整验证 |

## 7. 构建与验证（本轮）

- `cargo fmt --check`、`cargo check`（0 warning）通过。
- Debug 构建：真实下载并安装 miniserve 0.29.0；点击抽屉启动服务后
  miniserve 进程 PID 存活且 127.0.0.1:8089 监听；点击停止后进程退出、端口关闭、
  state.json 中 running=false。
- 主题：外观点击暗色后整窗切换，state.json theme=dark（之后已恢复干净状态）。
- SSL：localhost.crt (626 bytes)、localhost.key (312 bytes) 写入 GXboard/certs。
- 抓包：curl --proxy 后 UI 显示 example.com 的 200 响应。
- 测试集：保存并运行 example.com，日志为 `1. PASS GET · https://example.com/ · 1906 ms`。
- 随后已停止调试进程、恢复干净的初始状态（0 条连接/笔记/站点/API 套件，软件目录为初始状态）。
- Release 构建：0.3.0，见 target/release/gxboard.exe。

## 8. 诚实边界

本轮完成了前一轮列表中的全部功能方向：软件安装与启停、四种数据库驱动、Redis 工作区、SFTP、站点部署、SSL 签发、内网穿透、抓包、API 测试集、AI 工具目录、实时主题与托盘。仍有以下未达到原版全量体验的点：没有外部 DB/SSH/Cloudflare 环境做全量联调；公共 ACME 证书与 HTTPS 解密未实现；部分原版 Toolbox 本地工具及原版完整的编辑器/配置/日志界面未逐项移植。这些不是“界面状态模拟”，但也不能等同于原版全部功能均已 100% 还原。
