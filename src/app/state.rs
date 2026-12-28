use super::GxboardApp;
use crate::ui::form::{self, Kind};
use gpui::prelude::*;
use gpui::*;
use gpui_component::input::{
    Editor, EditorState, Input, InputEvent, InputState, Textarea, TextareaState,
};

macro_rules! fields {
    ($($id:ident => $name:ident,)+) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum InputId { $($id,)+ }

        #[derive(Clone, Default,Debug)]
        pub struct FormFields { $(pub $name: String,)+ }

        impl GxboardApp {
            pub(super) fn input_value(&self, id: InputId) -> &str {
                match id { $(InputId::$id => &self.features.forms.$name,)+ }
            }
            pub(super) fn input_value_mut(&mut self, id: InputId) -> &mut String {
                match id { $(InputId::$id => &mut self.features.forms.$name,)+ }
            }
        }
    }
}

fields! {
    ResultTitle=>result_title,
    CaseTitle=>case_title,
    DdlTable=>ddl_table,
    DdlField=>ddl_field,
    DdlOther=>ddl_other,
    DdlAdd=>ddl_add,
    DdlConstraint=>ddl_constraint,
    SchemaName=>schema_name,
    SchemaFields=>schema_fields,
    ApiLibrary => api_library,
    Palette => palette,
    DisplayName => display_name,
    AccountEndpoint=>account_endpoint,
    AccountName=>account_name,
    AccountPassword=>account_password,
    AccountCode=>account_code,
    DbKindSearch => db_kind_search,
    DbUri => db_uri,
    SettingsSearch => settings_search,
    SshPassword=>ssh_password,
    SshTunnelPort=>ssh_tunnel_port,
    SshTarget=>ssh_target,
    SshTargetPort=>ssh_target_port,
    SshRemark=>ssh_remark,
    SshTimeout=>ssh_timeout,
    SshProxy=>ssh_proxy,
    SshEnv=>ssh_env,
    SshPath=>ssh_path,
    SshKeepalive=>ssh_keepalive,
    DbCa => db_ca,
    DbCert => db_cert,
    DbCertKey => db_cert_key,
    DbJump => db_jump,
    DbJumpProxy => db_jump_proxy,
    DbJumpPort => db_jump_port,
    DbJumpUser => db_jump_user,
    DbJumpKey => db_jump_key,
    DbJumpPassword=>db_jump_password,
    DbProxy => db_proxy,
    DbProxyPort => db_proxy_port,
    DbProxyUser => db_proxy_user,
    DbProxyPassword => db_proxy_password,
    DbName => db_name,
    DbHost => db_host,
    DbPort => db_port,
    DbUser => db_user,
    DbPassword => db_password,
    DbDatabase => db_database,
    DbPath => db_path,
    DbSql => db_sql,
    RedisFilter => redis_filter,
    RedisKey => redis_key,
    RedisValue => redis_value,
    ApiUrl => api_url,
    ApiBody => api_body,
    ApiExpectStatus => api_expect_status,
    ApiExpectBody => api_expect_body,
    ApiSuiteName => api_suite_name,
    ApiCaseSearch => api_case_search,
    MonitorName => monitor_name,
    MonitorUrl => monitor_url,
    MonitorKeyword => monitor_keyword,
    SshName => ssh_name,
    SshHost => ssh_host,
    SshPort => ssh_port,
    SshUser => ssh_user,
    SshIdentity => ssh_identity,
    SshSearch => ssh_search,
    // SSH 应用复用工作台输入绑定，草稿不进入持久配置。
    TerminalSearch => terminal_search,
    EnvSearch => env_search,
    EnvKey => env_key,
    EnvValue => env_value,
    DockerSearch=>docker_search,
    SftpRemote => sftp_remote,
    SftpFilter => sftp_filter,
    SftpLocal => sftp_local,
    SiteName => site_name,
    SiteDomain => site_domain,
    SiteLocalDir => site_local_dir,
    SiteRemoteDir => site_remote_dir,
    SitePort => site_port,
    SslDomain => ssl_domain,
    Webroot => webroot,
    TunnelName => tunnel_name,
    TunnelUrl => tunnel_url,
    TunnelToken => tunnel_token,
    NoteTitle => note_title,
    NoteBody => note_body,
    AiName => ai_name,
    AiProviderFilter => ai_provider_filter,
    AiModelFilter => ai_model_filter,
    AiBase => ai_base,
    AiModel => ai_model,
    AiKey => ai_key,
    ChatInput => chat_input,
    AiCatalogSearch => ai_catalog_search,
    ToolInput => tool_input,
    SoftwareSearch => software_search,
    InstallRoot => install_root,
    ServiceConfig => service_config,
    ServicePort => service_port,
    ServiceUser => service_user,
    ServicePassword => service_password,
    LogSearch => log_search,
    NoteSearch => note_search,
    DavFolder => dav_folder,
    DavUser => dav_user,
    DavPassword => dav_password,
    DbSearch => db_search,
    HomeSearch => home_search,
    DbPrompt => db_prompt,
    DbHistory => db_history,
    EditCell => edit_cell,
    RedisArg => redis_arg,
    RedisFirst => redis_first,
    RedisSecond => redis_second,
    CaptureSearch => capture_search,
    SftpTarget => sftp_target,
    SftpText => sftp_text,
    MonitorInterval => monitor_interval,
    MonitorTimeout=>monitor_timeout,
    MonitorRetries=>monitor_retries,
    AlertName=>alert_name,
    AlertUrl=>alert_url,
    CustomAccent=>custom_accent,
    InstructionText=>instruction_text,
}

impl InputId {
    fn multiline(self) -> bool {
        matches!(
            self,
            Self::ChatInput
                | Self::InstructionText
                | Self::SchemaFields
                | Self::RedisValue
                | Self::SshEnv
                | Self::NoteBody
                | Self::SftpText
        )
    }
}

type SqlEditor = std::rc::Rc<std::cell::RefCell<Option<WeakEntity<EditorState>>>>;

#[derive(Default)]
pub struct DbUi {
    pub designer: super::designer::Designer,
    pub queries: super::database_ui::Queries,
    pub panel: super::insights::ResultPanel,
    pub source: Option<super::insights::Source>,
    pub editor: SqlEditor,
    pub wizard: super::database_ui::Wizard,
    pub generation: u64,
    pub table: String,
    pub busy: bool,
    pub ai_prompt: bool,
    pub inline_sql: bool,
    pub grid_x: ScrollHandle,
    pub grid_y: ScrollHandle,
    pub page: usize,
    pub edit: Option<(usize, usize)>,
    pub pending: std::collections::BTreeMap<(usize, usize), String>,
    pub redis_op: usize,
    pub browsed: bool,
    pub cancel: Option<super::db_export::Cancel>,
    pub drafts: std::collections::HashMap<String, String>,
    pub adding: bool,
    pub editing_id: Option<String>,
    /// sqlite | mysql | postgres | redis | mongodb
    pub kind: String,
    pub selected: Option<String>,
    pub tables: Vec<String>,
    pub table_comments: std::collections::HashMap<String, String>,
    pub result_columns: Vec<String>,
    pub result_rows: Vec<Vec<String>>,
    pub message: String,
    pub message_ok: bool,
    pub redis_db: u8,
    pub redis_keys: Vec<String>,
    pub redis_selected: Option<String>,
    pub redis_delete: Option<String>,
    pub redis_kind: String,
    pub redis_value: String,
    pub redis_ttl: i64,
}

#[derive(Default)]
pub struct ApiUi {
    pub workbench: super::api_ui::ApiWorkbench,
    pub request_tab: usize,
    pub history: Vec<crate::store::ApiStep>,
    pub history_visible: bool,
    pub tab: usize,
    pub method_idx: usize,
    pub suite_selected: Option<String>,
    pub suite_running: bool,
    pub editing_case: Option<(String, String)>,
    pub deleting: Option<String>,
    pub status: Option<u16>,
    pub elapsed_ms: Option<u128>,
    pub response_headers: String,
    pub response_body: String,
    pub error: Option<String>,
    pub sending: bool,
}

#[derive(Default)]
pub struct OpsUi {
    pub detail: super::ops_ui::OpsDetail,
    pub tab: usize,
    pub selected_ssh: Option<String>,
    pub ssh_running: bool,
    pub ssh_status: String,
    pub monitor_running: Option<String>,
    pub editing_site: Option<String>,
    pub transfer_confirmation: Option<(String, std::time::Instant)>,
    pub edit_original: String,
    pub editing_file: Option<(String, String)>,
    pub tunnel_starting: bool,
    pub browser: super::ops_extra_ui::Browser,
    pub parked_browsers: std::collections::HashMap<String, super::ops_extra_ui::Browser>,
    pub file_generation: u64,
    pub file_drafts: std::collections::HashMap<(String, String), (String, String)>,
    pub sftp_running: bool,
    pub sftp_status: String,
    pub ssl_output: String,
    pub tunnel_output: String,
    pub tunnel_public_url: String,
    pub tunnel_running: bool,
}

#[derive(Default)]
pub struct NotesUi {
    pub collapsed: bool,
    pub format_hidden: bool,
    pub drafts_hidden: bool,
    pub library_hidden: bool,
    pub draft_id: String,
    pub revision: u64,
    pub written: u64,
    pub draft_error: bool,
    pub sync_status: String,
    pub view: usize,
    pub confirm_delete: bool,
    pub drafts: std::collections::HashMap<String, (String, String, Option<String>)>,
    pub quiet_xml: Option<String>,
    pub rich: Option<super::notebook::Session>,
    pub focus_body: bool,
    pub selected: Option<String>,
    pub syncing: bool,
    pub storage_visible: bool,
    pub etag: Option<String>,
    pub status: String,
}

#[derive(Default)]
pub struct ToolboxUi {
    pub last_action: Option<usize>,
    pub favorites: bool,
    pub busy: bool,
    pub category: usize,
    pub ai_category: usize,
    pub output: String,
    pub error: String,
}

#[derive(Default)]
pub struct SettingsUi {
    pub locate: &'static str,
    pub scroll: ScrollHandle,
    pub scroll_pending: std::rc::Rc<std::cell::Cell<bool>>,
    pub custom: bool,
    pub release: String,
    pub release_link: Option<String>,
    pub guide: Option<usize>,
    pub models: Vec<String>,
    pub provider_id: String,
    pub acp_tab: bool,
    pub agents: Vec<super::acp::Detection>,
    pub ai_epoch: u64,
    pub ai_remove: bool,
    pub scanning: bool,
    pub installing_agent: Option<&'static str>,
    pub agent_install_result: Option<(&'static str, Result<(), String>)>,
    pub directory: Vec<(String, String)>,
    pub catalog_query: bool,
    pub section: usize,
    pub message: String,
}

#[derive(Default)]
pub struct HomeUi {
    pub scroll: ScrollHandle,
    pub panel: bool,
    pub history: bool,
    pub connection_info: Option<(String, bool)>,
    pub account: bool,
    pub account_busy: bool,
    pub account_notice: String,
}

#[derive(Default)]
pub struct FeatureState {
    pub assistant: super::assistant::Assistant,
    pub panes: super::panes::Panes,
    pub studio: super::studio::Studio,
    pub issues: Vec<(InputId, &'static str)>,
    pub active_input: Option<InputId>,
    pub forms: FormFields,
    pub db: DbUi,
    pub api: ApiUi,
    pub ops: OpsUi,
    pub notes: NotesUi,
    pub cast: super::cast::Desktop,
    pub toolbox: ToolboxUi,
    pub settings: SettingsUi,
    pub home: HomeUi,
}

#[derive(IntoElement)]
struct Field {
    composer: super::assistant::Composer,
    sql_editor: Option<SqlEditor>,
    owner: WeakEntity<GxboardApp>,
    id: InputId,
    text: String,
    placeholder: &'static str,
    focus: bool,
    disabled: bool,
    invalid: bool,
}

impl RenderOnce for Field {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let Self {
            composer,
            sql_editor,
            owner,
            id,
            text,
            placeholder,
            focus,
            disabled,
            invalid,
        } = self;
        let key = format!("field-{id:?}-{placeholder}");
        // 焦点、校验和禁用状态可以变化，键始终稳定，避免重建输入法、选区与订阅。
        macro_rules! bind {
            ($state:ident, $setup:expr) => {{
                let binding = window.use_keyed_state(key, cx, |window, cx| {
                    let editor = cx.new(|cx| {
                        let state = $state::new(window, cx)
                            .placeholder(placeholder)
                            .default_value(text.clone());
                        ($setup)(state)
                    });
                    let subscription =
                        cx.subscribe(&editor, move |_, editor, event: &InputEvent, cx| {
                            let _ = owner.update(cx, |app, cx| match event {
                                InputEvent::Change => {
                                    let next = editor.read(cx).value().to_string();
                                    let body_changed = id == InputId::NoteBody
                                        && app.features.forms.note_body != next;
                                    if id == InputId::AiBase && next != app.features.forms.ai_base {
                                        app.features.forms.ai_key.clear();
                                        app.features.settings.models.clear();
                                    }
                                    if app.features.db.adding && app.input_value(id) != next {
                                        app.features.db.wizard.invalidate();
                                    }
                                    app.features.issues.retain(|(i, _)| *i != id);
                                    if matches!(
                                        id,
                                        InputId::AiBase | InputId::AiKey | InputId::AiModel
                                    ) && next != app.input_value(id)
                                    {
                                        app.features.settings.ai_epoch += 1;
                                        app.features.settings.message.clear();
                                        if id == InputId::AiKey {
                                            app.features.settings.models.clear()
                                        }
                                    }
                                    *app.input_value_mut(id) = next;
                                    if id == InputId::DbSql
                                        && app.features.db.inline_sql
                                        && let Some(id) = app.features.db.selected.clone()
                                    {
                                        app.features.db.wizard.ai_drafts.insert(id);
                                    }
                                    if id == InputId::ChatInput {
                                        app.composer_changed();
                                    }
                                    if matches!(id, InputId::NoteTitle | InputId::NoteBody) {
                                        app.features.notes.confirm_delete = false;
                                        app.features.notes.status.clear();
                                        app.schedule_drafts(cx);
                                    }
                                    if id == InputId::ToolInput {
                                        app.features.toolbox.output.clear();
                                        app.features.toolbox.error.clear();
                                    }
                                    if body_changed {
                                        app.features.notes.rich = None;
                                        app.features.notes.quiet_xml = None;
                                    }
                                    if id == InputId::DockerSearch {
                                        app.docker_search_changed();
                                    }
                                    if id == InputId::SftpFilter && !app.features.ops.sftp_running {
                                        app.features.ops.browser.reset_filter();
                                    }
                                    if matches!(
                                        id,
                                        InputId::SftpLocal
                                            | InputId::SftpTarget
                                            | InputId::SftpText
                                    ) {
                                        app.features.ops.transfer_confirmation = None;
                                    }
                                    if id == InputId::Palette {
                                        app.features.studio.cursor = 0;
                                    }
                                    if id == InputId::SoftwareSearch {
                                        app.software_scroll.set_offset(point(px(0.), px(0.)));
                                    }
                                    cx.notify();
                                }
                                InputEvent::PressEnter {
                                    secondary,
                                    shift: false,
                                } => match id {
                                    InputId::NoteTitle => {
                                        app.features.notes.focus_body = true;
                                        app.features.notes.view = 0;
                                        app.features.active_input = None;
                                        cx.notify()
                                    }
                                    InputId::TerminalSearch => app.find_output(cx),
                                    InputId::ChatInput => app.send_ai_message(cx),
                                    InputId::SftpRemote => app.visit_path(cx),
                                    InputId::SftpLocal | InputId::SftpTarget => app.run_task(cx),
                                    InputId::DbKindSearch => app.db_next_kind(cx),
                                    InputId::DbUri => app.db_parse_uri(cx),
                                    InputId::ApiUrl => app.send_api_request(cx),
                                    InputId::AccountPassword => app.account_action("login", cx),
                                    InputId::DbPrompt => app.generate_sql(false, cx),
                                    InputId::DbSql if *secondary => app.db_run_sql(cx),
                                    _ => {}
                                },
                                _ => {}
                            });
                        });
                    (editor, subscription)
                });
                let editor = binding.read(cx).0.clone();
                if editor.read(cx).value().as_ref() != text.as_str() {
                    editor.update(cx, |state, cx| {
                        let end = text.len();
                        state.set_value(text, window, cx);
                        if id == InputId::ChatInput {
                            state.set_selections(vec![(end..end, false)], cx)
                        }
                    });
                }
                if focus && !disabled {
                    if id == InputId::ChatInput {
                        editor.update(cx, |s, cx| {
                            let end = s.value().len();
                            s.set_selections(vec![(end..end, false)], cx)
                        });
                    }
                    window.focus(&editor.focus_handle(cx), cx);
                }
                editor
            }};
        }
        let field = if matches!(
            id,
            InputId::DbSql | InputId::ApiBody | InputId::ServiceConfig | InputId::SftpText
        ) {
            let language = match id {
                InputId::DbSql => "sql",
                InputId::ApiBody => "json",
                _ => "plain",
            };
            let state = bind!(EditorState, |s: EditorState| {
                let mut s = s.language(language).line_number(true);
                if id == InputId::DbSql {
                    s.lsp_mut().completion_provider = Some(std::rc::Rc::new(
                        super::database_ui::SqlProvider(owner.clone()),
                    ));
                }
                s
            });
            if let Some(editor) = sql_editor {
                *editor.borrow_mut() = Some(state.downgrade());
            }
            if matches!(id, InputId::DbSql | InputId::SftpText) {
                // 全屏编辑器已有外部容器，不能叠加一圈表单描边。
                Editor::new(&state)
                    .aria_label(placeholder)
                    .appearance(false)
                    .bordered(false)
                    .h(relative(1.))
                    .into_any_element()
            } else {
                let height = if id == InputId::ServiceConfig {
                    340.
                } else {
                    124.
                };
                form::editor(&state, placeholder, height, window, cx).into_any_element()
            }
        } else if id.multiline() {
            let state = bind!(TextareaState, |s: TextareaState| s
                .rows(4)
                .submit_on_enter(id == InputId::ChatInput));
            if id == InputId::ChatInput {
                *composer.borrow_mut() = Some(state.downgrade());
            }
            if id == InputId::ChatInput {
                Textarea::new(&state)
                    .disabled(disabled)
                    .aria_label(placeholder)
                    .appearance(false)
                    .bordered(false)
                    .h(px(70.))
                    .into_any_element()
            } else {
                let height = match id {
                    InputId::InstructionText => px(170.).into(),
                    InputId::NoteBody => relative(1.),
                    _ => px(90.).into(),
                };
                form::textarea(&state, placeholder, height, disabled, invalid, window, cx)
                    .into_any_element()
            }
        } else {
            let secret = matches!(
                id,
                InputId::AlertUrl
                    | InputId::SshPassword
                    | InputId::AccountPassword
                    | InputId::AccountCode
                    | InputId::DavPassword
                    | InputId::ServicePassword
                    | InputId::DbProxyPassword
                    | InputId::DbJumpPassword
                    | InputId::DbPassword
                    | InputId::AiKey
                    | InputId::TunnelToken
            );
            let state = bind!(InputState, |s: InputState| s.masked(secret));
            // 表单、工具栏和命令面板共享编辑行为，使用场景只决定图标、字体和行高。
            if id == InputId::NoteTitle {
                Styled::h(
                    Input::new(&state)
                        .disabled(disabled)
                        .aria_label(placeholder)
                        .appearance(false)
                        .bordered(false)
                        .text_size(px(32.))
                        .font_weight(crate::theme::WEIGHT_BOLD),
                    px(56.),
                )
                .into_any_element()
            } else {
                let kind = match id {
                    _ if secret => Kind::Secret,
                    InputId::Palette => Kind::Palette,
                    InputId::ApiUrl => Kind::Address,
                    InputId::DockerSearch
                    | InputId::SftpFilter
                    | InputId::ApiLibrary
                    | InputId::HomeSearch
                    | InputId::SoftwareSearch
                    | InputId::DbSearch
                    | InputId::DbHistory
                    | InputId::AiProviderFilter
                    | InputId::AiModelFilter
                    | InputId::SshSearch
                    | InputId::EnvSearch
                    | InputId::TerminalSearch
                    | InputId::DbKindSearch
                    | InputId::SettingsSearch
                    | InputId::AiCatalogSearch
                    | InputId::NoteSearch
                    | InputId::LogSearch
                    | InputId::CaptureSearch
                    | InputId::ApiCaseSearch
                    | InputId::RedisFilter => Kind::Search,
                    InputId::DbPort
                    | InputId::DbJumpPort
                    | InputId::DbProxyPort
                    | InputId::SshPort
                    | InputId::SshTunnelPort
                    | InputId::SshTargetPort
                    | InputId::SshTimeout
                    | InputId::SshKeepalive
                    | InputId::MonitorInterval
                    | InputId::MonitorTimeout
                    | InputId::MonitorRetries
                    | InputId::SitePort
                    | InputId::ServicePort
                    | InputId::ApiExpectStatus => Kind::Number,
                    InputId::EditCell
                    | InputId::SftpRemote
                    | InputId::SftpLocal
                    | InputId::SftpTarget
                    | InputId::DdlTable
                    | InputId::DdlField
                    | InputId::DdlOther
                    | InputId::DdlAdd
                    | InputId::DdlConstraint
                    | InputId::DbPrompt
                    | InputId::CustomAccent
                    | InputId::RedisArg
                    | InputId::RedisFirst
                    | InputId::RedisSecond => Kind::Compact,
                    _ => Kind::Text,
                };
                form::Field::new(&state, placeholder)
                    .kind(kind)
                    .disabled(disabled)
                    .invalid(invalid)
                    .into_any_element()
            }
        };
        div()
            .w_full()
            .min_w(px(0.))
            .flex_none()
            .when(
                matches!(id, InputId::NoteBody | InputId::DbSql | InputId::SftpText),
                |s| s.h_full(),
            )
            .child(field)
    }
}

impl GxboardApp {
    pub(super) fn input_box(
        &self,
        id: InputId,
        placeholder: &'static str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        self.input_box_enabled(id, placeholder, true, cx)
    }

    pub(super) fn input_box_enabled(
        &self,
        id: InputId,
        placeholder: &'static str,
        enabled: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        // 同一条校验结果驱动轮廓和说明，用户修改字段后两者随原有订阅一起消失。
        let issue = self
            .features
            .issues
            .iter()
            .find(|i| i.0 == id)
            .map(|(_, hint)| *hint);
        let field = Field {
            disabled: !enabled,
            invalid: issue.is_some(),
            composer: self.features.assistant.composer.clone(),
            sql_editor: (id == InputId::DbSql).then(|| self.features.db.editor.clone()),
            owner: cx.weak_entity(),
            id,
            text: self.input_value(id).to_owned(),
            placeholder,
            focus: self.features.active_input == Some(id),
        }
        .into_any_element();
        if let Some(hint) = issue {
            return div()
                .flex()
                .flex_col()
                .min_w_0()
                .w_full()
                .gap(px(5.))
                .child(field)
                .child(form::error(hint))
                .into_any_element();
        }
        field
    }
}
