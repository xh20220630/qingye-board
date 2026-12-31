mod dialog;
mod pages;
use super::desktop::Section;
use super::*;
use crate::publishing::{self, Job, Outcome, Post, Site};

fn line() -> Div {
    div()
        .flex()
        .items_center()
        .min_w_0()
        .gap(px(8.))
        .flex_none()
}
fn stack() -> Div {
    div().flex().flex_col().min_w_0().gap(px(12.)).flex_none()
}
fn hint(text: impl Into<SharedString>) -> Div {
    div()
        .text_size(px(13.))
        .line_height(px(20.))
        .text_color(fg_secondary())
        .child(text.into())
}

#[derive(Default, Clone)]
enum Page {
    #[default]
    Publish,
    Confirm {
        post: Post,
        delete: bool,
    },
    Published(String),
}

#[derive(Default)]
pub(in crate::app) struct Panel {
    pub(in crate::app) open: bool,
    pub(super) busy: Option<&'static str>,
    page: Page,
    server: String,
    posts: Vec<Post>,
    message: String,
    error: bool,
    after_setup: Option<Section>,
    settings_loaded: bool,
    filter: usize,
    refresh_when_idle: bool,
}

impl Panel {
    pub(in crate::app) fn clear_check(&mut self) {
        self.message.clear();
        self.error = false;
    }

    fn show(&mut self, page: Page) {
        self.open = true;
        self.page = page;
        self.message.clear();
        self.error = false;
    }

    fn fail(&mut self, message: impl Into<String>) {
        self.message = message.into();
        self.error = true;
    }
}

#[cfg(all(test, debug_assertions, feature = "workspace-tests"))]
mod tests {
    use super::{GxboardApp, Outcome, Page, PersistentState, Post};
    use gpui::{AppContext, TestAppContext, VisualTestContext, px, size};
    #[gpui::test]
    fn publishing_setup_and_remote_copy_preserve_open_draft(cx: &mut TestAppContext) {
        use crate::store::SshProfile;
        cx.update(|app| {
            gpui_component::init(app);
            quiet_md_editor::embed::init(
                quiet_md_editor::embed::library_root(PersistentState::store_dir()),
                app,
            );
            crate::theme::sync_components(app);
            app.set_reduce_motion(true);
        });
        let board = cx.new(|cx| {
            let mut state = PersistentState::default();
            state.ssh_profiles.push(SshProfile {
                id: "example".into(),
                host: "example.invalid".into(),
                ..Default::default()
            });
            let mut app = GxboardApp::from_workspace(state, Default::default(), cx);
            app.open_notebook_window(cx);

            app.note_new(cx);
            app.features.forms.note_body = "另一份未保存草稿".into();
            app.open_publish(cx);
            app
        });
        let (_, cx) = cx.add_window_view(|w, cx| gpui_component::Root::new(board.clone(), w, cx));
        let draw = |cx: &mut VisualTestContext| {
            cx.update(|w, app| w.simulate_next_frame(app));
            cx.run_until_parked();
            cx.update(|w, app| w.draw(app).clear(app));
            let bounds = cx
                .debug_bounds("publish-body")
                .or_else(|| cx.debug_bounds("site-page"))
                .or_else(|| cx.debug_bounds("website-page"))
                .unwrap();
            assert!(
                bounds.left() >= px(0.)
                    && bounds.right() <= px(780.)
                    && bounds.bottom() <= px(590.),
                "{bounds:?}"
            );
        };
        cx.simulate_resize(size(px(780.), px(590.)));
        draw(cx);
        board.update(cx, |app, cx| {
            assert!(!app.features.notes.publishing.open);
            app.configure_site(false, cx);
            assert!(app.features.notes.publishing.error && app.state.publishing.site.is_none());
            app.features.forms.publish_url = "blog.example.org".into();
            app.features.forms.publish_project = "/srv/blog".into();
            app.features.notes.publishing.server = "example".into();
            app.configure_site(false, cx);
            assert!(
                app.features.notes.publishing.open
                    && matches!(app.features.notes.publishing.page, Page::Publish)
            );
            assert!(PersistentState::load().publishing.site.is_some());
        });
        draw(cx);
        let post = Post {
            title: "远程文章".into(),
            path: "demo.md".into(),
            version: "v1".into(),
            valid: true,
            ..Default::default()
        };
        board.update(cx, |app, cx| {
            app.features.notes.desktop.section = super::Section::Website;
            app.features.notes.publishing.open = false;
            app.features.notes.publishing.posts = vec![post.clone()];
            cx.notify();
        });
        draw(cx);
        board.update(cx, |app, cx| {
            app.features.notes.publishing.show(Page::Confirm {
                post: post.clone(),
                delete: true,
            });
            cx.notify();
        });
        draw(cx);
        board.update(cx, |app, cx| {
            app.features.notes.desktop.section = super::Section::Website;
            app.features.notes.publishing.open = false;
            let site = app.state.publishing.site.clone().unwrap();
            let original = app.features.notes.key().to_owned();
            app.apply_publication(
                site.clone(),
                Outcome::Pulled(post.clone(), "原文".into()),
                cx,
            )
            .unwrap();
            assert_eq!(app.features.notes.drafts[&original].1, "另一份未保存草稿");
            assert_eq!(app.features.forms.note_body, "原文");
            assert_eq!(
                app.state
                    .publishing
                    .linked(app.features.notes.key())
                    .unwrap()
                    .version,
                "v1"
            );
            assert_eq!(app.features.notes.view, 3);
            let id = app.features.notes.key().to_owned();
            app.features.notes.publishing.show(Page::Confirm {
                post: post.clone(),
                delete: false,
            });
            let hidden = Post {
                draft: true,
                version: "v2".into(),
                ..post
            };
            app.apply_publication(site.clone(), Outcome::Changed(hidden.clone(), None), cx)
                .unwrap();
            assert_eq!(app.state.publishing.linked(&id).unwrap().version, "v2");
            app.apply_publication(site, Outcome::Deleted(hidden.path), cx)
                .unwrap();
            assert!(app.state.publishing.linked(&id).is_none());
            assert!(
                app.state
                    .notes
                    .iter()
                    .any(|note| note.id == id && note.body == "原文")
            );
        });
    }
}

impl GxboardApp {
    pub(super) fn open_publish_settings(&mut self, cx: &mut Context<Self>) {
        let notes = &mut self.features.notes;
        notes.desktop.section = Section::Settings;
        notes.confirm_delete = false;
        let panel = &mut notes.publishing;
        panel.open = false;
        panel.after_setup = None;
        panel.clear_check();
        if !panel.settings_loaded {
            self.load_site_fields();
        }
        cx.notify();
    }

    fn load_site_fields(&mut self) {
        let site = self.state.publishing.site.as_ref();
        let panel = &mut self.features.notes.publishing;
        panel.settings_loaded = true;
        panel.clear_check();
        panel.server = site.map(|s| s.server.clone()).unwrap_or_default();
        let fields = &mut self.features.forms;
        fields.publish_url = site.map(|s| s.url.clone()).unwrap_or_default();
        fields.publish_project = site.map(|s| s.project.clone()).unwrap_or_default();
        fields.publish_posts = site.map_or_else(|| "src/content/posts".into(), |s| s.posts.clone());
        fields.publish_service = site.map_or_else(|| "blog".into(), |s| s.service.clone());
    }

    fn draft_site(&self) -> Result<Site, String> {
        let f = &self.features.forms;
        let site = Site {
            url: f.publish_url.clone(),
            server: self.features.notes.publishing.server.clone(),
            project: f.publish_project.clone(),
            posts: f.publish_posts.clone(),
            service: f.publish_service.clone(),
        }
        .validate()?;
        if !self
            .state
            .ssh_profiles
            .iter()
            .any(|p| publishing::ssh(p) && p.id == site.server)
        {
            return Err("未找到该 SSH 连接，请在服务器页添加或重新选择".into());
        }
        Ok(site)
    }

    pub(super) fn configure_site(&mut self, test: bool, cx: &mut Context<Self>) {
        if self.features.notes.publishing.busy.is_some() {
            return;
        }
        let result = self.draft_site().and_then(|site| {
            if test {
                self.start_publication(site, Job::Check, cx);
                return Ok(());
            }
            let mut next = self.snapshot_for_save();
            next.publishing.site = Some(site);
            next.save().map_err(|e| format!("发布设置未保存，{e}"))?;
            self.state.publishing = next.publishing;
            self.load_site_fields();
            let panel = &mut self.features.notes.publishing;
            panel.posts.clear();
            panel.filter = 0;
            self.features.forms.publish_search.clear();
            match panel.after_setup.take() {
                Some(Section::Editor) => {
                    self.show_note_editor(cx);
                    self.open_publish(cx);
                }
                Some(Section::Website) => self.open_publications(cx),
                _ => {
                    panel.open = false;
                    panel.message = "已保存发布设置".into();
                }
            }
            Ok(())
        });
        if let Err(e) = result {
            self.features.notes.publishing.fail(e)
        }
        cx.notify();
    }

    pub(super) fn open_publish(&mut self, cx: &mut Context<Self>) {
        if self.features.notes.publishing.busy.is_some() {
            return;
        }
        if self.state.publishing.site.is_none() {
            self.open_publish_settings(cx);
            self.features.notes.publishing.after_setup = Some(Section::Editor);
            return;
        }
        self.features.notes.publishing.show(Page::Publish);
        let fields = &mut self.features.forms;
        fields.publish_slug = format!("note-{}", &uuid::Uuid::new_v4().simple().to_string()[..12]);
        fields.publish_tags.clear();
        fields.publish_description.clear();
        cx.notify();
    }

    fn submit_publication(&mut self, cx: &mut Context<Self>) {
        let result = (|| -> Result<(), String> {
            let f = &self.features.forms;
            if f.note_title.trim().is_empty() || f.note_body.trim().is_empty() {
                return Err("请先补全笔记标题和正文".into());
            }
            let site = self
                .state
                .publishing
                .site
                .clone()
                .ok_or("请先完成发布设置")?
                .validate()?;
            let (path, version) = match self.state.publishing.linked(self.features.notes.key()) {
                Some(link) => (link.path.clone(), link.version.clone()),
                None => (publishing::new_path(&f.publish_slug)?, String::new()),
            };
            if !self.try_save_note(cx) {
                return Err("本地保存失败，未向网站提交".into());
            }
            let f = &self.features.forms;
            let job = Job::Publish {
                id: self.features.notes.key().to_owned(),
                title: f.note_title.clone(),
                body: f.note_body.clone(),
                path,
                version,
                tags: f
                    .publish_tags
                    .split([',', '，'])
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned)
                    .collect(),
                description: f.publish_description.trim().to_owned(),
            };
            self.start_publication(site, job, cx);
            Ok(())
        })();
        if let Err(e) = result {
            self.features.notes.publishing.fail(e)
        }
        cx.notify();
    }

    pub(super) fn open_publications(&mut self, cx: &mut Context<Self>) {
        let notes = &mut self.features.notes;
        notes.desktop.section = Section::Website;
        notes.confirm_delete = false;
        let panel = &mut notes.publishing;
        panel.open = false;
        if panel.busy.is_some() {
            panel.refresh_when_idle = true;
        } else {
            panel.clear_check();
            panel.posts.clear();
            if let Some(site) = self.state.publishing.site.clone() {
                self.start_publication(site, Job::List, cx);
            }
        }
        cx.notify();
    }

    fn start_publication(&mut self, site: Site, job: Job, cx: &mut Context<Self>) {
        let panel = &mut self.features.notes.publishing;
        if panel.busy.is_some() {
            return;
        }
        let Some(profile) = self
            .state
            .ssh_profiles
            .iter()
            .find(|p| p.id == site.server && publishing::ssh(p))
            .cloned()
        else {
            panel.fail("找不到已配置的 SSH 连接，请重新设置");
            cx.notify();
            return;
        };
        panel.error = false;
        panel.message.clear();
        panel.busy = Some(match &job {
            Job::List => "正在读取网站文章…",
            Job::Check => "正在检查服务器和部署目录…",
            Job::Pull(_) => "正在拉取文章…",
            _ => "正在构建并更新网站…",
        });
        let origin = self.features.notes.desktop.section;
        let destination = site.clone();
        let task = cx.background_spawn(async move { publishing::run(profile, destination, job) });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |app, cx| {
                app.features.notes.publishing.busy = None;
                let message =
                    match result.and_then(|outcome| app.apply_publication(site, outcome, cx)) {
                        Ok(text) => text,
                        Err(e) => {
                            app.features.notes.publishing.error = true;
                            e
                        }
                    };
                let current = app.features.notes.desktop.section;
                let panel = &mut app.features.notes.publishing;
                let refresh = std::mem::take(&mut panel.refresh_when_idle);
                if origin != current || (!panel.open && current == Section::Editor) {
                    panel.clear_check();
                    if !message.is_empty() {
                        app.note_notice(message, cx);
                    }
                } else {
                    panel.message = message;
                }
                if refresh && current == Section::Website && origin != Section::Website {
                    app.open_publications(cx);
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn apply_publication(
        &mut self,
        site: Site,
        outcome: Outcome,
        cx: &mut Context<Self>,
    ) -> Result<String, String> {
        if matches!(outcome, Outcome::Checked) {
            if self.draft_site()? != site {
                return Err("设置发生变化，请重新测试".into());
            }
            return Ok("SSH 连接正常，文章目录可写，Compose 服务正在运行".into());
        }
        if self.state.publishing.site.as_ref() != Some(&site) {
            return Err("目标站点已切换，请刷新".into());
        }
        let panel = &mut self.features.notes.publishing;
        let settings = &mut self.state.publishing;
        let message = match outcome {
            Outcome::Checked => unreachable!(),
            Outcome::Listed(posts) => {
                panel.posts = posts;
                return Ok(String::new());
            }
            Outcome::Pulled(post, body) => {
                // 即使文章已经关联本地原稿，也创建独立副本，避免覆盖尚未合并的修改。
                let note = Note {
                    id: uuid::Uuid::new_v4().to_string(),
                    title: post.title.clone(),
                    body,
                    quiet_xml: None,
                };
                let id = note.id.clone();
                let mut snapshot = self.snapshot_for_save();
                snapshot.publishing.link(&site, id.clone(), &post);
                commit_note(
                    &mut self.state,
                    snapshot,
                    NoteChange::Save(note),
                    PersistentState::save,
                )?;
                if self.features.notes.desktop.section == Section::Website {
                    self.features.notes.publishing.open = false;
                    self.note_select(&id, cx);
                    self.features.notes.view = 3;
                }
                return Ok("已拉取为本地副本，使用源码模式保留原始 Markdown".into());
            }
            Outcome::Changed(post, local) => {
                if let Some(id) = local {
                    if self.state.notes.iter().any(|n| n.id == id) {
                        settings.link(&site, id, &post)
                    }
                    panel.page = Page::Published(site.article_url(&post.slug));
                    "已发布，博客服务已启动"
                } else {
                    if let Page::Confirm { post: before, .. } = &panel.page {
                        for link in &mut settings.links {
                            if link.site == site
                                && link.path == post.path
                                && link.version == before.version
                            {
                                link.version = post.version.clone();
                            }
                        }
                    }
                    let draft = post.draft;
                    if let Some(row) = panel.posts.iter_mut().find(|p| p.path == post.path) {
                        *row = post
                    }
                    panel.open = false;
                    if draft {
                        "已下架，服务器保留草稿"
                    } else {
                        "已重新上架"
                    }
                }
            }
            Outcome::Deleted(path) => {
                settings.links.retain(|l| l.site != site || l.path != path);
                panel.posts.retain(|p| p.path != path);
                panel.open = false;
                "已删除网站文章，本地笔记仍保留"
            }
        };
        self.persist();
        if self.save_error.is_some() {
            return Err(format!("{message}。本地关联未能保存，请刷新并核对后再发布"));
        }
        Ok(message.into())
    }
}
