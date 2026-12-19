# GXboard 0.7.0 · Windows x64

解压后双击 `gxboard-0.7.0.exe`。桌面端可以单独运行。需要支持 Direct3D 11 的 Windows 环境和 Microsoft Visual C++ x64 运行库。如果缺少 `VCRUNTIME140.dll`，请安装该运行库。无需 Node.js、Python 或另装脚本引擎。终端使用系统 Shell，HTTP 调用使用 Windows curl，SSH 与 SFTP 需要系统 OpenSSH 客户端。

## 从 0.6 升级

程序先读取 `%LOCALAPPDATA%\GXboard\state-v7.json`。找不到时依次读取 v6、v5、v4 和最初的 `state.json`。新配置另存，旧版文件保留。工作台插图、主题、菜单动效、减少动效、快捷键、双窗格终端和 WebDAV 仍可使用。避免在两个版本中同时管理同一个软件服务。

连接凭据、账号会话及已保存的接口脚本使用 Windows DPAPI。导出的用例含有绑定当前 Windows 用户的保护字段。笔记、数据库文件和主动导出的结果可能包含明文。请保护好本机数据目录、服务端数据目录和备份。

## 数据库

1. 按 **Ctrl+2**，打开连接和需要浏览的表。点击可编辑单元格，输入改动后暂存，可以一次提交多处修改。切换查询和重新排序前，先提交或放弃暂存内容。
2. 提交时，程序用主键定位记录并比对待修改列的原值。任意一条记录不匹配都会回滚整批修改。支持复合主键。无主键的表、主键本身、原值为 NULL 的单元格和二进制等复杂类型请使用 SQL。MySQL 和 MariaDB 需要 InnoDB。
3. 在查询下方打开「表设计」。选择新建表、修改列、索引、视图或约束。字段可以用按钮添加，也可以直接输入多行定义。选择「在新标签中预览 SQL」，核对表名、列属性、默认值与备份，再按 **F5**。结构变更和数据编辑使用不同的提交方式，部分数据库会自动提交 DDL。
4. 「数据库对象」会从当前数据库读取表、视图、索引、约束和函数或触发器定义。SQLite 没有原地修改列类型、追加外键等操作，需要重建表。SQL Server 走 Windows SqlClient，Oracle 需要 64 位 ODBC 驱动。Redis 和 MongoDB 沿用专用工作区。

示例字段定义如下。

```text
tenant_id:INTEGER PK
item_id:INTEGER PK
name:VARCHAR(120) NN
price:DECIMAL(18,2)
```

## 接口测试

按 **Ctrl+5**，进入 API 请求。在「脚本」页签启用脚本，在「请求前」和「响应后」分别输入代码。按 **Ctrl+Enter** 发送，在「脚本日志」中查看断言和输出。**Ctrl+S** 保存到测试集。导入带脚本的用例会默认关闭脚本，检查内容后可手动启用并保存。

请求前可以更新请求头、方法、同源 URL、参数和正文。示例为本次请求附加追踪标记。

```js
const trace = String(Date.now())
pm.environment.set("trace", trace)
pm.request.headers.upsert({ key: "X-Request-Time", value: trace })
```

如果接口返回 `{"id":42}`，可以在响应后检查结果，并将 ID 传给同一测试集的下一步。下一步的地址可以写成 `https://example.com/items/{{id}}`。

```js
pm.test("状态为 200", () => pm.response.to.have.status(200))
pm.test("保存对象 ID", () => {
  const data = pm.response.json()
  pm.expect(data.id).to.be.a("number")
  pm.environment.set("id", data.id)
})
console.log(pm.response.responseTime, "ms")
```

- 支持 JavaScript、Promise、async/await、console、pm.test、pm.expect、pm.environment、pm.variables、pm.request 和 pm.response 的常用操作。保留 `status 200` 与 `body contains ...` 规则。测试集默认接受 200 至 399，其他预期状态请填写明确的 status 规则。
- 前置断言失败会阻止发送。成功步骤的环境变量传给后续步骤，失败步骤的环境改动丢弃。每轮测试集和每个压测任务使用独立的环境副本。响应后失败无法撤销已发出的请求。
- 脚本运行在独立的 [QuickJS 上下文](https://docs.rs/rquickjs/latest/rquickjs/struct.Runtime.html)中。每阶段限制 128 KiB 源码、48 MiB 引擎内存和约 850 毫秒脚本时间。没有 Node.js、浏览器 DOM、文件系统、进程、任意联网或第三方包加载接口。与 Apifox 或 Postman 的全部扩展 API 不完全兼容。

## 远程运维

- 按 **Ctrl+3** 新建 SSH 连接。密码和私钥口令登录前请在系统 SSH 中核对主机指纹。可使用 SSH Agent、公钥、密码或加密私钥。跳板机可填写 `user@host:port`，跳板自身的凭据请配置在 OpenSSH 配置文件或 Agent 中。连接测试、远程命令、交互终端、SFTP 和站点部署共用所选连接。数据库的 SSH 通道也支持口令。
- SSH 隧道绑定本机回环地址。断开隧道时程序会关闭对应的转发进程。交互式终端在独立标签内运行，需要单独关闭。按 **Ctrl+4** 进入终端，**Ctrl+Shift+D** 分屏，**Ctrl+F** 查找。
- SFTP 支持目录列出、上传下载、改名、权限调整、删除和 2 MiB 以内的 UTF-8 文本编辑。保存前重新下载核对内容，上传后回读。比对与写入之间仍有短暂的竞争窗口，多人同时编辑重要配置时请保留备份。
- 站点部署使用 SFTP 递归上传本地目录，再列出远端目标目录。目标已存在时会在其中创建同名子目录。部署可能覆盖同名文件，不自动移除旧文件。发布前确认目标主机和路径。
- Docker 页面通过 SSH 执行远端 Docker CLI，支持容器、镜像、Compose、网络、存储卷和资源查看。可点选列表中的容器或手动填写名称或 ID，读取详情和最后 100 行日志。启动、停止或重启成功后会重新查询容器列表。启动、停止、重启以及部分远端写入操作需要在 12 秒内再次点击。
- 网页监控按设置的失败次数触发通知，恢复后再通知一次。支持通用 JSON Webhook 和飞书格式。证书申请与续期需要 Certbot 和域名控制权，Cloudflare 隧道需要相应服务和网络。

## 个人空间、会员与同步

点击工作台左下角的个人空间。服务地址留空时可注册本机独立账号，适合单机使用。若要跨设备同步，请先部署同一个账号服务，所有设备都填写它的 HTTPS 根地址。本机账号和不同服务端的账号分别管理，与 Xboard 官方账号、会员和云端数据不互通。

- 使用 3 至 64 个字符的账号和至少 10 个字符的密码注册。密码采用随机盐和 PBKDF2-HMAC-SHA256，迭代 600,000 次，参数参考 [OWASP 密码存储建议](https://cheatsheetseries.owasp.org/cheatsheets/Password_Storage_Cheat_Sheet.html)。登录会话有效期 30 天。无法连接服务端时退出只清除本机登录。
- 同步仅包含已保存的笔记。普通账号限 256 KiB，会员限 2 MiB。首次登录、切换设备或上传冲突后，先点「拉取合并」。内容冲突会保留副本。确认内容后再点「上传笔记」。本地笔记属于工作区，切换账号时请先核对上传范围。账号服务不上传数据库凭据、终端记录或 SSH 密钥。
- 默认数据目录为 `%LOCALAPPDATA%\GXboard\accounts`。独立账号服务可指定专用目录。以下 PowerShell 命令在解压目录运行，管道会显示 GUI 程序的命令行输出。

```powershell
$env:GXBOARD_ACCOUNT_DATA = Join-Path $env:LOCALAPPDATA 'GXboard\server'
$env:GXBOARD_ACCOUNT_PORT = '17891'
& .\gxboard-0.7.0.exe --serve-accounts | Out-Host
```

在本机客户端填写 `http://127.0.0.1:17891`。服务只监听回环地址，远端使用时应在前方配置 HTTPS 反向代理、访问限制与请求限速，只转发 `POST /v1/account`。客户端拒绝非本地的明文 HTTP。配置 `GXBOARD_REGISTRATION=closed` 可关闭服务端注册。建议先在可信内网部署并定期备份数据库。

管理员可在同一账户和数据目录下用另一个 PowerShell 窗口签发一次性兑换码。以下命令为上面的服务签发 30 天会员。给默认本机账号发码时省去环境变量赋值，在使用该账号的 Windows 用户下运行。

```powershell
$env:GXBOARD_ACCOUNT_DATA = Join-Path $env:LOCALAPPDATA 'GXboard\server'
& .\gxboard-0.7.0.exe --issue-code 30 | Out-Host
```

可选的 Stripe Checkout 需由服务端管理员安全提供 `GXBOARD_STRIPE_SECRET`、一次性价格 `GXBOARD_STRIPE_PRICE` 和 HTTPS 返回页 `GXBOARD_CHECKOUT_RETURN`。客户端点击购买后会打开 [Stripe 托管收银台](https://docs.stripe.com/api/checkout/sessions/create)。支付完成后点击「核对付款」，服务端[查回订单状态](https://docs.stripe.com/api/checkout/sessions/retrieve)，校验账号和付款状态，再按订单一次性增加 30 天。该流程为手动核对，不含自动续订、退款处理或支付 Webhook。没有配置时不会显示购买按钮。

## 0.7.0 验证记录

在 Windows x64 上使用独立的测试配置、数据库和 Linux 虚拟机。没有把测试账号、密钥、数据库、虚拟机或本机工作区放进发布包。以下结果说明本次的实际覆盖范围。

| 项目 | 实测结果 |
| --- | --- |
| 旧版本与界面 | 在独立目录加载 0.6 配置，核对工作台、最近资源和笔记。保存后 v6 文件的 SHA-256 保持不变，新文件中未发现原测试数据库密码明文。测试了分屏、本机 PowerShell 和交互式 SSH。 |
| SQLite | 运行表设计生成的建表、增列、改名、索引和删列语句，验证对象查询与本机文件库事务编辑。 |
| PostgreSQL 17.12、MariaDB 11.4.14、MySQL 8.4.13 | 三个独立数据库均验证直连和 SSH 隧道。操作包括列类型变更、索引、视图、外键、唯一约束、复合主键定位，以及中文、单引号和数字写入。无效外键被拒绝。模拟一行旧值冲突后，回读确认整批回滚。 |
| PostgreSQL 窗口操作 | 在表格中提交一条状态更新，用表设计器创建含 DECIMAL(18,2) 的表。通过另一个数据库连接确认内容和字段类型。 |
| 接口测试 | 本机 HTTP 服务收到了脚本改写的请求头、查询参数和 POST 正文。验证响应断言、异步函数、跨步骤传递变量、失败回滚变量、请求前阻断、禁用脚本和超时。在窗口中发送请求并查看 HTTP 200 与断言结果。 |
| SSH 与文件 | 使用 Windows OpenSSH 连接两个回环测试服务。验证密钥、密码、带口令私钥、跳板机、端口转发、SFTP 上传下载与改名删除、递归部署、中文文本保存回读、过期内容拒绝覆盖。 |
| Linux 与 Docker | 从桌面版通过 SSH 操作 Linux 虚拟机上的 Docker 19.03.12。验证容器停止、启动、重启和日志。最终版点选容器重启后自动刷新，独立读取日志确认第四次启动和 running 状态。另验证镜像列表和资源采样。资源采样展示命令原文，窄窗中会换行。 |
| 监控 | 本地 HTTP 服务连续两次未返回关键词后收到一次异常通知，恢复后收到一次恢复通知。核对通用 Webhook 和飞书格式。 |
| 账号 | 运行发布版的独立账号服务，签发测试兑换码，完成注册、兑换、第二次登录、跨会话上传拉取和退出。另验证重复兑换、版本冲突、订单归属和重复入账保护。 |
| 构建和自动化测试 | `cargo fmt --all --check`、`cargo check --locked --offline --all-targets`、`cargo build --release --locked --offline` 均通过。常规测试 54 项通过，0 项失败。依赖外部进程的 3 项默认跳过，已另行启动测试环境并全部通过。当前工具链未安装 Clippy，未运行该项 lint。 |

### 仍需要目标环境验证

- SQL Server 和 Oracle 已接入相应驱动路径，本轮检查了 SQL 生成和 PowerShell 语法。没有可用实例，尚未验证真实连接、事务和驱动类型转换。
- 未使用生产域名、真实飞书群、Cloudflare 账户或真实支付密钥。公网证书签发与续期、公开隧道、第三方通知送达及 Stripe 实际收款未做端到端验证。测试主机未装 Docker Compose 插件。
- 既有的其他模块没有逐项重跑全部组合。本次未接入 Xboard 官方服务，已有的官方会员权益无法在本应用中沿用。跨设备同步仅覆盖已保存的笔记。
