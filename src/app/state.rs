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
    Palette => palette,
    DisplayName => display_name,
    AccountEndpoint=>account_endpoint,
    AccountName=>account_name,
    AccountPassword=>account_password,
    AccountCode=>account_code,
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
    TerminalExportsSearch => terminal_exports_search,
    EnvSearch => env_search,
    EnvSourceSearch => env_source_search,
    EnvKey => env_key,
    EnvValue => env_value,
    ProjectSearch => project_search,
    ProjectName => project_name,
    ProjectUrl => project_url,
    ProjectDirectory => project_directory,
    ProjectStart => project_start,
    ProjectStop => project_stop,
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
    PublishUrl => publish_url,
    PublishProject => publish_project,
    PublishPosts => publish_posts,
    PublishService => publish_service,
    PublishSlug => publish_slug,
    PublishTags => publish_tags,
    PublishDescription => publish_description,
    PublishSearch => publish_search,
    AiName => ai_name,
    AiProviderFilter => ai_provider_filter,
    AiModelFilter => ai_model_filter,
    AiBase => ai_base,
    AiModel => ai_model,
    AiKey => ai_key,
    ChatInput => chat_input,
    BookmarkSearch => bookmark_search,
    BookmarkFilter => bookmark_filter,
    DouyinName => douyin_name,
    DouyinQuery => douyin_query,
    DouyinSearchKey => douyin_search_key,
    DouyinLink => douyin_link,
    DouyinBlock => douyin_block,
    DouyinAllow => douyin_allow,
    LiveSearch => live_search,
    LiveRoom => live_room,
    LiveBilibili => live_bilibili,
    LiveSocket => live_socket,
    ToolInput => tool_input,
    NoteSearch => note_search,
    DavFolder => dav_folder,
    DavUser => dav_user,
    DavPassword => dav_password,
    HomeSearch => home_search,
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
                | Self::SshEnv
                | Self::NoteBody
                | Self::SftpText
        )
    }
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
    pub desktop: super::notebook::desktop::Desktop,
    pub publishing: super::notebook::publish::Panel,
    pub collapsed: bool,
    pub format_hidden: bool,
    pub drafts_hidden: bool,
    pub library_hidden: bool,
    pub draft_id: String,
    pub revision: u64,
    pub written: u64,
    pub draft_error: bool,
    pub draft_load_error: bool,
    pub view: usize,
    pub confirm_delete: bool,
    pub drafts: std::collections::HashMap<String, (String, String, Option<String>)>,
    pub quiet_xml: Option<String>,
    pub rich: Option<super::notebook::Session>,
    pub focus_body: bool,
    pub selected: Option<String>,
    pub status: String,
}

#[derive(Default)]
pub struct ToolboxUi {
    pub live: super::live_ui::Panel,
    pub last_action: Option<usize>,
    pub busy: bool,
    pub category: usize,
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
    pub previous_profile: Option<crate::store::AiProfile>,
    pub acp_tab: bool,
    pub agents: Vec<super::acp::Detection>,
    pub ai_epoch: u64,
    pub ai_remove: bool,
    pub scanning: bool,
    pub installing_agent: Option<&'static str>,
    pub agent_install_result: Option<(&'static str, Result<(), String>)>,
    pub directory: super::settings_ui::ProviderDirectory,
    pub section: usize,
    pub message: String,
}

#[derive(Default)]
pub struct HomeUi {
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
    pub ops: OpsUi,
    pub notes: NotesUi,
    pub logic: super::logic_canvas::Desktop,
    pub voice: super::voice_studio::Desktop,
    pub cast: super::cast::Desktop,
    pub toolbox: ToolboxUi,
    pub entertainment: super::entertainment::Panel,
    pub settings: SettingsUi,
    pub home: HomeUi,
}

#[derive(IntoElement)]
struct Field {
    composer: super::assistant::Composer,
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
                                    if id == InputId::SettingsSearch && !next.is_empty() {
                                        app.cancel_pairing();
                                    }
                                    if id == InputId::AiProviderFilter
                                        && next != app.input_value(id)
                                    {
                                        app.features.settings.directory.reset_results();
                                    }
                                    *app.input_value_mut(id) = next;
                                    if matches!(
                                        id,
                                        InputId::PublishUrl
                                            | InputId::PublishProject
                                            | InputId::PublishPosts
                                            | InputId::PublishService
                                    ) {
                                        app.features.notes.publishing.clear_check();
                                    }
                                    if id == InputId::ChatInput {
                                        app.composer_changed();
                                        app.load_mention_bookmarks(cx);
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
                                    if id == InputId::ProjectSearch {
                                        app.project_search_changed();
                                    }
                                    if id == InputId::LiveSearch {
                                        app.features.toolbox.live.scroll_to_latest();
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
                                        app.features.studio.reset_results();
                                    }
                                    cx.notify();
                                }
                                InputEvent::PressEnter { shift: false, .. } => match id {
                                    InputId::NoteTitle => {
                                        app.features.notes.focus_body = true;
                                        app.features.notes.view = 0;
                                        app.features.notes.desktop.focus = None;
                                        cx.notify()
                                    }
                                    InputId::BookmarkSearch => app.save_bookmark_input(cx),
                                    InputId::DouyinQuery => app.search_douyin(cx),
                                    InputId::DouyinSearchKey => app.save_public_search_key(cx),
                                    InputId::DouyinLink => app.add_douyin_link(cx),
                                    InputId::LiveRoom
                                    | InputId::LiveBilibili
                                    | InputId::LiveSocket => app.connect_live(cx),
                                    InputId::LiveSearch => app.first_live_result(cx),
                                    InputId::TerminalSearch => app.find_output(cx),
                                    InputId::ProjectSearch => app.open_project_match(cx),
                                    InputId::ChatInput => app.send_ai_message(cx),
                                    InputId::SftpRemote => app.visit_path(cx),
                                    InputId::SftpLocal | InputId::SftpTarget => app.run_task(cx),
                                    InputId::AccountPassword => app.account_action("login", cx),
                                    _ => {}
                                },
                                _ => {}
                            });
                        });
                    (editor, subscription)
                });
                let editor = binding.read(cx).0.clone();
                if form::needs_value_sync(editor.read(cx), &text) {
                    editor.update(cx, |state, cx| {
                        state.set_value(text, window, cx);
                        if id == InputId::ChatInput {
                            form::resume_draft(state, cx);
                        }
                    });
                } else if focus && !disabled && id == InputId::ChatInput {
                    editor.update(cx, form::resume_draft);
                }
                if focus && !disabled {
                    window.focus(&editor.focus_handle(cx), cx);
                }
                editor
            }};
        }

        let field = if id == InputId::SftpText {
            let state = bind!(EditorState, |s: EditorState| s
                .language("plain")
                .line_number(true));
            // 远程文件的编辑器已有外部容器，不能叠加一圈表单描边。
            Editor::new(&state)
                .aria_label(placeholder)
                .appearance(false)
                .bordered(false)
                .h(relative(1.))
                .into_any_element()
        } else if id.multiline() {
            let state = bind!(TextareaState, |s: TextareaState| {
                if id == InputId::ChatInput {
                    s.auto_grow(1, 4).submit_on_enter(true)
                } else {
                    s.rows(4)
                }
            });
            if id == InputId::ChatInput {
                *composer.borrow_mut() = Some(state.downgrade());
            }
            if id == InputId::ChatInput {
                Textarea::new(&state)
                    .disabled(disabled)
                    .aria_label(placeholder)
                    .appearance(false)
                    .bordered(false)
                    .text_size(px(16.))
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
                    | InputId::EnvValue
                    | InputId::SshPassword
                    | InputId::AccountPassword
                    | InputId::AccountCode
                    | InputId::DavPassword
                    | InputId::AiKey
                    | InputId::DouyinSearchKey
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
                    InputId::DockerSearch
                    | InputId::SftpFilter
                    | InputId::HomeSearch
                    | InputId::AiProviderFilter
                    | InputId::AiModelFilter
                    | InputId::SshSearch
                    | InputId::EnvSearch
                    | InputId::EnvSourceSearch
                    | InputId::ProjectSearch
                    | InputId::TerminalSearch
                    | InputId::TerminalExportsSearch
                    | InputId::SettingsSearch
                    | InputId::BookmarkFilter
                    | InputId::DouyinQuery
                    | InputId::BookmarkSearch
                    | InputId::LiveSearch
                    | InputId::NoteSearch
                    | InputId::PublishSearch => Kind::Search,
                    InputId::SshPort
                    | InputId::SshTunnelPort
                    | InputId::SshTargetPort
                    | InputId::SshTimeout
                    | InputId::SshKeepalive
                    | InputId::MonitorInterval
                    | InputId::MonitorTimeout
                    | InputId::MonitorRetries
                    | InputId::SitePort => Kind::Number,
                    InputId::DouyinLink
                    | InputId::LiveRoom
                    | InputId::LiveBilibili
                    | InputId::LiveSocket
                    | InputId::SftpRemote
                    | InputId::SftpLocal
                    | InputId::SftpTarget
                    | InputId::CustomAccent => Kind::Compact,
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
            .when(matches!(id, InputId::NoteBody | InputId::SftpText), |s| {
                s.h_full()
            })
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
            owner: cx.weak_entity(),
            id,
            text: self.input_value(id).to_owned(),
            placeholder,
            focus: self.desktop.layout_page() == self.desktop.page()
                && (self.features.active_input == Some(id)
                    || self.features.notes.desktop.focus == Some(id)),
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
