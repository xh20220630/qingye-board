# douyin-brige

青野桌面端的 Rust 观看清单与视频发现模块。GPUI 直接调用本包，无需配置额外程序或监听端口。点击原作品时使用系统浏览器。

## 正式桌面接入（Windows）

「设置 → 多账号管理」用手机在抖音官网扫码，核对公开抖音号后确认绑定。已经保留首次验证登录的用户可选「使用已有登录」。每次新扫码都使用独立目录，重复绑定、身份不符或取消不会替换旧登录。索引由青野通过 DPAPI 保存，WebView2 在自己的用户数据目录维护登录。青野不读取或转交网页 Cookie。

- [后台入口](src/webview/mod.rs) 通过 `webview` 特性启用。每次任务在独立 STA 线程上创建[静音宿主](src/webview/host.rs)。只有登录和安全验证时显示官网。任务结束后关闭控件，保留账号档案。
- 从官网「我的」页核对抖音号。推荐读取当前普通作品。账号搜索通过[站内搜索框](src/webview/search.js)逐词提交，选择视频分类。首批读取各词首屏，列表接近末尾后用 `fetch_page` 和同一查询的 `Cursor` [滚动网页或切换作品](src/webview/advance.js)。位置和去重记录仅在本次清单内使用。点赞和日期按卡片显示值解析，可能是近似值。排序只作用于当批结果。
- 应用层用账号 ID 和操作序号隔离结果。进度、取消、账号切换与本地记录见[桌面实现](../../src/app/entertainment/backend.rs)。筛选和记录适用于带原链接的作品。登录和站内搜索依赖官网页面结构及 WebView2 运行时。

## 免登录使用（方案 C）

```rust
use douyin_brige::{Discovery, Preference};

let mut discovery = Discovery::default();
let hits = discovery.search(&["Claude".into()], &[]);
assert!(!hits.is_empty());
discovery.toggle(&hits[0], Preference::Less);
let next = discovery.recommend(&[], 0);
assert!(next.iter().all(|item| item.id != hits[0].id));
```

- 每个本地档案维护独立的 `Discovery`，包含最多 500 条导入、200 条显式反馈和 100 个最近打开的编号。推荐每次最多 12 条。自动拦截不会写入反馈。
- 本地检索和推荐都能合并内置精选、手动导入和本档案最近一次公开检索的结果。精选文案为主题摘要，链接指向公开作品页，播放能力由抖音决定。
- 联网可选用 `PublicSearch::new(key)`，调用 [Tavily Search](https://docs.tavily.com/documentation/api-reference/endpoint/search)。桌面端通过 Windows DPAPI 加密保存本机共用的密钥。每个词一次基础查询，每次最多 8 个词，消耗服务额度。只接纳抖音作品链接，合并命中词，不提供点赞排序。该服务不接收抖音登录信息或本地反馈。
- 公开检索返回网页索引结果，网页日期可能缺失或与发布时间不同。青野按本地反馈排序，无法同步抖音首页的个性化推荐。

## WebView2 同窗结果验证（仅 Windows）

运行 `./packages/douyin-brige/check-webview.ps1 -Results`。脚本构建并启动独立的 [GPUI 示例](../../examples/douyin-view-check.rs)，无需登录开放平台或配置搜索密钥。此左右对照窗口仅用于调试。

- 左侧官网复用本机的独立 WebView2 档案。首次使用或登录过期时本人扫码，看到头像后进入推荐播放页，点击右侧「读取本页」。官网精选网格没有原链接时仅显示标题。
- 点击「搜索 AI」或启动时加 `-SearchAI`，在同一控件从官网首页[使用站内搜索框](src/webview/search.js)，选择「视频」分类。等待首屏加载期间不会重复提交。控件变化或超时时，可在官网手动搜索后点击「读取本页」，支持任意关键词。若遇登录或验证提示，先在官网处理。
- 遇到 HTTP 502 时显示「重新加载官网」。不会清空已有结果、切换档案或要求再次扫码。
- [页面桥接](src/open_check/visible.rs) 仅在抖音主站的首页、搜索或作品页调用固定的[可见内容读取脚本](src/webview/visible.js)。读取结果通过 WebView2 回调进入 Rust，再交给 GPUI。每次最多显示 16 条。当前播放器卡片如有公开作品编号，可据此构造作品地址并在左侧核对。无编号和原链接时保留标题预览，无标题时单独标明，未取得记录时保留旧列表。
- 只核对当前可见的一屏，没有后台翻页、接口重放或拦截请求。控制台记录状态与条数。关窗后清空本次结果，保留官网登录。未与青野正式账号、搜索历史或待看队列合并。

**登录存储**　两个交互验证入口共用当前 Windows 用户的一个 WebView2 档案，数据由 WebView2 管理。默认使用 `%LOCALAPPDATA%\GXboard-dev\douyin\webview\default\BrowserData`。若用户选择原地保留早期验证档案，同级配置目录中的 `retained.id` 只记录本应用创建的档案目录后缀，继续使用原位置。目录不可用会明确提示，避免悄悄换成空白档案。退出当前账号请使用官网的退出登录功能。登录状态以抖音的有效期和验证要求为准。

离线回归可运行 `cargo test -p douyin-brige --features webview-check` 和 `node --test packages/douyin-brige/tests/webview.test.mjs`。前者检查档案选择、导航错误和结果处理，后者用本地样例验证同名分类、搜索路径和域名限制。

## WebView2 扫码验证（仅 Windows）

在仓库根目录用 PowerShell 运行 `./packages/douyin-brige/check-webview.ps1`。加 `-Smoke` 只验证在相同临时档案下连续创建、关闭两次控件，不打开网页。该示例通过 `webview-check` 特性按需编译。为避免本机工作区目录启动时遇到的 0x80070005，脚本从当前用户的本地应用目录运行临时副本，退出后移除副本和诊断文件。

1. 官网加载后检查是否已有本人头像，需要登录时再扫码。确认后关闭窗口，按实际情况选择是否已登录。
2. 本人确认成功后，独立 HTTP 客户端向[视频搜索接口](https://developer.open-douyin.com/docs/resource/zh-CN/dop/develop/openapi/douyin-search-capability/aweme-dy-video-search/) 发起一次查询。未配置开放平台的 `DOUYIN_OPEN_CLIENT_TOKEN` 和 `DOUYIN_OPEN_DEVICE_ID` 时仅作无凭据对照。程序不读取网页 Cookie，不输出响应正文。短视频个性化推荐未找到可用的官方接口。
3. 可选择重开官网核对头像。窗口使用同一持久化档案，不会在「多账号管理」中新增账号。

见[真人验证结果](../../docs/DOUYIN-PLAN.md#webview2-真人扫码验证)。桌面程序无需开启对照示例特性。

## 原有账号接口（待实测）

上次取得二维码后首次查询状态时，抖音返回 `4031`。尚未通过真人扫码及会话恢复验收。仅依赖抖音账号的搜索与推荐联调仍暂停，详见[复测记录](../../docs/DOUYIN-PLAN.md#直连登录复测)。

```rust,no_run
use douyin_brige::{Bridge, LoginState, Result, SavedSession, SearchOptions};

async fn login(display: impl FnOnce(&[u8])) -> Result<SavedSession> {
    let mut bridge = Bridge::new()?;
    let mut qr = bridge.begin_login().await?;
    display(qr.png());
    loop {
        tokio::time::sleep(qr.poll_interval()).await;
        match qr.poll().await? {
            LoginState::Waiting | LoginState::Scanned | LoginState::Confirmed => {}
            LoginState::SignedIn(_) => return bridge.saved_session(),
            LoginState::Expired => return Err(douyin_brige::Error::QrExpired),
        }
    }
}

async fn videos(saved: &SavedSession, expected_uid: &str) -> Result<SavedSession> {
    let mut bridge = Bridge::restore(saved)?;
    let account = bridge.session(expected_uid).await?;
    let _suggestions = account.suggestions("AI").await?;
    let _channel = account.search_channel(&["GPT", "Claude"], SearchOptions::default()).await?;
    let _feed = account.recommendations().await?;
    bridge.saved_session()
}
```

- 每次扫码使用全新实例，二维码和轮询令牌只驻留内存。`begin_login` 在同一会话中访问主站、读取登录策略、获取二维码并立即查询状态，只有待扫码时返回 `Login`。如服务端返回 4031，登录策略、发码、首次状态查询和展示后的轮询分别返回 `LoginSetupBlocked`、`LoginBlocked`、`QrInitialCheckBlocked` 和 `QrCheckBlocked`。手机确认后只跟随允许的抖音 HTTPS 地址，逐跳检查，最多五次。取得会话并通过身份查询后才返回 `SignedIn`。界面核对 UID、重复绑定和原档案身份，用户最后确认才保存。
- `SavedSession` 可序列化，含敏感数据。只在加密存储中使用，禁止记录、明文落盘或同步。青野使用当前 Windows 用户的 DPAPI 保护整份独立档案。旧版账号保留原 UID 和规则，需重新扫码。不会读取或删除旧外部程序的会话文件。
- 每次恢复均对照调用方的 UID 并查询当前登录身份。请求成功后保存更新的会话。取消任务时丢弃本轮结果。账号移除时删除本地档案中的会话、偏好与记录，其他设备的登录不受影响。
- 单词搜索可用 `search_with_id` 传入上一页的 `next_offset` 和 `next_search_id`。多词检索逐词读取首页，去重、保留命中词，支持综合、最新或最多点赞。错误时停止后续请求，空响应和空结果分开处理。
- `WatchQueue` 每个账号单独构造。预览和试算不写历史，调用 `take_next` 后用 `drain_blocked` 取出实际跳过的条目。误拦可用 `restore_saved` 放回一次。推荐的顺序只对应青野清单。

## 验证

`cargo test --locked -p douyin-brige` 使用内存模拟响应，校验真实请求的域名、方法、参数、会话和错误处理。无需个人账号、网络服务或测试子进程。

`cargo test --locked -p douyin-brige --test live -- --ignored` 只手动验证匿名发码、即时查询、图片解码和一次定时轮询。二维码不展示、不保存。通过此测试后仍需本人扫码确认、核对 UID 和验证重启恢复。

## 实现参考

接口路径与返回结构参考 [douyin-mcp 的扫码流程](https://github.com/yunsur/douyin-mcp/blob/ad31354e6723e86fc0ee397ad62d93f8cdeffd11/douyin/login.go)、[账号核验](https://github.com/yunsur/douyin-mcp/blob/ad31354e6723e86fc0ee397ad62d93f8cdeffd11/douyin/api_session.go)和[搜索与推荐请求测试](https://github.com/yunsur/douyin-mcp/blob/ad31354e6723e86fc0ee397ad62d93f8cdeffd11/douyin/api_search_test.go)。网页接口可能变更，未包含上游模拟浏览器环境和处理平台安全挑战的实现。
