# GXboard 0.8 集成测试

常规测试用 `cargo test --locked`。其中包含 SQLite、真实 HTTP、脚本、Webhook 和账号服务用例。以下三项需要额外进程，默认跳过。请在独立的 Windows 测试环境运行。不要连接现有业务库。测试会增删表、视图、索引和约束并上传测试文件。

## 下拉菜单与弹窗

在项目根目录按包名运行测试。测试包与桌面应用共享工作区锁文件和构建目录，单独启用 `test-support`。测试使用 GPUI 的虚拟窗口和可控时钟，不会打开桌面应用或读写用户工作区。

```powershell
cargo test --locked -p gxboard-menu-tests
cargo test --locked -p gxboard-menu-tests dialog::
```

## SSH、跳板与 SFTP

准备系统 OpenSSH 和 Python，测试环境使用 AsyncSSH 2.25.0 和 bcrypt。用 `cargo build --locked --release` 生成客户端。将以下命令连在同一个 PowerShell 窗口运行。端口 56392、56393 和 56394 必须空闲。

```powershell
$work = Join-Path ([IO.Path]::GetTempPath()) ("gx-ssh-" + [Guid]::NewGuid().ToString("N"))
New-Item -ItemType Directory -Path $work | Out-Null
$sid = [Security.Principal.WindowsIdentity]::GetCurrent().User.Value
icacls.exe $work /inheritance:r /grant:r "*${sid}:(OI)(CI)F"
if ($LASTEXITCODE -ne 0) { throw "无法建立专用测试目录" }
$python = (Get-Command python.exe).Source
$fixture = (Resolve-Path -LiteralPath '.\tests\loopback_ssh.py').Path
$service = Start-Process -FilePath $python -ArgumentList @('"' + $fixture + '" "' + $work + '"') -WindowStyle Hidden -PassThru
$env:GXBOARD_SSH_CONFIG = Join-Path $work 'ssh-config'
$env:GX_TEST_KEY = Join-Path $work 'client-key'
$env:GX_TEST_PROTECTED = Join-Path $work 'protected-key'
$env:GX_TEST_CLIENT = (Resolve-Path -LiteralPath '.\target\release\gxboard-studio.exe').Path
for ($i = 0; $i -lt 100; $i++) {
    if ($service.HasExited) { throw "请检查 Python 依赖和端口" }
    if ((Get-NetTCPConnection -State Listen -LocalPort 56393 -ErrorAction SilentlyContinue).OwningProcess -eq $service.Id) { break }
    Start-Sleep -Milliseconds 100
}
if ($i -eq 100) { throw "SSH 测试服务未就绪" }
$env:GX_TEST_SSH_PASSWORD = [IO.File]::ReadAllText((Join-Path $work 'ssh-secret'))
cargo test --locked remote:: -- --ignored --nocapture --test-threads=1
```

服务只监听回环地址。测试操作使用指定目录中的随机密钥、独立主机指纹文件和 SFTP 根目录。测试命令只允许返回固定的连接标记，Docker 和交互式 Shell 需要单独的 Linux 环境。

## 数据库

准备仅供本次测试的空数据库和有建表权限的专用用户。依次设置下列环境变量。测试固定访问 127.0.0.1，每次只运行一个实例。多个测试共用同一数据库时，依次运行以避免测试对象重名。

| 环境变量 | 取值 |
| --- | --- |
| `GX_TEST_ENGINE` | `postgres`、`mariadb` 或 `mysql` |
| `GX_TEST_PORT` | 数据库端口。测试 SSH 服务仅允许转发数据库端口 56397、56398、56399 |
| `GX_TEST_DB` | 空的测试库名称 |
| `GX_TEST_USER` 和 `GX_TEST_PASSWORD` | 测试实例的用户名和密码 |
| `GX_TEST_DB_TUNNEL` | 直连时移除此变量。使用上面的 SSH 环境时填写 `password` 或 `key` |

```powershell
cargo test --locked network_grid_round_trip -- --ignored --nocapture
```

MariaDB 和 MySQL 的临时表显式选用 InnoDB 和 utf8mb4，以便在默认使用 latin1 的服务器验证中文写入和事务。测试会先制造一次数据冲突，断言回滚后所有数据与原值一致，再提交成功的一批并回读。测试成功时会删除建好的表。中断时请直接丢弃专用测试数据库。

## 结束

若启动了上述 SSH 服务，请在同一窗口通知它退出。该服务也会在约一小时后自行停止。

```powershell
Set-Content -LiteralPath (Join-Path $work 'stop-ssh') -Value 'stop'
$service.WaitForExit(5000)
```

关闭测试数据库，结束本次 PowerShell 会话，按本机的临时文件管理方式清理该次测试的专用目录。目录含一次性凭据，不应提交或与发布包一同分发。
