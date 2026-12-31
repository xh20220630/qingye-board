# 青野语音工作室

在青野桌面打开「语音工作室」，或按 Ctrl+K 搜索「声笺」。工作室在青野 Board 主窗口内运行，语音合成、视频取音和本地 API 共用同一个服务。点击黄色按钮可收起到 Dock，服务继续运行。点击红色按钮关闭工作室后服务退出，已保存的个人音色保留。提取和合成结果需要在关闭前导出。

## 安装

适用于 Windows x64。准备 WebView2 运行时和 uv。在仓库根目录执行以下命令。

```powershell
.\tools\install-voice.ps1
cargo run --locked -- --voice-studio
```

安装脚本创建独立的 Python 3.12 环境，安装 [requirements.txt](requirements.txt) 并校验两个分人模型。缺少网络连接时可设置 uv 本地缓存，另通过 `-ModelCache <目录>` 指定已下载的 [分割模型压缩包](https://github.com/k2-fsa/sherpa-onnx/releases/download/speaker-segmentation-models/sherpa-onnx-pyannote-segmentation-3-0.tar.bz2) 和 [说话人特征模型](https://github.com/k2-fsa/sherpa-onnx/releases/download/speaker-recongition-models/3dspeaker_speech_eres2net_base_sv_zh-cn_3dspeaker_16k.onnx)，保留原文件名。已安装的模型通过校验后直接复用。

| 位置 | 内容 |
| --- | --- |
| `%LOCALAPPDATA%\GXboard\voice-runtime` | 运行环境与两个离线分人模型，正式和开发版共用。桌面版可用 `QINGYE_VOICE_RUNTIME` 指向其他已准备的运行目录 |
| `%LOCALAPPDATA%\GXboard\voice` | 正式版的模型目录、录音、原文、偏好、API 密钥和 WebView2 档案。开发版用 `GXboard-dev\voice` |
| `%USERPROFILE%\.drawcast-agent\voice` | 只读使用现有 Drawcast 模型和录音，可由 `SHENGJIAN_VOICE_DIR` 指定 |
| `SHENGJIAN_HOME` | 可选的声笺 data 目录。源码工作台默认查找相邻声笺项目的 data。原音色只读，工作室使用独立的 API 密钥 |

模型目录中可以放入可信的 `breeze-tts-2-*.gguf` 和匹配的 `libbreeze.dll`，或 Kokoro 82M v1.0 的 `kokoro.onnx`。选择「合成模型 → 重新扫描」。安装脚本不下载 TTS 权重。个人音色复刻需要 Breeze。Kokoro 用于 CPU 预设音色。没有合成模型时也可以使用视频取音。

### 录音转写模型

自动填写「片段原文」和为长录音挑选合成样本都需要本机的中英流式 X-ASR 模型。安装脚本不下载 X-ASR 权重。工作室依次检查以下目录，使用首个同时含有 `encoder.int8.onnx`、`decoder.onnx`、`joiner.int8.onnx` 和 `tokens.txt` 的目录。

1. 环境变量 `QINGYE_ASR_MODEL_DIR` 指向的模型目录。
2. 语音运行目录下的 `models\assistant-asr`。默认运行目录为 `%LOCALAPPDATA%\GXboard\voice-runtime`，可由 `QINGYE_VOICE_RUNTIME` 指定。
3. 已安装的 `%LOCALAPPDATA%\Programs\Apellea\Hearing`，仅读取现有模型。

工作室的文件转写不调用 Windows 听写。缺少模型时，可先选择不超过 60 秒的片段并手动填写对应原文。配置好模型后重新启动工作室即可自动转写长录音。助手的实时听写和设备设置见[用语音提问](../../docs/ASSISTANT.md#用语音提问)。

## 启动排查

若内嵌界面报 WebView2 错误，但窗口提示本机服务已就绪，可以点「重新连接」，也可以点「复制临时密钥并打开浏览器」，在打开的本机页面粘贴连接。使用期间保留工作室窗口，关闭后临时密钥失效。请勿分享密钥。源码版出现 `0x80070005` 时可检查[程序启动目录](../../docs/DEVELOPMENT.md#webview2-拒绝访问)。

## 使用

- **合成进度与重试**　首次朗读会启动引擎并加载模型，波形区显示当前步骤与耗时。合成失败时，查看朗读按钮下方的提示，调整文稿、音色或模型后点「重新朗读」。失败或停止后，标有「上次结果」的音频仍可播放和导出。
- **工作区**　文稿和播放器在左侧，右侧可按名称或来源查找音色，按 Enter 选中首项，Esc 退出搜索。点击音色名称选择，点头像试听原声。合成模型位于文稿下方。工作台更新主题后无需重开窗口。
- **录制或导入**　支持 WAV、MP3、M4A、OGG、FLAC、WebM 等文件。单次上限 2 小时、1 GiB。录音结束、导入文件或将视频音轨「存为音色」后，工作室在本机自动转写整段。可直接保存，也可校对原文后再保存。修改起点或时长会重新转写，失败时可以重试。
- **选取范围**　导入 8 分钟的录音，默认选中全部 480 秒。要选其中 5 分钟，可将时长改为 300 秒，点「试听片段」核对。点「使用整段」恢复全部范围。工作室保留所选范围和对应的全部原文。选段超过 60 秒时，合成会自动使用其中清晰且与原文匹配的短样本。保存后可从详情导出完整的 24 kHz 单声道 WAV。
- **修改已有样例**　点「原声试听」旁的剪刀，或在音色库点「… → 编辑样例」。只可编辑工作室录制、导入或从音轨保存的音色。「定位合成样本」可直接选中长录音中上次实际用于合成的部分。
- **只保留一个人**　点「识别说话人」，逐行试听，点选要保留的人。默认自动判断人数、跳过重叠发言。若分错，可指定人数后重新识别。重叠说话、相似音色和背景声仍可能影响结果，保存前请试听。点「全部声音」可恢复选区中的其他声音。
- **裁切与保存**　拖过波形框选，拖动手柄或输入入点和出点微调。单击波形定位，空格试听，下载按钮导出选区 WAV。切换声音或调整范围后自动转写保留的发言。可校对原文或恢复上次保存。「保存修改」更新同一音色，下次朗读生效。完整录音始终保留，随时可以回到「全部声音」并全选。
- **青野 AI 回复音色**　打开音色详情，点「使用此音色朗读青野 AI 回复」。也可在助手空白且无引用时点声波图标，在「回复音色」中选择。连续对话和单条回答的朗读共用此选择，关闭工作室后仍有效。设置单独存放在个人目录下的 `assistant-voice.json`，不改变工作室的合成音色。在青野 AI 中开启「自动朗读文字回复」后，打字时也可直接听到回复，无需开启麦克风。点「恢复 Windows 系统语音」或删除已选的个人音色即可恢复默认。
- **朗读**　Ctrl+Enter 开始，Esc 可停止，播放支持暂停、跳转、倍速和静音。Breeze 单音色随模型回调播放，Kokoro 按文本片段输出，双声叠读按句对齐后输出。实时速度取决于硬件和模型。生成完成后导出 WAV 或只含 AAC 音轨的 MP4。试听倍速不影响文件。
- **抖音**　复制公开作品页面、带 `modal_id` 的搜索页网址或含 `v.douyin.com` 短链的分享文案，按 Enter 取音。使用公开分享页中的原视频，保留解说等声音。下载整个视频所需的时间和流量取决于文件大小，最长 2 小时、最大 1 GiB。
- **B 站**　支持普通 BV、av 视频和 `b23.tv` 分享链接。优先获取独立音轨，主地址不可用时尝试备用地址。多分 P 可先选集，或使用带 `?p=2` 等参数的链接直接选定。列表最多列出 30 集，更多分集请复制具体播放页地址。
- **其他网页与视频**　支持公开的 HTTP、HTTPS 文件直链和静态 HTML 里的 video、source 标签。网页最多 4 MiB，最多列出 30 个候选来源。工作室只请求相关网站及其媒体地址，不执行页面脚本、不读取浏览器登录信息。平台要求验证、仅限会员、试看或受保护的内容无法直接取音，请使用有权处理的本地文件。音频转换和分人均在本机完成。
- **说话人**　可将单个文件拖入视频取音页。提取后可自动判断人数或指定 1–20 人分轨。色条标出原视频中的发言时段，试听和导出会按顺序拼接同一人的发言。单击行选中，左侧按钮试听，右侧下载按钮直接导出。默认跳过检测到的重叠时段。相似音色、背景声和同时说话可能导致错分或串音。只使用本人或已获授权的录音。清除素材、闲置一小时或关闭服务会清理临时结果。

## 本机接口

桌面工作室优先使用 `http://127.0.0.1:17864`。端口被占用时自动选择空闲的本机端口，请以「本地 API」显示的地址为准。独立运行时端口固定，先关闭占用该端口的工作室，或用 `--port` 指定其他端口。

单独启动时运行 `& "$env:LOCALAPPDATA\GXboard\voice-runtime\py312\Scripts\python.exe" -B packages\voice-studio\server.py`。独立运行可通过 `QINGYE_VOICE_HOME` 改变个人目录。除页面资源与健康检查外，接口需要 `Authorization: Bearer <密钥>`。在工作室「本地 API」复制密钥或示例。密钥可用于读取录音、发起合成和删除自有录音，请妥善保管。

| 方法和地址 | 参数与返回 |
| --- | --- |
| GET /health、/v1/status、/v1/models、/v1/voices | 健康检查、引擎状态、模型与音色。`/v1/models` 可加 `?refresh=1`，返回的 `assistant_voice` 为回复音色 ID 或 `null` |
| POST /v1/voices/transcribe | multipart 上传 `audio`，可传 `start`、`duration`（秒）。默认整段，超出结尾时取到结尾。返回 `text`、完整时长 `seconds` 和实际的 `start`、`duration`。仅预览，不创建音色 |
| POST /v1/voices | 同样上传 `audio` 和选区，可传 `name` 及校对后的 `text`。省略或留空 `text` 会自动转写。长选区仍需自动选样。成功返回 `id` |
| GET /v1/voices/{id}/sample | 返回完整 WAV，加 `?reference=1` 返回合成实际使用的样本。`DELETE /v1/voices/{id}` 删除工作室自有录音 |
| GET /v1/voices/{id}/edit | 读取本机自有录音的版本 `revision`、总采样点数 `frames`、波形 `peaks` 及每格采样点数 `width`、原文 `text`、`first`、`end`、`speaker`。长选区另外返回合成样本 `sample` 的起止点与原文 |
| POST /v1/voices/{id}/speakers | 提交 JSON，包含 `revision`，可选 `count`（0 自动，1–20 指定人数）、`skip_overlap`（默认 true）。返回 `speakers`，每人含 `number` 和按时间排序的 `spans` |
| POST /v1/voices/{id}/preview、/transcribe | 两个接口均位于该音色路径下。提交 JSON `revision`、`first`、`end` 和可选的 `speaker`（上一步返回的一项，省略或 null 表示全部声音）。起止点及每个发言区间均为原录音 24 kHz 的整数采样点，含起点、不含终点。分别返回选区 WAV 或转写结果 `text` |
| PUT /v1/voices/{id} | 同一选区参数，另可传校对后的 `text`。更新当前样例，返回 `id` 与 `voice`。版本过期时需重新载入。原录音不变，保留的发言超过 60 秒时自动从中选取合成样本 |
| POST /v1/assistant/voice | 提交 JSON `{"voice":"音色 ID"}`，自动匹配已安装的合成模型。提交 `{"voice":null}` 恢复 Windows 系统语音。返回 `voice`，值为当前 ID 或 `null` |
| POST /v1/audio/speech | JSON 中传 input，或传 messages 数组，每条可指定 voice 和 text。可选 model、voice、voice_b、mix、pause_ms、response_format（mp4/wav/pcm）。`stream: true` 返回单声道 24 kHz、s16le PCM。流中断时丢弃未完成结果 |
| WS /v1/audio/stream | 使用 Bearer 请求头或子协议 sj-v1 与 bearer.密钥。start 创建单音色会话，收到 ready 后发送 text，flush 强制提交，end 结束，cancel 中止。音频为二进制帧，状态有 segment_end、done、cancelled 和 error |
| POST /v1/warmup、/v1/release | JSON 对象。预热可指定 model 和 voice。空闲三分钟自动释放 |
| POST /v1/media | JSON 的 url 或 multipart 的 file。网页或多分 P 返回 choices 数组，将所选 url 再次提交。成功返回 id、seconds，平台视频另外返回 platform、name |
| POST /v1/media/{id}/speakers | JSON 中的 count 默认为 0，skip_overlap 默认为 true。返回各说话人的 track、seconds 和原始起止时间段 segments |
| GET /v1/media/{id}/{track} | 下载 WAV，完整音轨用 original。DELETE /v1/media/{id} 清理这份素材 |

合成请求最多 3,000 字、80 条消息、15 分钟输出。Node.js 24 可直接使用 [client.mjs](client.mjs) 的 file、pcm、connect 和模型控制方法。pcm 将音频整理为 20 毫秒一帧，末帧可更短。

## 依赖与来源

工作室以本机声笺源码为基础，保留内置小林、阿远、Kokoro 预设和字符表。Breeze 使用 [v0.1.7 C 接口](https://github.com/HoppouAI/Breeze-TTS-2.cpp/tree/v0.1.7)，Kokoro 使用 [ONNX Runtime](https://github.com/microsoft/onnxruntime)、pypinyin 和 eSpeak NG。[FFmpeg](https://ffmpeg.org/) 由 imageio-ffmpeg 提供。离线分人采用 [sherpa-onnx](https://k2-fsa.github.io/sherpa/onnx/speaker-diarization/index.html) 的 pyannote segmentation 3.0 和 3D-Speaker ERes2Net 模型组合，参见[上游 Python 示例](https://github.com/k2-fsa/sherpa-onnx/blob/master/python-api-examples/offline-speaker-diarization.py)。
