# 青野 Board 集成测试

在仓库根目录运行 `cargo test --locked` 做常规检查，包含笔记、书签、账号、站点监控和 Webhook 用例。桌面交互测试需启用 `workspace-tests`。依赖本地 SSH 服务或额外模型的用例见下文。

## 工作台与直播间

桌面测试使用 GPUI 虚拟窗口和临时工作区，本机项目使用空快照。测试检查从启动台打开应用、拖动标题栏、调整窗口大小、最大化与还原、最小化到 Dock、重新打开和关闭，并确认这些操作只使用一个宿主窗口。三种 Dock 位置都要验证笔记可见范围、应用切换和键盘操作。草稿用例覆盖退出前暂存失败与恢复。

运行第一条命令可检查桌面交互。第二条覆盖完整工作区，包括逻辑画布、书签导入、娱乐和配置迁移。迁移测试使用临时的 `state-v8.json`，检查保存到 `state-v9.json` 后原文件保持不变。

```powershell
cargo test --locked -p gxboard --features workspace-tests workspace_tests::
cargo test --locked -p gxboard --features workspace-tests
```

直播适配器使用本地模拟帧和会话，无需开播。B 站测试使用虚构凭据与内存套接字。服务器脚本使用模拟数据，无需连接真实主机。

```powershell
node --test tests/live.test.mjs tests/live-streams.test.mjs
python -B -m unittest discover -s tests -p "*_test.py"
```

## 行为记录器

通用库可独立测试，包含跨设备样例、时序约束、每日切片、在线预测与 JSONL。Windows 端常规测试用合成观察和临时库，覆盖脱敏、增量恢复、压缩、画像与项目识别。项目用例会创建短时的本地回环监听。

```powershell
cargo test --locked -p qingye-activity-core --all-features
cargo test --locked --bin qingye-activity
```

在包含 `qingye-activity.exe` 和 `qingye-protocol.exe` 的发行目录上运行进程级验收。用例只在新建的临时目录内写合成数据，比较两个入口的输出，检查同名文件、输入错误和重复会话不会覆盖原文件或留下临时明文。

```powershell
$env:QINGYE_ACTIVITY_BIN_DIR = "发行目录的绝对路径"
python -B tests/activity_exports_test.py
```

手动验收在空白临时目录完成。`preview_journal` 只创建模拟历史，目标目录必须尚不存在。请在独立的 PowerShell 会话运行，关闭测试进程后退出该终端，避免后续程序继承临时目录。

```powershell
$env:QINGYE_ACTIVITY_REVIEW = Join-Path $env:TEMP ("activity-review-" + [guid]::NewGuid())
cargo test --locked --bin qingye-activity -- --ignored --exact activity::tests::preview_journal
$env:QINGYE_ACTIVITY_NARROW = "1"
cargo run --locked -p gxboard --features workspace-tests --bin qingye-activity -- preview
```

交互预览仅在启用 `workspace-tests` 的调试构建中可用，使用合成输入，窗口运行在主线程。省略 `QINGYE_ACTIVITY_NARROW` 时以常规尺寸打开。

以下可选测试需要本机 Windows 文字识别语言。测试只接受名为 `activity-sample.exe` 且标题为 `Activity sample` 的前台样例窗。在第一个终端编译样例并运行测试，测试开始后在 20 秒内从另一个终端打开刚编译的样例，保持前台直至结束。样例自行切换列表与中英文内容，预期出现应用、选中项和内容切换三个节点。等待期间不应让机器进入空闲。

```powershell
$dir = New-Item -ItemType Directory -Path (Join-Path $env:TEMP ("activity-window-" + [guid]::NewGuid()))
$sample = Join-Path $dir.FullName "activity-sample.exe"
& "$env:WINDIR\Microsoft.NET\Framework64\v4.0.30319\csc.exe" /nologo /target:winexe /codepage:65001 /out:$sample /r:System.Drawing.dll /r:System.Windows.Forms.dll tests\activity\WindowFixture.cs
Write-Output $sample
cargo test --locked --bin qingye-activity -- --ignored --exact activity::capture::tests::isolated_foreground_sample --nocapture
```

检查浏览器时，运行下面的测试后，在 30 秒内点击样例窗右上角的「网页」。样例仅在点击后监听随机本机回环端口，通过系统默认浏览器打开静态页。保持页面在 Windows 前台，等待当前地址识别。浏览器调试工具的标签内焦点不等于系统前台。关闭样例窗会结束监听。

```powershell
cargo test --locked --bin qingye-activity -- --ignored --exact bookmarks::browser::tests::foreground_fixture_returns_only_the_host --nocapture
```

更多界面场景见[足迹验收](../docs/UX-ACCEPTANCE.md#青野足迹)。

## 助手语音输入

Rust 用例覆盖听写、语音操作确认、失焦退出，并用独立测试进程验证多轮回复朗读复用、逐条传输和进程树清理。Python 用例以模拟的录音设备和识别器验证缓冲区释放、静音、超时、取消和跨轮复用，均无需开启麦克风或播放音频。设备验收见[青野 AI 浮层](../docs/UX-ACCEPTANCE.md#青野-ai-浮层)。

```powershell
cargo test --locked -p gxboard --features workspace-tests -- assistant::speech::tests assistant::voice::tests
$python = Join-Path $env:LOCALAPPDATA 'GXboard\voice-runtime\py312\Scripts\python.exe'
& $python -B -X utf8 tests\assistant_asr_test.py
```

## 语音工作室

平台取音测试用本地录音模拟远端媒体，不访问真实网站。覆盖抖音分享页、搜索页作品编号、短链跳转、B 站分 P 和备用音轨、权限与不完整响应、下载进度隔离及清理。实机验收时另用可公开播放且有权使用的视频，核对标题、完整时长与分轨结果。

启动用例覆盖桌面端口冲突时自动换端口、独立服务端口冲突时报错、临时会话鉴权和跨端口请求拦截。应用内窗口的切换、恢复和关闭步骤见[语音工作室验收](../docs/UX-ACCEPTANCE.md#青野语音工作室验收)。

`voice_reference_test.py` 模拟识别器，检查模型查找顺序、长录音分块、两小时末尾的人声、选区与样本对齐、取消和静音。`voice_test.py` 通过本机接口验证 8 分钟录音选取 300 秒、全文校对、留空转写、实际合成样本，以及回复音色与工作室选择相互独立、删除后恢复系统语音。多轮朗读用例还会切换同名的个人音色和预设音色，再切换引擎，核对复用和释放顺序。实际识别效果需要[本机 X-ASR 模型](../packages/voice-studio/README.md#录音转写模型)。

样例剪辑用例核对跨发言裁切、重叠排除、试听与合成样本的逐字节一致性、长音轨自动选样映射、重新打开、原录音和回复音色保留。无效选区、静音、转写失败和旧版本写入不得修改原样例。已安装两个分人模型时还会交替拼接小林和阿远的预设录音，用实际模型核对四次发言归属。

语音引擎用例检查桌面管道的退出通知和进程启动超时。设置 `QINGYE_TEST_TTS=1` 后，会另起带 `--stdio` 的服务，在标准输入保持打开时实际合成 Breeze 语音、导出 WAV，再关闭写端检查服务退出。Windows 下还需从 Rust 工作台验收只读管道与界面操作。

先运行 `.\tools\install-voice.ps1`。基础用例在临时目录内验证网页候选、直链 MP4、本地服务鉴权、重叠时段、分轨失败恢复、WebM 录音保存和 WAV、MP4 导出。四人中文样本取自 [sherpa-onnx 发布页](https://github.com/k2-fsa/sherpa-onnx/releases/download/speaker-segmentation-models/0-four-speakers-zh.wav)。合成用例需已有 Breeze、Kokoro 及匹配的运行库，使用内置预设与 CPU。两小时边界测试用预设录音补静音构造 FLAC，临时目录需约 700 MiB 空间。省略对应环境变量可跳过可选用例。

```powershell
$python = Join-Path $env:LOCALAPPDATA 'GXboard\voice-runtime\py312\Scripts\python.exe'
$env:QINGYE_FOUR_SPEAKERS = 'D:\samples\0-four-speakers-zh.wav'
$env:QINGYE_TEST_TTS = '1'
$env:QINGYE_TEST_LONG = '1'
& $python -B -X utf8 tests\voice_reference_test.py
& $python -B -X utf8 tests\voice_test.py
node --check packages/voice-studio/web/app.js
node --check packages/voice-studio/web/workbench.js
node --check packages/voice-studio/web/extract.js
node --check packages/voice-studio/web/editing.js
```

## 下拉菜单与弹窗

测试包与桌面应用共享锁文件和构建目录，单独启用 `test-support`。它用 GPUI 虚拟窗口和可控时钟检查菜单定位、键盘操作、弹窗退场与小窗滚动，还会检查文本末尾的光标定位。应用窗口的红黄绿控制钮由上面的桌面交互测试覆盖。

```powershell
cargo test --locked -p gxboard-menu-tests
cargo test --locked -p gxboard-menu-tests dialog::
```

## SSH、跳板与 SFTP

准备系统 OpenSSH 和 Python，测试环境使用 AsyncSSH 2.25.0 和 bcrypt。用 `cargo build --locked --release` 生成客户端。将以下命令连在同一个 PowerShell 窗口运行。端口 56392、56393 和 56394 必须空闲。

```powershell
$target = (cargo metadata --locked --no-deps --format-version 1 | ConvertFrom-Json).target_directory
$env:GX_TEST_CLIENT = (Resolve-Path -LiteralPath (Join-Path $target 'release\gxboard-studio.exe')).Path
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
for ($i = 0; $i -lt 100; $i++) {
    if ($service.HasExited) { throw "请检查 Python 依赖和端口" }
    if ((Get-NetTCPConnection -State Listen -LocalPort 56393 -ErrorAction SilentlyContinue).OwningProcess -eq $service.Id) { break }
    Start-Sleep -Milliseconds 100
}
if ($i -eq 100) { throw "SSH 测试服务未就绪" }
$env:GX_TEST_SSH_PASSWORD = [IO.File]::ReadAllText((Join-Path $work 'ssh-secret'))
cargo test --locked remote:: -- --ignored --nocapture --test-threads=1
```

服务只监听回环地址，只允许向本机测试 SSH 端口 56392 转发。测试操作使用指定目录中的随机密钥、独立主机指纹文件和 SFTP 根目录。测试命令只允许返回固定的连接标记，Docker 和交互式 Shell 需要单独的 Linux 环境。

## 结束

若启动了上述 SSH 服务，请在同一窗口通知它退出。该服务也会在约一小时后自行停止。

```powershell
Set-Content -LiteralPath (Join-Path $work 'stop-ssh') -Value 'stop'
$service.WaitForExit(5000)
```

结束本次 PowerShell 会话，按本机的临时文件管理方式清理该次测试的专用目录。目录含一次性凭据，不应提交或与发布包一同分发。
