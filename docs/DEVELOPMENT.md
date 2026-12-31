# qingye_board 本地开发

在 Windows x64 上安装 Rust stable MSVC、Visual Studio C++ 生成工具与 Windows SDK。以下命令在仓库根目录的 PowerShell 中运行。

## 每天启动一次

```powershell
cargo dev
```

保存 Rust 代码、Cargo 清单或编译期资源后，监听器合并 300 毫秒内的连续修改，调用 Cargo 增量编译。编译成功后才会关闭旧窗口、打开新版。编译失败会保留原窗口，修复并保存后自动重试。关闭窗口不会结束监听，再次保存代码可以重新打开。在启动命令的终端按 Ctrl+C 结束本次开发进程和它启动的子进程。

| 命令 | 用途 |
| --- | --- |
| `cargo dev` 或 `cargo dev --watch` | 主程序，自动编译重启。Windows 开发副本在 `%LOCALAPPDATA%\GXboard-dev\bin` 按构建目录隔离，避免工作区权限阻止 WebView2 初始化 |
| `cargo ui` 或 `cargo ui --watch` | 组件预览，使用示例数据，不创建业务工作区 |
| `cargo dev --hot` | 在主程序中试用 Rust 热补丁 |
| `cargo ui --hot` | 在预览窗口中试用 Rust 热补丁 |
| `cargo dev --help` | 查看启动选项 |
| `cargo run --locked` | 普通客户端，使用正式数据，无开发监听 |

开发版窗口标题为 `qingye_board Dev · 进程号`，应用状态、笔记库、运行记录和证书放在 `%LOCALAPPDATA%\GXboard-dev`。托盘和开机自启动停用。监听器重启进程时，客户端根据 `dev-desktop-page` 恢复上次显示的桌面或应用。应用内窗口的位置和尺寸、连接、弹窗和未保存的表单不会随进程重启恢复。请勿在开发窗口运行需要长时间保持的服务或操作。数据目录隔离不限制手动选择的文件、外部命令和真实网络请求。

新客户端保存配置时写入 `state-v9.json`。已有开发环境首次启动会读取 v8 或更早的配置，保留原文件。需要核对迁移时，可运行[工作区测试](../tests/README.md#工作台与直播间)，它在临时目录构造旧版配置。

首次构建会在 `target/studio` 编译单独一套依赖，耗时较长。开发运行程序使用交替的两个副本，旧窗口不会锁住下一次链接的目标。修改监听器自身、工作区结构或 Cargo 配置后，请先结束已有的开发命令，再启动新命令。

## WebView2 拒绝访问

如果从工作区启动普通客户端时出现「初始化 WebView2 控件失败」和 `0x80070005`，而同一程序放在当前用户的本地应用目录可以运行，可在本机新建 `.cargo/webview-local.toml`。把示例中的用户目录换成当前账户的实际路径，多个工作区请使用不同的输出目录。

```toml
[build]
target-dir = 'C:\Users\Alice\AppData\Local\GXboard\bin\qingye_board'
build-dir = 'target'
```

此文件不提交到仓库。配置影响本工作区各构建模式的最终产物，编译中间文件仍在仓库的 `target`。保存工作并从托盘退出旧进程后，运行 `cargo run --locked -- --voice-studio` 验证。移走该配置并重新运行 Cargo 可恢复默认目录。已启动的旧程序不会随配置更新。

## 首页与组件预览

```powershell
cargo ui
```

默认打开「桌面预览」。预览与正式客户端共用 GPUI 壁纸、应用图标和启动台。单击应用或搜索框只显示预览提示，收藏和输入内容保存在内存中。关闭或重启预览后恢复初始状态。

| 入口 | 可以查看的内容 |
| --- | --- |
| 桌面预览 | 核对日期、时间、问候、搜索框与两行应用图标。缩窄窗口检查图标、文字和间距 |
| 工作区 | 在本地示例中检查工作区组件的布局和窄窗下的内容范围 |
| 组件库 | 默认进入「表单控件」，左侧可切换「按钮与反馈」「标签与导航」「资源列表」「数据表格」 |
| 主题 | 切换强调色，对照状态色、文字层级、控件圆角、间距与动效时长 |
| 打开弹窗 | 在任意页检查表单弹窗、字段校验、遮罩和深浅主题切换 |
| 减少动效、明暗切换 | 对比同一组控件在不同动效偏好与明暗模式下的状态 |

在「组件库 → 表单控件」检查密码显隐、多行输入和错误提示。在「组件库 → 资源列表」尝试查找、筛选和收藏示例资源。组件实现与维护分工见[设计规范](DESIGN.md)。

检查实际窗口交互时运行 `cargo dev`。单击桌面图标打开应用，拖动内窗标题栏或右下角调整位置和大小。绿色按钮切换最大化和还原，黄色按钮或 Ctrl+M 收回窗口，单击 Dock 图标恢复。红色按钮关闭当前应用内窗口，主窗口仍保留在桌面。

## 调整主题

保持「打开弹窗」中的示例可见，编辑当前模式的 `dialog` 颜色并保存。窗口会直接重绘，无需编译。

| 文件 | 支持的设置 |
| --- | --- |
| [light.json](../assets/themes/light.json)、[dark.json](../assets/themes/dark.json) | 工作区、面板、侧栏、浮层、输入区域、选中项、文字和边框颜色，使用 `#RRGGBB` 或 `#RRGGBBAA` |
| [spacing.json](../assets/themes/spacing.json) | `radius`、`radius_lg`、`button_padding_x` 为 0–32 px，`dialog_padding` 为 8–48 px |
| [typography.json](../assets/themes/typography.json) | `body`、`button`、`rem`、`mono` 为 10–24 px |

四个文件整组校验。错误颜色、未知字段或尺寸越界会在终端给出提示，运行中的窗口保留上次成功的主题。启动时文件无效会等待修正。布局中的显式样式仍优先于共享默认值，强调色继续由设置页控制。普通构建和发布构建在编译期嵌入 JSON，运行时无需读取仓库文件。

## Rust 热补丁

本地 GPUI 使用 Subsecond 0.7.10。热补丁命令优先使用工作区构建目录内的 `dev-tools/dx-0.7.10/dx.exe`，其次查找 PATH 中的匹配版本。新环境或运行 `cargo clean` 后，可执行以下命令安装 [Dioxus CLI 0.7.10](https://github.com/DioxusLabs/dioxus/releases/tag/v0.7.10)。脚本校验官方 Windows x64 压缩包的 SHA-256，只写入本地构建目录。

```powershell
.\tools\install-dx.ps1
cargo ui --hot
```

服务仅绑定回环地址。dx 会捕获编译参数和构建环境，用于重新编译补丁。不要分发 `target/dx` 下的缓存。热补丁使用独立的目标平台构建缓存，第一次启动需要额外的时间和磁盘空间。主程序与组件预览共享同一个热补丁目标，同一时间只开启一个热补丁服务。

适合调试已有渲染函数的文字、样式和布局。修改结构体布局、依赖、初始化逻辑或编译期资源时建议使用 `--watch`。实验性热补丁可能要求完整重建，按 dx 终端提示使用 `r`，或用 Ctrl+C 结束后运行 `cargo dev --watch`。

## 提交前检查

```powershell
cargo check --locked --workspace --all-targets
cargo check --locked --features hot-reload
cargo test --locked -p xtask -p gxboard-menu-tests
cargo test --locked -p gxboard --features dev-tools
cargo test --locked -p gxboard --features workspace-tests workspace_tests::
```

依赖外部服务的测试默认跳过，运行条件见[集成测试说明](../tests/README.md)。
