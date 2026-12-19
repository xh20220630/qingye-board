# GXboard 助手

源码构建的程序是 `target\release\gxboard-studio.exe`。旧版带版本号的程序仍在磁盘上，不能用于体验这次改动。两个版本共用本机数据目录，避免同时编辑同一份配置。

## 第一次使用

1. 打开右上角「AI 助手」。没有模型也可以输入 `/connections` 查看连接，或 `/services` 查看软件状态。选择候选只会填入命令，发送后才开始执行。
2. 在「设置 → AI 助手」保存兼容 Chat Completions 的服务地址、模型名和可选密钥。保存会向该服务发送一次测试函数请求和一次结果回传。流式测试失败后再试普通响应。检测失败或仅返回文字时保留问答与手动命令，可以重测已保存的模型。
3. 默认并排显示。拖动左边缘调整宽度，双击恢复默认。悬浮窗可拖动左上角调整宽高。全屏占用工作区，顶部工具栏和导航仍可用。
4. 输入框上方显示页面和当前对象。点击标签可移除，`@` 可以跨页选择多个引用。`↑` 和 `↓` 在候选中移动，`Enter` 或 `Tab` 插入，`Esc` 收起。没有候选时按 `Enter` 发送，`Shift+Enter` 换行。
5. 执行期间可以关闭助手或切页。点击「跟随操作」查看任务所在工作区。展开步骤可查阅结果和耗时，点击箭头定位资源。可复制回答、存为笔记或把原问题放回输入框。当前同时执行一个任务。

### 示例

| 任务 | 输入和条件 |
| --- | --- |
| 在数据库页检查指定主机 | 输入「测试服务器上有哪些容器」，也可用 `/docker` 并通过 `@` 选择 SSH 服务器。 |
| 查询练习库 | 打开 SQL 练习场并选中连接，输入 `/query SELECT service, latency_ms FROM samples ORDER BY latency_ms DESC`。 |
| 检查接口 | `/resources api` 列出套件与请求。用 `/request` 加 `@` 指定已保存的请求。执行会使用本机配置的环境和脚本。 |
| 检查 PowerShell 版本 | `/shell $PSVersionTable.PSVersion.ToString()` 使用独立进程，不继承其他标签的工作目录和变量。 |
| 操作已有终端 | 选择 `/terminal`，用 `@` 指定已打开的会话，填入单行命令。回执只说明输入已送达，应根据实际输出复核。 |
| 新建笔记 | `/create_note` 后首行填标题，换行后填正文。 |
| 查找当前页的操作 | `/page_actions` 返回该页登记的操作。将对应名称放在 `/page_action` 后发送。依赖选区、向导或表单的功能需要先准备页面状态。 |

## 权限与数据流

| 模式 | 行为 |
| --- | --- |
| 只读 | 允许标为只读的操作。包含写入的整批请求不会执行。 |
| 确认执行 | 普通变更和高风险操作先列出本批清单。 |
| 自动执行 | 常规变更可以直接执行。永久授权按功能、实际目标与参数绑定，额外的高风险步骤仍需确认。任意脚本、写入已有终端和工作区交互保留人工检查。 |

权限模式由本机控件选择并持续保存。勾选「记住」仅保存界面列出的可授权项。容器和服务等操作还需要用户明确说出动作和目标。一个任务最多打开一个确认框，临时增加的操作在原对话中等待。拒绝后保留已经取得的结果。

提问、匹配的工作区摘要、相关指令和同一接收方最近的有限对话会发给已保存的模型。数据库结果、日志、笔记、终端选区等明细先在本机预览，可单独勾选。选择「仅本地」不会将这次明细发给模型。可记住的数据授权限定于资源、操作和接收方。更换服务地址后须重新填写密钥并保存，旧接收方的对话历史不会自动转发。授权可在设置中撤销。

**执行环境。** 独立 PowerShell 使用当前 Windows 用户身份。SSH、数据库、接口和 WebDAV 复用相应连接的权限。进程隔离不提供操作系统沙箱。应使用符合任务需要的低权限账号，并在授权前检查完整命令、参数和预览。常见密钥字段会被遮盖，业务数据和非标准凭据仍需人工核查。

**结果和停止。** 本地消息、步骤和未完成操作记录沿用 Windows 用户绑定的保护机制。终止请求会阻止后续步骤。已提交的外部操作和工作区启动的异步任务可能继续运行。遇到未回执的变更请先查验目标状态，恢复时不会自动重放。不要用「已提交」判断安装、服务启动或远端写入成功。

## 指令与扩展

打开助手顶部的设置图标可编辑全局、模块和当前资源三层指令。应用会按任务读取 `%LOCALAPPDATA%\GXboard\instructions\AGENTS.md`，模块目录和资源目录中的同名文件。资源目录使用对象类型和 ID 的摘要。每层最多加载 2400 个字符。文件只记录工作偏好，不能扩大权限、确认操作或切换模型。

接入新功能时优先复用现有业务函数，避免模拟界面点击。

| 文件 | 接入步骤 |
| --- | --- |
| [registry.rs](../src/app/assistant/registry.rs) | 在所属模块登记唯一名称、展示文案、目标类型、参数规则、风险和数据敏感性。`/` 菜单与 Function Calling 的参数描述共同使用这份清单。 |
| [composer.rs](../src/app/assistant/composer.rs) | 需要新资源类型时扩展资源候选和当前页引用。选区应只捕获选中的片段。 |
| [jobs.rs](../src/app/assistant/jobs.rs) 和 [extras.rs](../src/app/assistant/extras.rs) | 校验业务参数和目标有效性。把连接身份加入 `target_stamp`。耗时工作交给后台闭包，支持取消时使用任务的停止标志。 |
| [pages.rs](../src/app/assistant/pages.rs) | 必须依赖前台控件的操作登记为工作区命令，复用页面处理函数，明确标识提交与完成的区别。 |
| [runtime.rs](../src/app/assistant/runtime.rs) | 负责模型往返、按需加载工具、批量审批、隐私预览、停止和记录。新增工具应沿用统一流程。 |
| [tests.rs](../src/app/assistant/tests.rs) | 验证只读、拒绝、批准、参数越界、目标变化、停止、重复请求、数据授权和接收方变化。 |

### 模块查找

| 模块 | 代表性命令 |
| --- | --- |
| 工作台 | `/connections`、`/pin`、`/recent`、`/palette`、`/navigate` |
| 数据库 | `/tables`、`/schema`、`/query`、`/draft_sql`、`/sql`、`/redis_get`、`/export_csv` |
| 服务器 | `/status`、`/docker`、`/inventory`、`/logs`、`/container`、`/files`、`/sftp`、`/ssh`、`/deploy` |
| 终端 | `/shell`、`/new_terminal`、`/terminal`、`/screen`、`/focus_terminal` |
| 接口测试 | `/request`、`/suite`、`/response`、`/http`、`/save_request`、`/import_suite` |
| 软件 | `/services`、`/versions`、`/use_version`、`/install`、`/service`、`/service_logs`、`/uninstall` |
| 工具箱 | `/tools`、`/favorite`、`/open_tool`、`/image_link`、`/upload_image` |
| 笔记 | `/note`、`/create_note`、`/append_note`、`/replace_note`、`/import_note`、`/export_note` |
| 设置 | `/preferences`、`/theme`、`/motion`、`/layout`、`/settings`、`/account` |

登录、密钥录入、长期授权、服务商切换、系统文件选择器和部分向导由用户在原生界面完成。只读查询支持受限的 SQLite、MySQL、MariaDB、PostgreSQL SELECT。其他语句和引擎通过相应工具进入确认流程。手动触发的终端、文件和数据库操作都应在测试资源上先验证。
