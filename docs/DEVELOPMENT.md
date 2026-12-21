# qingye_board 本地开发

在 Windows x64 上安装 Rust stable MSVC、Visual Studio C++ 生成工具与 Windows SDK。以下命令在仓库根目录的 PowerShell 中运行。

## 每天启动一次

```powershell
cargo dev
```

保存 Rust 代码、Cargo 清单或编译期资源后，监听器合并 300 毫秒内的连续修改，调用 Cargo 增量编译。编译成功后才会关闭旧窗口、打开新版。编译失败会保留原窗口，修复并保存后自动重试。关闭窗口不会结束监听，再次保存代码可以重新打开。在启动命令的终端按 Ctrl+C 结束本次开发进程和它启动的子进程。

| 命令 | 用途 |
| --- | --- |
| `cargo dev` 或 `cargo dev --watch` | 主程序，自动编译重启 |
| `cargo ui` 或 `cargo ui --watch` | 组件预览，使用示例数据，不创建业务工作区 |
| `cargo dev --hot` | 在主程序中试用 Rust 热补丁 |
| `cargo ui --hot` | 在预览窗口中试用 Rust 热补丁 |
| `cargo dev --help` | 查看启动选项 |
| `cargo run --locked` | 普通客户端，使用正式数据，无开发监听 |

开发版窗口标题为 `qingye_board Dev · 进程号`，应用状态、笔记库、运行记录和证书放在 `%LOCALAPPDATA%\GXboard-dev`。托盘和开机自启动停用。整窗重启会恢复上次的一级导航页，终端会新建本地会话。连接、弹窗、未保存的表单和进程内状态不会恢复。请勿在开发窗口运行需要长时间保持的服务或操作。数据目录隔离不限制手动选择的文件、外部命令和真实网络请求。

首次构建会在 `target/studio` 编译单独一套依赖，耗时较长。开发运行程序使用交替的两个副本，旧窗口不会锁住下一次链接的目标。修改监听器自身、工作区结构或 Cargo 配置后，请先结束已有的开发命令，再启动新命令。

## 首页与组件预览

```powershell
cargo ui
```

默认打开「首页预览」，使用深色背景、黑白操作强调色和彩色插画。预览与正式客户端共用 GPUI 组件，独立窗口只用内存中的示例资源。点击连接、打开文件或发送请求等业务入口只会显示预览提示。关闭预览不会改动工作台的收藏或偏好。

| 入口 | 可以查看的内容 |
| --- | --- |
| 首页预览 | 双层折页、机器人和四个彩色快捷入口。缩窄窗口可查看入口横排和搜索框收起的效果 |
| 工作区 | 查看接口请求的侧栏、文件夹页签、地址栏、参数表和响应区。切换到数据库或服务器可查看未连接时的布局 |
| 组件库 | 默认进入「表单控件」，左侧可切换「按钮与反馈」「标签与导航」「资源列表」「数据表格」 |
| 主题 | 切换强调色，对照状态色、HTTP 方法和文字层级、控件圆角、间距与动效时长 |
| 打开弹窗 | 在任意页查看「保存新用例」，切换保存位置、显示原值或展开请求详情。保存只关闭示例 |
| 减少动效、明暗切换 | 对比同一组控件在不同动效偏好与明暗模式下的状态 |

「工作区」里的请求地址只在当前窗口保留，响应是预置文本。选择「保存用例」会打开通用弹窗示例，使用独立的示例草稿。这里可以检查折页边缘、弹窗层级和排版，无需配置真实连接。

在「组件库 → 表单控件」可以切换认证方式、显示或隐藏示例密码、编辑多行备注和请求参数。往下滚动到「字段状态与校验」，示例端口 `70000` 用于展示报错，将它改成 `22` 可对比正常状态。清空示例弹窗的用例名称也会显示校验提示。

首页与组件库里的「资源列表」共用本次预览的搜索、筛选和收藏状态。修改 Rust 代码导致重启后，预览会恢复初始状态。组件实现与维护分工见[首页与组件](DESIGN.md#首页与组件)。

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
```

依赖外部服务的测试默认跳过，运行条件见[集成测试说明](../tests/README.md)。
