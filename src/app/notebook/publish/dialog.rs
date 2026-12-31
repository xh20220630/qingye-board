use super::*;
use crate::{app::kit_icon, ui::form};
use gpui_component::{
    Disableable,
    dialog::{Dialog, DialogFooter},
};

impl GxboardApp {
    fn publication_target(&self, site: &Site) -> Div {
        let server = self
            .state
            .ssh_profiles
            .iter()
            .find(|profile| profile.id == site.server)
            .map(|profile| profile.address())
            .unwrap_or_else(|| "连接已移除".to_owned());
        stack()
            .gap(px(3.))
            .child(
                line()
                    .child(kit_icon("globe", 17., fg_secondary()))
                    .child(div().font_weight(WEIGHT_MEDIUM).child(site.url.clone())),
            )
            .child(hint(format!(
                "{server}  ·  {}  ·  {}",
                site.project, site.service
            )))
    }

    pub(in crate::app) fn publishing_dialog(
        &self,
        dialog: Dialog,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Dialog {
        let panel = &self.features.notes.publishing;
        let busy = panel.busy.is_some();
        let site = self
            .state
            .publishing
            .site
            .clone()
            .and_then(|s| s.validate().ok());
        let mut body = stack();
        let mut footer = DialogFooter::new().items_center();
        let (icon, title) = match &panel.page {
            Page::Publish => ("send", "发布笔记"),
            Page::Published(_) => ("circle-check", "发布完成"),
            Page::Confirm { post, delete } => {
                if *delete {
                    ("trash", "删除网站文章")
                } else if post.draft {
                    ("upload", "重新上架")
                } else {
                    ("eye-off", "下架文章")
                }
            }
        };
        let close = self.icon_action(
            "publish-close",
            "x",
            if busy { "后台运行" } else { "关闭" },
            false,
            cx,
            |app, cx| {
                app.features.notes.publishing.open = false;
                cx.notify();
            },
        );
        match (&panel.page, site.as_ref()) {
            (Page::Publish, Some(site)) => {
                let f = &self.features.forms;
                let link = self.state.publishing.linked(self.features.notes.key());
                body = body.child(self.publication_target(site)).child(
                    div()
                        .truncate()
                        .text_size(px(19.))
                        .font_weight(WEIGHT_SEMIBOLD)
                        .child(if f.note_title.trim().is_empty() {
                            "未填写标题".to_string()
                        } else {
                            f.note_title.clone()
                        }),
                );
                if let Some(link) = link {
                    body = body.child(hint(format!(
                        "更新 {}，保留原有日期、摘要和标签。",
                        link.path
                    )));
                } else {
                    body = body
                        .child(form::stacked(
                            "文章路径",
                            self.input_box_enabled(
                                InputId::PublishSlug,
                                "my-first-post",
                                !busy,
                                cx,
                            ),
                        ))
                        .child(
                            hint(format!("{}/posts/{}/", site.url, f.publish_slug.trim()))
                                .truncate(),
                        )
                        .child(form::stacked(
                            "摘要（可选）",
                            self.input_box_enabled(
                                InputId::PublishDescription,
                                "用于文章列表和搜索结果",
                                !busy,
                                cx,
                            ),
                        ))
                        .child(form::stacked(
                            "标签（可选）",
                            self.input_box_enabled(InputId::PublishTags, "使用逗号分隔", !busy, cx),
                        ));
                }
                body = body.child(hint(format!(
                    "将先保存到本机，再公开发布 {} 字正文。重建会包含服务器项目中的其他改动，请检查私密信息和本地图片链接。",
                    f.note_body.chars().count()
                )));
                footer = footer
                    .child(
                        self.icon_action(
                            "publish-site",
                            "settings-2",
                            "发布设置",
                            false,
                            cx,
                            Self::open_publish_settings,
                        )
                        .disabled(busy),
                    )
                    .child(div().flex_1())
                    .child(close)
                    .child(
                        self.icon_action(
                            "publish-submit",
                            "send",
                            if link.is_some() {
                                "更新发布"
                            } else {
                                "确认发布"
                            },
                            true,
                            cx,
                            Self::submit_publication,
                        )
                        .disabled(busy),
                    );
            }
            (Page::Confirm { post, delete }, Some(site)) => {
                let site = site.clone();
                let job = if *delete {
                    Job::Delete(post.clone())
                } else {
                    Job::Toggle(post.clone())
                };
                body = body
                    .child(self.publication_target(&site))
                    .child(div().font_weight(WEIGHT_SEMIBOLD).child(post.title.clone()))
                    .child(hint(post.path.clone()))
                    .child(hint(if *delete {
                        "将永久删除服务器上的源文件并重建网站。本地笔记保留，操作无法撤销。"
                    } else if post.draft {
                        "将公开服务器上的草稿并重建网站，不包含本地修改。"
                    } else {
                        "文章将从网站下架，服务器保留草稿，本地笔记不变。"
                    }));
                footer = footer
                    .child(
                        self.icon_action(
                            "post-back",
                            "arrow-left",
                            "返回",
                            false,
                            cx,
                            |app, cx| {
                                app.features.notes.publishing.open = false;
                                app.features.notes.publishing.clear_check();
                                cx.notify();
                            },
                        )
                        .disabled(busy),
                    )
                    .child(div().flex_1())
                    .child(
                        self.icon_action(
                            "post-confirm",
                            icon,
                            if *delete {
                                "确认删除"
                            } else if post.draft {
                                "确认上架"
                            } else {
                                "确认下架"
                            },
                            true,
                            cx,
                            move |app, cx| app.start_publication(site.clone(), job.clone(), cx),
                        )
                        .when(*delete, |s| s.danger())
                        .disabled(busy),
                    );
            }
            (Page::Published(url), _) => {
                let url = url.clone();
                body = body.child(hint(url.clone()));
                footer = footer.child(close).child(self.icon_action(
                    "post-view",
                    "external-link",
                    "查看文章",
                    true,
                    cx,
                    move |_, cx| cx.open_url(&url),
                ));
            }
            _ => {
                body = body.child(hint("请重新配置发布站点"));
                footer = footer.child(close);
            }
        }
        let manage = matches!(panel.page, Page::Published(_));
        if manage {
            body = body.child(
                self.icon_action(
                    "publish-manage",
                    "globe",
                    "管理网站文章",
                    false,
                    cx,
                    Self::open_publications,
                )
                .disabled(busy)
                .ghost(),
            );
        }
        let height = (window.viewport_size().height - px(252.)).clamp(px(210.), px(550.));
        dialog
            .title_with_icon(title, kit_icon(icon, 19., fg_color()))
            .w(px(558.))
            .overlay_closable(false)
            .child(
                div()
                    .id(format!("publish-scroll-{title}"))
                    .debug_selector(|| "publish-body".into())
                    .max_h(height)
                    .overflow_y_scroll()
                    .child(body),
            )
            .when(busy || !panel.message.is_empty(), |d| {
                d.child(
                    line()
                        .when(busy, |s| s.child(gpui_component::spinner::Spinner::new()))
                        .child(
                            hint(panel.busy.unwrap_or(&panel.message).to_owned())
                                .min_w_0()
                                .text_color(if panel.error {
                                    danger_text()
                                } else {
                                    fg_secondary()
                                }),
                        ),
                )
            })
            .footer(footer)
    }
}
