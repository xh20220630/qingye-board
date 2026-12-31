use super::*;
use serde_json::{Value, json};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Risk {
    Read,
    Write,
    Critical,
    Interactive,
}
use Risk::*;
#[derive(Clone, Copy, Debug)]
pub struct Tool {
    pub page: usize,
    pub name: &'static str,
    pub title: &'static str,
    pub target: &'static str,
    pub input: &'static str,
    pub risk: Risk,
    pub sensitive: bool,
}
pub const KEYS: [&str; DesktopApp::ALL.len()] = [
    "home",
    "canvas",
    "server",
    "voice",
    "cast",
    "bookmarks",
    "notes",
    "settings",
    "projects",
    "entertainment",
    "images",
    "library",
    "activity",
];

macro_rules! register {
    ($($page:literal => [$($name:ident $title:literal $target:literal $input:literal $risk:ident $sensitive:literal),* $(,)?]),* $(,)?)=>{
        pub static TOOLS:&[Tool]=&[$($(Tool{page:$page,name:stringify!($name),title:$title,target:$target,input:$input,risk:$risk,sensitive:$sensitive},)*)*];
    }
}
register! {
 0=>[
    catalog "工作区清单" "" "应用、功能、连接、服务器、站点、监控、笔记、娱乐或设置分类。可追加空格和数量。仅返回名称或总数" Read true,
    resources "查找资源" "" "模块英文名，可加空格和搜索词" Read false,
    open "打开应用" "" "应用名称或模块英文名，home 返回青野桌面" Interactive false,
    window "管理当前应用窗口" "" "只控制青野当前前台应用。minimize 收起、maximize 最大化、restore 还原大小" Interactive false,
    recent "最近使用和收藏" "" "" Read true,
    search "搜索当前模块" "" "搜索关键词" Interactive false,
    connections "连接概要" "" "" Read false,
    pin "置顶或取消置顶" "connection" "on 或 off" Write false,
    connect "打开连接" "connection" "" Interactive false,
    disconnect "断开连接" "connection" "" Critical false,
    edit_connection "编辑连接" "connection" "" Interactive false,
    remove_connection "移除连接配置" "connection" "" Critical false,
    palette "查找工作台命令" "" "搜索词或 *" Read true,
    navigate "执行工作台命令" "" "palette 返回的命令 ID" Interactive false,
    page_actions "查看当前页面操作" "" "" Read true,
    page_action "调用页面操作" "" "page_actions 的操作 ID" Interactive false,
    shell "独立 PowerShell" "" "命令，在独立进程运行" Critical true,
 ],
 2=>[
    new_server "新建服务器" "" "类型，如 ssh、rdp、telnet、serial、ssh-tunnel" Interactive false,
    status "主机运行状态" "server" "" Read true,
    inventory "Docker 资源" "server" "containers/images/compose/volumes/networks/stats/disk/version" Read true,
    docker "容器列表" "server" "" Read true,
    logs "容器日志" "server" "容器名或 ID" Read true,
    container "管理容器" "server" "start/stop/restart/rm 空格 容器名" Critical true,
    files "列出远程目录" "server" "绝对目录" Read true,
    read_file "读取远程文本文件" "server" "绝对路径" Read true,
    ssh "远程执行" "server" "一条 shell 命令，可操作文件、服务或部署" Critical true,
    sftp "传输文件" "server" "单条 get 或 put 指令，含源和目标" Critical true,
    monitors "查看监控" "" "" Read true,
    monitor "切换监控" "monitor" "on 或 off" Write false,
    sites "查看站点与隧道" "" "" Read true,
    deploy "部署站点" "site" "" Critical false,
    preview "切换站点预览" "site" "" Critical false,
    remove_site "删除站点" "site" "" Critical false,
    check_monitor "立即检测" "monitor" "" Critical false,
    edit_monitor "编辑监控" "monitor" "" Interactive false,
 ],
 5=>[
    bookmarks "搜索青野书签" "" "青野标签、青也标签指内置书签。输入标题、域名或目录关键词，设计可匹配 UI/UX 收藏，* 查看最近书签与总数。无需资源 ID，不含网页正文" Read true,
 ],
 6=>[
    import_note "导入 Markdown 笔记" "" "本地 .md 文件绝对路径" Critical false,
    export_note "导出笔记" "notes" "本地新 .md 文件绝对路径" Critical false,
    note "读取笔记" "notes" "" Read true,
    create_note "创建笔记" "" "首行标题，后续为 Markdown 正文" Write false,
    append_note "追加笔记" "notes" "追加正文" Write false,
    replace_note "覆盖笔记" "notes" "完整正文" Critical false,
    delete_note "删除笔记" "notes" "" Critical false,
 ],
 7=>[
    layout "移动 Dock" "" "top 顶部、bottom 底部或 side 左侧" Write false,
    preference "修改偏好" "" "tray、close_to_tray、startup、collapsed 后加空格和 on/off" Critical false,
    account "打开账号与同步" "" "" Interactive false,
    preferences "查看外观设置" "" "" Read false,
    theme "切换主题" "" "light 浅色、dark 深色或 system 跟随系统" Write false,
    motion "减少动效" "" "on 或 off" Write false,
    settings "打开设置" "" "appearance、general、shortcuts、ai、updates、about 或 accounts" Interactive false,
 ],
 8=>[
    local_projects "打开本机 TCP 项目面板" "" "" Interactive false,
 ],
 9=>[
    live_status "查询当前直播状态" "" "" Read true,
 ],
 10=>[
    upload_image "上传图片至 WebDAV" "" "本地图片完整路径" Critical true,
    image_link "生成本地图片链接" "" "本地图片路径，生成 Markdown" Read true,
 ],
}
pub fn tool(name: &str) -> Option<&'static Tool> {
    TOOLS.iter().find(|t| t.name == name)
}
pub fn page_name(index: usize) -> &'static str {
    DesktopApp::ALL
        .get(index)
        .map_or("历史记录", |app| app.name())
}
pub fn page(key: &str) -> Option<usize> {
    let key = match key {
        "tools" | "书签" => "bookmarks",
        "青野语音工作室" => "voice",
        "青野投屏" | "青野手机" => "cast",
        "青野足迹" | "行为记录器" => "activity",
        _ => key,
    };
    KEYS.iter()
        .position(|x| *x == key)
        .or_else(|| DesktopApp::ALL.iter().position(|app| app.name() == key))
}
impl Tool {
    pub fn available(&self, loaded: &HashSet<usize>) -> bool {
        self.risk == Risk::Read
            || matches!(
                self.name,
                "open" | "navigate" | "window" | "layout" | "theme" | "motion"
            )
            || loaded.contains(&self.page)
    }

    fn options(&self) -> Option<&'static [&'static str]> {
        match self.name {
            "window" => Some(&["minimize", "maximize", "restore"]),
            "theme" => Some(&["light", "dark", "system"]),
            "layout" => Some(&["top", "bottom", "side"]),
            "motion" => Some(&["on", "off"]),
            "settings" => Some(&SETTINGS_KEYS),
            _ => None,
        }
    }

    pub fn schema(&self) -> Value {
        let mut props = json!({});
        let mut required = vec![];
        for (key, desc) in [("target", self.target), ("input", self.input)] {
            if !desc.is_empty() {
                props[key] = json!({"type":"string","description":desc});
                if key == "input"
                    && let Some(values) = self.options()
                {
                    props[key]["enum"] = json!(values);
                }
                required.push(key)
            }
        }
        json!({"type":"function","function":{"name":self.name,"description":format!("{} · {} {}",page_name(self.page),self.title,if self.target.is_empty(){""}else{"target 使用 resources 返回的 ID"}),"parameters":{"type":"object","properties":props,"required":required,"additionalProperties":false}}})
    }
}
pub fn discover_schema() -> Value {
    let modules = KEYS
        .iter()
        .enumerate()
        .map(|(p, key)| format!("{key}={}", page_name(p)))
        .collect::<Vec<_>>()
        .join("、");
    json!({"type":"function","function":{"name":"discover","description":format!("无需打开页面即可加载该模块的其他操作。{modules}"),"parameters":{"type":"object","properties":{"input":{"type":"string","enum":KEYS}},"required":["input"],"additionalProperties":false}}})
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Resource {
    pub page: usize,
    pub kind: String,
    pub id: String,
    pub label: String,
    #[serde(default)]
    pub item: String,
    #[serde(skip)]
    pub excerpt: Option<String>,
}
impl Resource {
    pub fn new(page: usize, kind: &str, id: &str, label: &str) -> Self {
        Self {
            page,
            kind: kind.into(),
            id: id.into(),
            item: String::new(),
            excerpt: None,
            label: if label.is_empty() {
                id.into()
            } else {
                label.into()
            },
        }
    }
    pub fn child(mut self, label: &str, value: &str) -> Self {
        self.item = value.into();
        self.label = format!("{label} · {} / {}", self.label, value);
        self
    }
    pub fn matches(&self, kind: &str) -> bool {
        self.kind == kind || (kind == "connection" && self.kind == "server")
    }
    pub fn display(&self) -> String {
        format!("{} · {}", page_name(self.page), self.label)
    }
    // 历史步骤只保存页号和标签。页号被新应用复用后，旧记录仍可查看，但不能跳去其他应用。
    pub fn can_open(&self) -> bool {
        match (self.page, self.kind.as_str()) {
            (p, "page") => DesktopApp::ALL
                .get(p)
                .is_some_and(|app| app.name() == self.label),
            (0 | 2, "server") | (2, "site" | "monitor") | (5, "bookmark") | (6, "notes") => true,
            (7, "section") => self
                .id
                .parse::<usize>()
                .ok()
                .and_then(|i| SECTIONS.get(i))
                .is_some_and(|name| *name == self.label),
            _ => false,
        }
    }
}

#[derive(Deserialize, Default, Debug)]
#[serde(default, deny_unknown_fields)]
pub struct Args {
    pub target: String,
    pub input: String,
}
#[derive(Clone, Debug)]
pub struct Action {
    pub spec: &'static Tool,
    pub target: Resource,
    pub navigation: bool,
    pub input: String,
    pub call: String,
    pub stamp: String,
}
impl Action {
    pub fn is_lookup(&self) -> bool {
        matches!(
            self.spec.name,
            "resources" | "catalog" | "palette" | "page_actions" | "live_status"
        )
    }

    pub fn desktop_control(&self) -> bool {
        matches!(
            self.spec.name,
            "open" | "window" | "theme" | "layout" | "motion" | "settings"
        )
    }

    pub fn follows_page(&self) -> bool {
        self.spec.risk != Risk::Interactive
            && !matches!(self.spec.name, "bookmarks" | "theme" | "motion" | "layout")
            && !self.is_lookup()
    }

    pub fn preview(&self) -> String {
        match (self.spec.name, self.input.as_str()) {
            ("open", _) if self.target.page == DesktopApp::Home as usize => {
                return "返回桌面".into();
            }
            ("open", _) => return format!("打开「{}」", self.target.label),
            ("settings", key) => {
                if let Some(i) = SETTINGS_KEYS.iter().position(|value| *value == key) {
                    return format!("打开设置中的「{}」", SECTIONS[i]);
                }
            }
            ("window", op) => {
                let verb = match op {
                    "minimize" => "最小化",
                    "maximize" => "最大化",
                    "restore" => "还原",
                    _ => "调整",
                };
                return format!("{verb}「{}」窗口", self.target.label);
            }
            ("theme", "dark") => return "切换到深色模式".into(),
            ("theme", "light") => return "切换到浅色模式".into(),
            ("theme", "system") => return "将主题设为跟随系统".into(),
            ("layout", "side") => return "将 Dock 移到左侧".into(),
            ("layout", "top") => return "将 Dock 移到顶部".into(),
            ("layout", "bottom") => return "将 Dock 移到底部".into(),
            ("motion", "on") => return "开启减少动效".into(),
            ("motion", "off") => return "关闭减少动效".into(),
            _ => {}
        }
        let mut text = self.spec.title.to_string();
        if !self.target.id.is_empty() {
            text.push_str(&format!(" · {}  [{}]", self.target.label, self.target.id))
        }
        if !self.input.is_empty() {
            text.push_str(&format!("\n{}", self.input))
        }
        text
    }
    pub fn rule(&self) -> Option<String> {
        match self.spec.name {
            "container" | "monitor" => {
                if self.target.id.is_empty() {
                    return None;
                }
                Some(digest(&format!(
                    "{}|{}|{}|{}",
                    self.spec.name, self.target.id, self.input, self.stamp
                )))
            }
            _ => None,
        }
    }
    fn explicit(&self, request: &str) -> bool {
        let s = request.trim().trim_end_matches(['。', '！', '!']);
        let s = s.strip_prefix("请").unwrap_or(s).trim();
        let name = &self.target.label;
        match self.spec.name {
            "container" => {
                let Some((op, container)) = self.input.split_once(' ') else {
                    return false;
                };
                let verb = match op {
                    "restart" => "重启",
                    "start" => "启动",
                    "stop" => "停止",
                    "rm" => "删除",
                    _ => return false,
                };
                s == format!("{verb}{name}上的{container}容器")
                    || s == format!("{verb}{name}的{container}容器")
                    || s == format!("{verb} {name} 上的 {container} 容器")
            }
            "delete_note" => s == format!("删除笔记《{name}》"),
            _ => false,
        }
    }
    pub fn needs_approval(&self, prefs: &Preferences, request: &str) -> bool {
        if self.spec.risk == Read {
            return false;
        }
        if prefs.mode != Mode::Auto {
            return true;
        }
        if self.spec.risk == Write {
            return false;
        }
        if self.spec.risk == Interactive {
            // 同一命令面板还包含连接、执行和编辑入口，只有纯导航可自动通过。
            return match self.spec.name {
                // 这两个应用打开时会启动本地服务，保留从命令面板启动时的确认。
                "open" => {
                    !self.call.is_empty()
                        && matches!(
                            DesktopApp::ALL.get(self.target.page),
                            Some(DesktopApp::Voice | DesktopApp::Cast)
                        )
                }
                "settings" | "local_projects" | "window" => false,
                "navigate" => !self.navigation,
                _ => true,
            };
        }
        if self.call.is_empty() {
            return matches!(self.spec.name, "shell" | "ssh" | "sftp" | "preference");
        }
        if !self.explicit(request) {
            return true;
        }
        self.rule().is_some_and(|k| !prefs.rules.contains_key(&k))
    }
}

impl GxboardApp {
    pub(super) fn assistant_resources(&self, p: usize) -> Vec<Resource> {
        let mut out = vec![];
        let mut add =
            |kind: &str, id: &str, label: &str| out.push(Resource::new(p, kind, id, label));
        match p {
            0 | 2 => {
                for d in &self.state.ssh_profiles {
                    add("server", &d.id, &d.name)
                }
                if p == 0 {
                    return out;
                }
                for s in &self.state.sites {
                    add("site", &s.id, &s.name)
                }
                for m in &self.state.monitors {
                    add("monitor", &m.id, &m.name)
                }
            }
            6 => {
                for n in &self.state.notes {
                    add("notes", &n.id, &n.title)
                }
            }
            7 => {
                for (i, n) in SECTIONS.iter().enumerate() {
                    add("section", &i.to_string(), n)
                }
            }
            _ => {}
        }
        out
    }
    pub(super) fn current_resource(&self) -> Resource {
        let p = self.desktop.page() as usize;
        let id = match p {
            2 => self.features.ops.selected_ssh.as_deref(),
            6 => self.features.notes.selected.as_deref(),
            7 => {
                return Resource::new(
                    7,
                    "section",
                    &self.features.settings.section.to_string(),
                    SECTIONS
                        .get(self.features.settings.section)
                        .unwrap_or(&"设置"),
                );
            }
            _ => None,
        };
        if let Some(id) = id
            && let Some(r) = self.assistant_resources(p).into_iter().find(|v| v.id == id)
        {
            return r;
        }
        Resource::new(p, "page", "", page_name(p))
    }
    pub(super) fn prepare(
        &self,
        t: &'static Tool,
        args: Args,
        call: String,
        refs: &[Resource],
    ) -> Result<Action, String> {
        if t.input.is_empty() != args.input.trim().is_empty()
            || args.input.len() > 32768
            || args.input.contains('\0')
            || t.options()
                .is_some_and(|values| !values.contains(&args.input.as_str()))
        {
            return Err(format!("{} 参数不符合要求 {}", t.name, t.input));
        }
        let target = if t.target.is_empty() {
            if !args.target.is_empty() {
                return Err("此操作不接受资源参数".into());
            }
            let p = match t.name {
                "open" => page(&args.input).ok_or("未找到该应用")?,
                "window" => {
                    self.desktop
                        .active()
                        .ok_or("当前在桌面，请先打开要调整的应用")? as usize
                }
                _ => t.page,
            };
            Resource::new(p, "page", "", page_name(p))
        } else {
            let mut found: Vec<_> = self
                .assistant_resources(t.page)
                .into_iter()
                .filter(|r| r.matches(t.target) && (r.id == args.target || r.label == args.target))
                .collect();
            if found.len() != 1 {
                return Err(format!("{} 的目标不存在或不唯一，请指定确切 ID", t.title));
            }
            let r = found.remove(0);
            if !call.is_empty()
                && self
                    .assistant_resources(t.page)
                    .iter()
                    .filter(|v| v.label == r.label && v.matches(t.target))
                    .count()
                    > 1
                && !refs.iter().any(|item| item.id == r.id)
            {
                return Err(format!("{} 有同名资源，请使用 @ 指定具体的目标", r.label));
            }
            r
        };
        let mut a = Action {
            spec: t,
            target,
            navigation: t.name == "navigate" && self.is_page_command(&args.input),
            input: args.input,
            call,
            stamp: String::new(),
        };
        a.stamp = self.target_stamp(&a);
        Ok(a)
    }
}
pub const SETTINGS_KEYS: [&str; 7] = [
    "appearance",
    "general",
    "shortcuts",
    "ai",
    "updates",
    "about",
    "accounts",
];
pub const SECTIONS: [&str; SETTINGS_KEYS.len()] = [
    "外观",
    "通用",
    "快捷访问",
    "AI 助手",
    "检查更新",
    "关于",
    "多账号管理",
];
