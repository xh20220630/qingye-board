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
pub const PAGES: [&str; 9] = [
    "首页",
    "数据库",
    "服务器",
    "终端",
    "接口测试",
    "软件",
    "工具箱",
    "笔记",
    "设置",
];
pub const KEYS: [&str; 9] = [
    "home", "database", "server", "terminal", "api", "software", "tools", "notes", "settings",
];

macro_rules! register {
    ($($page:literal => [$($name:ident $title:literal $target:literal $input:literal $risk:ident $sensitive:literal),* $(,)?]),* $(,)?)=>{
        pub static TOOLS:&[Tool]=&[$($(Tool{page:$page,name:stringify!($name),title:$title,target:$target,input:$input,risk:$risk,sensitive:$sensitive},)*)*];
    }
}
register! {
 0=>[
    resources "查找资源" "" "模块英文名，可加空格和搜索词" Read false,
    open "打开工作区" "" "模块英文名" Interactive false,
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
 ],
 1=>[
    new_database "新建数据库连接" "" "" Interactive false,
    tables "表和集合" "database" "" Read true,
    schema "查看表结构" "database" "表名" Read true,
    query "只读查询" "database" "单条 SELECT 语句" Read true,
    sql "执行 SQL 或 MongoDB 命令" "database" "SQL 或 JSON，可能更改数据" Critical true,
    draft_sql "打开新查询草稿" "database" "SQL" Interactive false,
    redis_keys "查找 Redis 键" "database" "库号 空格 匹配模式" Read true,
    redis_get "查看 Redis 键" "database" "库号 空格 键名" Read true,
    redis_set "写入 Redis 字符串" "database" "库号 空格 键名 空格 值" Critical false,
    redis_delete "删除 Redis 键" "database" "库号 空格 键名" Critical false,
    export_sql "导出数据库 SQL" "database" "本地 .sql 文件绝对路径" Critical false,
    export_csv "导出查询结果 CSV" "database" "本地新 .csv 文件绝对路径" Critical false,
    import_csv "CSV 导入 SQLite" "database" "表名 空格 本地 .csv 路径" Critical false,
    query_history "查询历史" "database" "" Read true,
    selection "读取 SQL 选区" "database" "" Read true,
    result "读取当前结果" "database" "" Read true,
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
    server_terminal "打开远程终端" "server" "" Interactive false,
 ],
 3=>[
    shell "独立 PowerShell" "" "命令，在独立进程运行" Critical true,
    terminal "写入已有终端" "terminal" "单行命令，必须先用 @ 选择会话" Critical false,
    focus_terminal "切换到终端" "terminal" "" Interactive false,
    close_terminal "关闭指定终端" "terminal" "" Critical false,
    screen "读取终端选区或屏幕" "terminal" "" Read true,
    new_terminal "新建终端" "" "powershell 或 cmd" Interactive false,
 ],
 4=>[
    request "运行已保存的接口" "request" "" Critical true,
    suite "运行测试套件" "suite" "" Critical true,
    response "读取当前接口响应" "" "" Read true,
    http "发送 HTTP 请求" "" "JSON 含 method、url，可选 body、headers 字符串" Critical true,
    save_request "添加接口用例" "suite" "JSON 含 name、method、url，可选 body、headers" Write false,
    import_suite "导入测试套件" "" "本地 .json 文件绝对路径" Critical false,
    export_suite "导出测试套件" "suite" "本地新 .json 文件绝对路径" Critical false,
    api_history "接口历史" "" "" Read true,
    new_suite "创建测试套件" "" "名称" Write false,
    remove_case "删除用例" "request" "" Critical false,
 ],
 5=>[
    services "查看软件与服务" "" "" Read false,
    versions "查看可用版本" "software" "" Read false,
    use_version "选择版本" "software" "已安装版本号" Critical false,
    uninstall "移至回收目录" "software" "已安装版本号" Critical false,
    open_dir "打开安装目录" "software" "已安装版本号" Interactive false,
    install "安装指定版本" "software" "版本号" Critical false,
    service "启动或停止服务" "software" "start 或 stop" Critical false,
    service_logs "查看软件日志" "software" "" Read true,
    service_config "查看软件配置" "software" "" Read true,
    refresh "刷新软件状态" "" "" Read false,
 ],
 6=>[
    tools "搜索工具目录" "" "关键词或 *" Read false,
    favorite "收藏或取消收藏" "tool" "on 或 off" Write false,
    upload_image "上传图片至 WebDAV" "" "本地图片完整路径" Critical true,
    open_tool "打开外部工具" "tool" "" Interactive false,
    image_link "生成本地图片链接" "" "本地图片路径，生成 Markdown" Read true,
 ],
 7=>[
    import_note "导入 Markdown 笔记" "" "本地 .md 文件绝对路径" Critical false,
    export_note "导出笔记" "notes" "本地新 .md 文件绝对路径" Critical false,
    note "读取笔记" "notes" "" Read true,
    create_note "创建笔记" "" "首行标题，后续为 Markdown 正文" Write false,
    append_note "追加笔记" "notes" "追加正文" Write false,
    replace_note "覆盖笔记" "notes" "完整正文" Critical false,
    delete_note "删除笔记" "notes" "" Critical false,
 ],
 8=>[
    layout "设置导航布局" "" "top、bottom 或 side" Write false,
    preference "修改偏好" "" "tray、close_to_tray、startup、table_comments、field_types、collapsed 后加空格和 on/off" Critical false,
    account "打开账号与同步" "" "" Interactive false,
    preferences "查看外观设置" "" "" Read false,
    theme "切换主题" "" "light 或 dark" Write false,
    motion "减少动效" "" "on 或 off" Write false,
    settings "打开设置" "" "appearance、general、database、ai、updates 或 about" Interactive false,
 ],
}
pub fn tool(name: &str) -> Option<&'static Tool> {
    TOOLS.iter().find(|t| t.name == name)
}
pub fn page(key: &str) -> Option<usize> {
    KEYS.iter()
        .position(|x| *x == key)
        .or_else(|| PAGES.iter().position(|x| *x == key))
}
impl Tool {
    pub fn schema(&self) -> Value {
        let mut props = json!({});
        let mut required = vec![];
        for (key, desc) in [("target", self.target), ("input", self.input)] {
            if !desc.is_empty() {
                props[key] = json!({"type":"string","description":desc});
                required.push(key)
            }
        }
        json!({"type":"function","function":{"name":self.name,"description":format!("{} · {} {}",PAGES[self.page],self.title,if self.target.is_empty(){""}else{"target 使用 resources 返回的 ID"}),"parameters":{"type":"object","properties":props,"required":required,"additionalProperties":false}}})
    }
}
pub fn discover_schema() -> Value {
    json!({"type":"function","function":{"name":"discover","description":"按需加载模块操作，input 为模块英文名","parameters":{"type":"object","properties":{"input":{"type":"string","enum":KEYS}},"required":["input"],"additionalProperties":false}}})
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
        self.kind == kind
            || (kind == "connection" && matches!(self.kind.as_str(), "database" | "server"))
    }
    pub fn display(&self) -> String {
        format!("{} · {}", PAGES[self.page], self.label)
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
    pub input: String,
    pub call: String,
    pub stamp: String,
}
impl Action {
    pub fn preview(&self) -> String {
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
            "service" | "container" | "request" | "suite" | "monitor" | "use_version" => {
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
            "service" => {
                let verb = match self.input.as_str() {
                    "start" => "启动",
                    "stop" => "停止",
                    _ => return false,
                };
                s == format!("{verb}{name}服务") || s == format!("{verb} {name} 服务")
            }
            "delete_note" => s == format!("删除笔记《{name}》"),
            "request" => s == format!("运行接口 {name}"),
            "suite" => s == format!("运行测试套件 {name}"),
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
            return true;
        }
        if self.call.is_empty() {
            return matches!(
                self.spec.name,
                "shell" | "ssh" | "terminal" | "sftp" | "preference"
            );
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
            0 => {
                for c in self.connections() {
                    add(
                        if c.engine.is_some() {
                            "database"
                        } else {
                            "server"
                        },
                        &c.id,
                        &c.name,
                    )
                }
            }
            1 => {
                for d in &self.state.databases {
                    add("database", &d.id, &d.name)
                }
            }
            2 => {
                for d in &self.state.ssh_profiles {
                    add("server", &d.id, &d.name)
                }
                for s in &self.state.sites {
                    add("site", &s.id, &s.name)
                }
                for m in &self.state.monitors {
                    add("monitor", &m.id, &m.name)
                }
            }
            3 => {
                for (id, n) in self.features.studio.terminal.live() {
                    add("terminal", &id, &n)
                }
            }
            4 => {
                for s in &self.state.api_suites {
                    add("suite", &s.id, &s.name);
                    for step in &s.steps {
                        add(
                            "request",
                            &format!("{}/{}", s.id, step.id),
                            &format!("{} / {}", s.name, step.name),
                        )
                    }
                }
            }
            5 => {
                for sw in &self.catalog {
                    add("software", &sw.id, &sw.name)
                }
            }
            6 => {
                for (n, url) in super::super::ai_catalog_ui::tool_links() {
                    add("tool", url, n)
                }
            }
            7 => {
                for n in &self.state.notes {
                    add("notes", &n.id, &n.title)
                }
            }
            8 => {
                for (i, n) in SECTIONS.iter().enumerate() {
                    add("section", &i.to_string(), n)
                }
            }
            _ => {}
        }
        out
    }
    pub(super) fn current_resource(&self) -> Resource {
        let p = self.page_index();
        let id = match p {
            0 => self.state.home_selected.as_deref(),
            1 => self.features.db.selected.as_deref(),
            2 => self.features.ops.selected_ssh.as_deref(),
            3 => self.features.studio.terminal.current_id(),
            4 => self.features.api.suite_selected.as_deref(),
            5 => match &self.overlay {
                Some(Overlay::Details { id, .. }) => Some(id.as_str()),
                _ => None,
            },
            7 => self.features.notes.selected.as_deref(),
            8 => {
                return Resource::new(
                    8,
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
            && let Some(mut r) = self.assistant_resources(p).into_iter().find(|v| v.id == id)
        {
            if p == 1 && !self.features.db.table.is_empty() {
                r.label.push_str(&format!(" / {}", self.features.db.table))
            }
            return r;
        }
        Resource::new(p, "page", "", PAGES[p])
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
        {
            return Err(format!("{} 参数不符合要求 {}", t.name, t.input));
        }
        let target = if t.target.is_empty() {
            if !args.target.is_empty() {
                return Err("此操作不接受资源参数".into());
            }
            Resource::new(t.page, "page", "", PAGES[t.page])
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
            if t.name == "terminal" && !refs.iter().any(|v| v.id == r.id && v.kind == "terminal") {
                return Err("请使用 @ 明确选择已有终端".into());
            }
            r
        };
        let mut a = Action {
            spec: t,
            target,
            input: args.input,
            call,
            stamp: String::new(),
        };
        a.stamp = self.target_stamp(&a);
        Ok(a)
    }
}
pub const SECTIONS: [&str; 6] = ["外观", "通用", "数据库", "AI 助手", "检查更新", "关于"];
