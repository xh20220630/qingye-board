use super::*;
use std::sync::LazyLock;

// 只接管当前场次的独立问题。指定其他主播、回看历史或要求开播都不能当作状态查询。
pub(super) fn live_question(request: &str, refs: &[Resource]) -> bool {
    static QUERY: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(concat!(
            r"(?i)^(?:请问|请|麻烦|可以|能否|帮我|帮忙|给我|告诉我|我想知道|(?:确认|查看|查询|看|查|检查|检测)(?:一下|下)?|",
            r"看看|查查|当前|现在|目前|此刻|我|自己|这边|的|本机|本地|",
            r"青野直播间|直播间|抖音直播伴侣|直播伴侣|(?:在)?(?:抖音|b站|bilibili|哔哩哔哩)(?:上)?|[，,])*",
            r"(?:(?:是否|是不是|有没有|还|已经|有|正在|在不在|在)*(?:开播|开着直播|开直播|直播|在播)(?:中|了|没有|没|着)*",
            r"|(?:直播|开播)(?:状态|情况)(?:如何|怎么样|是什么)?)",
            r"(?:吗|么|嘛|呢|呀|啊|吧)*[。？?！!.]*$"
        )).unwrap()
    });
    let text = request.split_whitespace().collect::<String>();
    refs.iter()
        .all(|r| r.page == 9 && r.kind == "page" && r.excerpt.is_none())
        && QUERY.is_match(&text)
        && [
            "是否",
            "是不是",
            "有没有",
            "在不在",
            "在播",
            "在直播",
            "开播了",
            "直播了",
            "开播没",
            "直播没",
            "状态",
            "情况",
            "直播中",
            "开播吗",
            "直播吗",
            "开播？",
            "开播?",
        ]
        .iter()
        .any(|s| text.contains(s))
}

fn scope(name: &str) -> Option<(&'static str, usize, &'static str)> {
    Some(match name {
        "连接" | "工作台连接" => ("连接", 0, "connection"),
        "主机" | "服务器" | "服务器连接" => ("服务器", 2, "server"),
        "站点" | "部署站点" => ("站点", 2, "site"),
        "监控" | "网站监控" | "监控项" => ("监控项", 2, "monitor"),
        "笔记" | "本地笔记" | "笔记文档" | "已保存笔记" => {
            ("已保存笔记", 6, "notes")
        }
        "设置项" | "设置分类" => ("设置分类", 7, "section"),
        _ => return None,
    })
}

// 只匹配单独询问清单或数量的句子，不能吞掉限定条件、否定或后续操作。
pub(super) fn listing(request: &str) -> Option<String> {
    static QUERY: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(concat!(
            r"^(?:请问|请|帮我|麻烦|给我|告诉我|列出|列一下|展示|显示|查看|查询|查一下|看看|看一下|",
            r"当前|目前|现在|我|你|的|本地|工作台|系统|[青清][野叶也]|里|中|面|保存的|已保存|已配置|添加了|",
            r"全部|所有|一共|总共|都|有|哪些|几个|多少个|多少条|几条|几台|多少台|多少)*",
            r"(?P<subject>.+?)(?:有|是|都|一共|总共|哪些|多少|几个|多少个|多少条|几条|几台|多少台|",
            r"列表|清单|数量|名字|名称|呢|吗|呀|啊|列出来|列一下|给我|看看)*$"
        )).unwrap()
    });
    let text = request
        .split_whitespace()
        .collect::<String>()
        .to_lowercase();
    let text = text.trim_end_matches(['。', '？', '?', '!', '！', '.']);
    let count = ["多少", "几个", "几条", "几台", "数量"]
        .iter()
        .any(|q| text.contains(q));
    if !count
        && ![
            "哪些",
            "列表",
            "清单",
            "列出",
            "列一下",
            "显示",
            "展示",
            "查看",
            "看看",
            "查一下",
            "查询",
        ]
        .iter()
        .any(|q| text.contains(q))
    {
        return None;
    }
    let captures = QUERY.captures(text)?;
    let subject = &captures["subject"];
    let name = match subject {
        "功能" | "内置功能" | "内置命令" | "工作区功能" => "功能",
        "应用" | "桌面应用" | "内置应用" => "应用",
        _ => scope(subject)?.0,
    };
    Some(if count {
        format!("{name} 数量")
    } else {
        name.into()
    })
}

impl GxboardApp {
    pub(super) fn workspace_catalog(&self, input: &str) -> Output {
        let (name, count) = input
            .trim()
            .strip_suffix(" 数量")
            .map_or((input.trim(), false), |s| (s, true));
        let name = name.split_whitespace().collect::<String>().to_lowercase();
        if matches!(name.as_str(), "应用" | "桌面应用" | "内置应用") {
            let apps = DesktopApp::ALL
                .into_iter()
                .filter(|app| !matches!(app, DesktopApp::Home | DesktopApp::Library))
                .map(DesktopApp::name)
                .collect::<Vec<_>>();
            let mut text = format!("青野桌面有 **{}** 个应用。", apps.len());
            if !count {
                text.push_str(&format!(
                    "\n\n{}。\n\n直接说「帮我打开笔记」即可打开应用。",
                    apps.join("、")
                ));
            }
            return Ok(text);
        }
        if matches!(
            name.as_str(),
            "娱乐" | "entertainment" | "抖音" | "直播" | "青野直播间"
        ) {
            return Ok(if count {
                let total = TOOLS.iter().filter(|t| t.page == 9).count();
                format!("娱乐模块已接入 **{total}** 个内置命令。")
            } else {
                "查询当前直播状态请直接使用 `live_status`，无需打开直播间或指定资源。".into()
            });
        }
        if name == "功能" {
            let mut text = format!("助手已接入 **{}** 个内置命令。", TOOLS.len());
            if !count {
                for (page, app) in DesktopApp::ALL.iter().enumerate() {
                    let titles = TOOLS
                        .iter()
                        .filter(|t| t.page == page)
                        .map(|t| t.title)
                        .collect::<Vec<_>>();
                    if !titles.is_empty() {
                        text.push_str(&format!("\n\n**{}**　{}", app.name(), titles.join("、")));
                    }
                }
            }
            return Ok(text);
        }
        let (title, page, kind) = scope(&name).ok_or("请指定要查看的资源类型")?;
        let mut seen = HashSet::new();
        let rows = self
            .assistant_resources(page)
            .into_iter()
            .filter(|r| r.matches(kind) && seen.insert((r.kind.clone(), r.id.clone())))
            .collect::<Vec<_>>();
        let mut text = format!("{title}共 **{}** 项。", rows.len());
        if count || rows.is_empty() {
            return Ok(text);
        }
        let labels = rows
            .iter()
            .take(100)
            .map(|r| vec![clip(&r.label, 160)])
            .collect::<Vec<_>>();
        text.push_str("\n\n");
        text.push_str(&table(&["名称".into()], &labels));
        if rows.len() > labels.len() {
            text.push_str("\n仅展示前 100 项。");
        }
        Ok(text)
    }
}
