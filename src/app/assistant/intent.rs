use super::{KEYS, Resource, SECTIONS, SETTINGS_KEYS, page};
use regex::Regex;
use std::sync::LazyLock;

type Command = (&'static str, &'static str);

fn after<'a>(s: &'a str, terms: &[&str]) -> Option<&'a str> {
    terms.iter().find_map(|term| s.strip_prefix(term))
}

fn destination(name: &str) -> Option<Command> {
    let name = match name {
        "工作台" | "青野桌面" | "工作台桌面" | "首页" => "桌面",
        "投屏" | "清野投屏" | "手机投屏" | "文件互传" | "设备管理" => "青野设备",
        "画布" | "青野逻辑画布" => "逻辑画布",
        "青野书签" => "浏览器书签",
        "本地项目" | "本机tcp项目" => "本机项目",
        "最近使用" | "最近使用和收藏" => "最近使用与收藏",
        "抖音" => return Some(("navigate", "娱乐 / 抖音")),
        "青野直播间" | "直播间" => return Some(("navigate", "娱乐 · 抖音 / 青野直播间")),
        "ai设置" | "助手设置" => return Some(("settings", "ai")),
        _ => name,
    };
    if let Some(index) = page(name) {
        return Some(("open", KEYS[index]));
    }
    let section = name.strip_suffix("设置").unwrap_or(name);
    SECTIONS
        .iter()
        .position(|s| s.replace(' ', "").eq_ignore_ascii_case(section))
        .map(|i| ("settings", SETTINGS_KEYS[i]))
}

// 仅将完整的单个祈使句映射到固定工具和固定参数。引用、资源名和用户自由输入不参与参数拼装。
pub(super) fn command(request: &str, refs: &[Resource]) -> Option<Command> {
    if !refs.is_empty() || request.len() > 256 || request.contains(['\n', '\r']) {
        return None;
    }
    let text = request
        .split_whitespace()
        .collect::<String>()
        .to_ascii_lowercase();
    let text = text.trim_end_matches(['。', '！', '!', '.']);
    let text = text.strip_suffix('吧').unwrap_or(text);
    let text = after(
        text,
        &["你好，", "你好,", "青野，", "青野,", "清野，", "清野,"],
    )
    .unwrap_or(text);
    let text = after(text, &["麻烦你", "麻烦", "请你", "请"]).unwrap_or(text);
    let text = after(text, &["帮我", "帮忙", "替我", "给我", "我要", "我想"]).unwrap_or(text);

    static WINDOW: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(concat!(
            r"^(?:(?:把|将)?(?:当前的?|这个|前台的?)?(?:应用窗口|窗口|应用)(最小化|收起|最大化|还原|恢复原大小)",
            r"|(最小化|收起|最大化|还原)(?:当前的?|这个|前台的?)?(?:应用窗口|窗口|应用))$",
        )).unwrap()
    });
    if let Some(captures) = WINDOW.captures(text) {
        return match captures.get(1).or_else(|| captures.get(2))?.as_str() {
            "最小化" | "收起" => Some(("window", "minimize")),
            "最大化" => Some(("window", "maximize")),
            "还原" | "恢复原大小" => Some(("window", "restore")),
            _ => None,
        };
    }

    static DOCK: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(concat!(
            r"^(?:把|将)?(?:dock栏?|程序坞|停靠栏|导航栏)(?:移动?|放|放置|切换|换|调|调整|改|设置|设)",
            r"(?:到|至|在|为|成)(?:屏幕)?(左侧|左边|侧边|顶部|上方|上边|底部|下方|下边)$",
        )).unwrap()
    });
    if let Some(captures) = DOCK.captures(text) {
        return match &captures[1] {
            "左侧" | "左边" | "侧边" => Some(("layout", "side")),
            "顶部" | "上方" | "上边" => Some(("layout", "top")),
            "底部" | "下方" | "下边" => Some(("layout", "bottom")),
            _ => None,
        };
    }

    static THEME: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(concat!(
            r"^(?:(?:把|将)?(?:主题|外观|界面))?(?:切换至|切换到?|切到|改成|改为|换成|换到|设为|设置为|启用|打开|使用)",
            r"(深色|暗色|夜间|浅色|亮色|日间|跟随系统)(?:模式|主题|外观)?$",
        )).unwrap()
    });
    if let Some(captures) = THEME.captures(text) {
        return match &captures[1] {
            "深色" | "暗色" | "夜间" => Some(("theme", "dark")),
            "浅色" | "亮色" | "日间" => Some(("theme", "light")),
            "跟随系统" => Some(("theme", "system")),
            _ => None,
        };
    }
    match text {
        "显示桌面" | "显示青野桌面" => return Some(("open", "home")),
        "开启减少动效" | "启用减少动效" | "打开减少动效" | "减少动效" => {
            return Some(("motion", "on"));
        }
        "关闭减少动效" | "恢复动效" => return Some(("motion", "off")),
        "主题跟随系统" => return Some(("theme", "system")),
        _ => {}
    }
    let target = after(
        text,
        &[
            "打开",
            "启动",
            "进入",
            "前往",
            "转到",
            "切换到",
            "切换至",
            "切到",
            "回到",
            "返回到",
            "返回",
        ],
    )?;
    destination(target.strip_prefix("一下").unwrap_or(target))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::assistant::{Run, tool};

    #[test]
    fn explicit_actions_use_the_same_commands_as_the_model() {
        let schemas = Run::default().schemas();
        for (request, name, input) in [
            ("帮我打开语音工作室", "open", "voice"),
            ("请帮我打开一下青野投屏！", "open", "cast"),
            ("打开青野设备", "open", "cast"),
            ("切换到逻辑画布", "open", "canvas"),
            ("打开浏览器书签", "open", "bookmarks"),
            ("进入本机项目", "open", "projects"),
            ("打开最近使用与收藏", "open", "library"),
            ("打开青野直播间", "navigate", "娱乐 · 抖音 / 青野直播间"),
            ("返回桌面", "open", "home"),
            ("帮我显示桌面", "open", "home"),
            ("最小化当前应用窗口", "window", "minimize"),
            ("把当前窗口最大化", "window", "maximize"),
            ("将当前的窗口还原", "window", "restore"),
            ("请切换到深色模式。", "theme", "dark"),
            ("把主题设置为浅色", "theme", "light"),
            ("主题跟随系统", "theme", "system"),
            ("开启减少动效", "motion", "on"),
            ("把 Dock 移到左侧", "layout", "side"),
            ("请把程序坞放在底部", "layout", "bottom"),
            ("把导航栏移动到顶部", "layout", "top"),
        ] {
            assert_eq!(command(request, &[]), Some((name, input)), "{request}");
            let schema = schemas
                .iter()
                .find(|s| s["function"]["name"] == name)
                .unwrap();
            if let Some(values) =
                schema["function"]["parameters"]["properties"]["input"]["enum"].as_array()
            {
                assert!(values.iter().any(|v| v == input), "{request}");
            }
            assert!(tool(name).unwrap().target.is_empty());
        }
        assert_eq!(command("打开 AI 助手设置", &[]), Some(("settings", "ai")));
        for (index, key) in KEYS.iter().enumerate() {
            let request = format!("打开{}", crate::app::assistant::page_name(index));
            assert_eq!(command(&request, &[]), Some(("open", *key)));
        }
    }

    #[test]
    fn questions_negations_multi_step_text_and_references_never_dispatch_locally() {
        for request in [
            "打开笔记？",
            "请问怎么打开语音工作室",
            "可以返回桌面吗",
            "不要显示桌面",
            "窗口最大化了吗",
            "帮我看看怎么切换到深色模式",
            "别打开青野投屏",
            "请不要最小化窗口",
            "不要切换到深色模式",
            "把 Dock 移到左侧可以吗",
            "把 Dock 移到右侧",
            "打开设置并切换到深色模式",
            "打开笔记\n返回桌面",
            "返回桌面，然后打开服务器",
            "打开笔记《工作清单》",
            "启动 PowerShell",
            "关闭当前窗口",
            "还原",
            "打开数据库",
            "打开接口测试",
            "打开软件服务",
            "打开 AI 工具集",
            "/open notes",
        ] {
            assert_eq!(command(request, &[]), None, "{request}");
        }
        let refs = [Resource::new(5, "bookmark", "link", "打开笔记")];
        assert_eq!(command("返回桌面", &refs), None);
    }

    #[cfg(feature = "workspace-tests")]
    #[gpui::test]
    fn local_actions_honor_review_and_do_not_retarget_after_switching_apps(
        cx: &mut gpui::TestAppContext,
    ) {
        use crate::app::{
            DesktopApp, GxboardApp,
            assistant::{Args, Mode},
        };
        use gpui::AppContext;
        let board = cx.new(|cx| {
            let mut app = GxboardApp::from_workspace(Default::default(), Default::default(), cx);
            app.features.assistant.hint_off = true;
            app.state.assistant.mode = Mode::ReadOnly;
            app.features.forms.chat_input = "帮我打开笔记".into();
            app.send_ai_message(cx);
            assert!(app.desktop.active().is_none());
            assert!(app.state.messages.last().unwrap().content.contains("只读"));
            app.state.assistant.mode = Mode::Ask;
            app.features.forms.chat_input = "帮我打开笔记".into();
            app.send_ai_message(cx);
            assert!(app.features.assistant.task.as_ref().unwrap().review);
            assert!(app.desktop.active().is_none());
            app.approve_batch(true, cx);
            app
        });
        cx.run_until_parked();
        board.update(cx, |app, cx| {
            assert_eq!(app.desktop.active(), Some(DesktopApp::Notes));
            app.features.forms.chat_input = "把当前窗口最大化".into();
            app.send_ai_message(cx);
            let task = app.features.assistant.task.as_ref().unwrap();
            assert!(task.review && task.queue.front().unwrap().preview().contains("笔记"));
            app.open_desktop_app(DesktopApp::Projects, cx);
            app.approve_batch(true, cx);
        });
        cx.run_until_parked();
        board.update(cx, |app, cx| {
            assert!(!app.desktop.maximized(DesktopApp::Projects));
            assert!(!app.desktop.maximized(DesktopApp::Notes));
            assert!(
                app.state
                    .messages
                    .last()
                    .unwrap()
                    .content
                    .contains("未执行")
            );
            assert!(
                app.prepare(
                    tool("window").unwrap(),
                    Args {
                        input: "close".into(),
                        ..Default::default()
                    },
                    "model".into(),
                    &[]
                )
                .is_err()
            );
            app.state.assistant.mode = Mode::ReadOnly;
            for request in ["最小化当前窗口", "显示桌面"] {
                app.features.forms.chat_input = request.into();
                app.send_ai_message(cx);
                assert!(app.state.messages.last().unwrap().content.contains("只读"));
                assert_eq!(app.desktop.active(), Some(DesktopApp::Projects));
            }
            app.state.assistant.mode = Mode::Auto;
            app.features.assistant.follow = true;
        });
        for (request, expected, maximized) in [
            ("把 Dock 移到左侧", Some(DesktopApp::Projects), false),
            ("最大化当前窗口", Some(DesktopApp::Projects), true),
            ("/window maximize", Some(DesktopApp::Projects), true),
            ("把当前窗口还原", Some(DesktopApp::Projects), false),
            ("收起窗口", Some(DesktopApp::Notes), false),
            // 单独收起的本机项目不会随笔记一起恢复。
            ("显示桌面", None, false),
            ("打开笔记", Some(DesktopApp::Notes), false),
            ("/window minimize", None, false),
            ("/open 本机项目", Some(DesktopApp::Projects), false),
            ("打开笔记", Some(DesktopApp::Notes), false),
            // 显示桌面只暂时隐藏两层，再打开本机项目会将它移到笔记前方。
            ("返回桌面", None, false),
            ("/open 本机项目", Some(DesktopApp::Projects), false),
            ("最小化当前应用", Some(DesktopApp::Notes), false),
        ] {
            board.update(cx, |app, cx| {
                app.features.forms.chat_input = request.into();
                app.send_ai_message(cx);
            });
            cx.run_until_parked();
            board.read_with(cx, |app, _| {
                assert!(app.features.assistant.task.is_none());
                assert_eq!(app.desktop.active(), expected, "{request}");
                assert_eq!(app.desktop.maximized(DesktopApp::Projects), maximized);
                assert!(app.desktop.open(DesktopApp::Projects));
                assert!(app.desktop.open(DesktopApp::Notes));
                assert_eq!(app.state.settings.layout, "side");
                let reply = app.state.messages.last().unwrap();
                assert!(reply.endpoint.is_empty() && reply.content.contains("已"));
            });
        }
    }
}
