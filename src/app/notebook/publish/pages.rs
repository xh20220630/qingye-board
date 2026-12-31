use super::*;
use crate::{app::kit_icon, ui::form};
use gpui_component::{
    Disableable,
    menu::{DropdownMenu, PopupMenuItem},
};

impl GxboardApp {
    fn site_fields(&self, cx: &mut Context<Self>) -> Div {
        let panel = &self.features.notes.publishing;
        let enabled = panel.busy.is_none();
        let profiles = self
            .state
            .ssh_profiles
            .iter()
            .filter(|s| publishing::ssh(s))
            .map(|s| (s.id.clone(), format!("{}  ·  {}", s.name, s.address())))
            .collect::<Vec<_>>();
        let current = profiles
            .iter()
            .find(|(id, _)| id == &panel.server)
            .map(|(_, name)| name.clone())
            .unwrap_or_else(|| {
                if profiles.is_empty() {
                    "请先在「服务器」添加 SSH 连接"
                } else {
                    "选择服务器"
                }
                .into()
            });
        let owner = cx.weak_entity();
        let selected = panel.server.clone();
        let host = form::select("publish-host", current)
            .w_full()
            .disabled(!enabled || profiles.is_empty())
            .dropdown_menu(move |mut menu, _, _| {
                menu = menu.min_w(px(300.)).accessibility_label("选择发布服务器");
                for (id, name) in &profiles {
                    let target = id.clone();
                    let owner = owner.clone();
                    menu = menu.item(
                        PopupMenuItem::new(name.clone())
                            .checked(id == &selected)
                            .on_click(move |_, _, cx| {
                                let _ = owner.update(cx, |app, cx| {
                                    let panel = &mut app.features.notes.publishing;
                                    panel.server = target.clone();
                                    panel.message.clear();
                                    cx.notify();
                                });
                            }),
                    );
                }
                menu
            });
        let mut field = |id, label, placeholder| {
            form::stacked(label, self.input_box_enabled(id, placeholder, enabled, cx))
        };
        let directories = line()
            .child(
                field(
                    InputId::PublishPosts,
                    "文章目录（相对项目）",
                    "src/content/posts",
                )
                .flex_1(),
            )
            .child(field(InputId::PublishService, "Compose 服务名", "blog").w(px(168.)));

        stack()
            .gap(px(16.))
            .child(section_heading("globe", "公开站点"))
            .child(field(
                InputId::PublishUrl,
                "网站域名",
                "https://blog.example.com",
            ))
            .child(hint(
                "用于生成文章链接和构建站点。请使用已完成解析的域名或服务器地址。",
            ))
            .child(section_heading("server", "服务器部署").mt(px(10.)))
            .child(form::stacked("SSH 服务器", host))
            .child(field(
                InputId::PublishProject,
                "服务器项目目录",
                "/srv/qingye_blog",
            ))
            .child(directories)
            .child(hint(
                "使用 SSH 连接 Linux 主机，通过 Python 3.8+ 和 Docker Compose 重建指定的博客服务。",
            ))
    }

    fn publication_rows(&self, site: &Site, cx: &mut Context<Self>) -> Div {
        let panel = &self.features.notes.publishing;
        let busy = panel.busy.is_some();
        let query = self.features.forms.publish_search.trim().to_lowercase();
        let mut list = stack().gap_0();
        let mut count = 0;
        for (i, post) in panel.posts.iter().enumerate() {
            if (panel.filter == 1 && (!post.valid || post.draft))
                || (panel.filter == 2 && (!post.valid || !post.draft))
            {
                continue;
            }
            if !query.is_empty()
                && !format!("{} {}", post.title, post.path)
                    .to_lowercase()
                    .contains(&query)
            {
                continue;
            }
            count += 1;
            let open = site.article_url(&post.slug);
            let pull = post.clone();
            let toggle = post.clone();
            let deletion = post.clone();
            let destination = site.clone();
            let status = if !post.valid {
                "格式异常"
            } else if post.draft {
                "草稿"
            } else {
                "已发布"
            };
            list = list.child(
                line()
                    .px(px(8.))
                    .hover(|s| s.bg(primary_soft()))
                    .py(px(14.))
                    .border_b_1()
                    .border_color(border_soft())
                    .child(kit_icon(
                        if post.draft { "file-pen" } else { "file-text" },
                        17.,
                        fg_secondary(),
                    ))
                    .child(
                        stack()
                            .flex_1()
                            .gap(px(3.))
                            .child(
                                div()
                                    .truncate()
                                    .font_weight(WEIGHT_MEDIUM)
                                    .child(post.title.clone()),
                            )
                            .child(hint(format!("{}   ·   {}", post.date, post.path)).truncate()),
                    )
                    .child(hint(status).text_color(if !post.valid {
                        danger_text()
                    } else if post.draft {
                        fg_muted()
                    } else {
                        success_text_color()
                    }))
                    .when(post.valid, |s| {
                        s.child(
                            mini(("post-visit", i), "external-link", "打开网站文章")
                                .disabled(post.draft || busy)
                                .on_click(cx.listener(move |_, _, _, cx| cx.open_url(&open))),
                        )
                        .child(
                            self.icon_action(
                                ("post-pull", i),
                                "file-down",
                                "拉取副本",
                                false,
                                cx,
                                move |app, cx| {
                                    app.start_publication(
                                        destination.clone(),
                                        Job::Pull(pull.clone()),
                                        cx,
                                    )
                                },
                            )
                            .disabled(busy),
                        )
                        .child(
                            mini(
                                ("post-toggle", i),
                                if post.draft { "upload" } else { "eye-off" },
                                if post.draft {
                                    "重新上架"
                                } else {
                                    "下架为草稿"
                                },
                            )
                            .disabled(busy)
                            .on_click(cx.listener(
                                move |app, _, _, cx| {
                                    app.features.notes.publishing.show(Page::Confirm {
                                        post: toggle.clone(),
                                        delete: false,
                                    });
                                    cx.notify();
                                },
                            )),
                        )
                        .child(
                            self.icon_action(
                                ("post-delete", i),
                                "trash",
                                "删除",
                                false,
                                cx,
                                move |app, cx| {
                                    app.features.notes.publishing.show(Page::Confirm {
                                        post: deletion.clone(),
                                        delete: true,
                                    });
                                    cx.notify();
                                },
                            )
                            .ghost()
                            .disabled(busy),
                        )
                    }),
            );
        }
        if count == 0 && !busy && !panel.error {
            list = list.child(
                hint(if query.is_empty() && panel.filter == 0 {
                    "网站还没有文章，可以从本地笔记发布。"
                } else {
                    "没有匹配的文章"
                })
                .py(px(32.))
                .text_center(),
            );
        }
        let mut filters = line().gap(px(4.));
        for (index, (symbol, label)) in
            [("files", "全部"), ("globe", "已发布"), ("file-pen", "草稿")]
                .into_iter()
                .enumerate()
        {
            filters = filters.child(
                self.icon_action(
                    ("website-filter", index),
                    symbol,
                    label,
                    false,
                    cx,
                    move |a, cx| {
                        a.features.notes.publishing.filter = index;
                        cx.notify();
                    },
                )
                .ghost()
                .when(panel.filter == index, |b| b.bg(picked_color())),
            );
        }
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .gap(px(14.))
            .child(
                line()
                    .child(filters)
                    .child(div().flex_1())
                    .child(div().w(px(245.)).child(self.input_box(
                        InputId::PublishSearch,
                        "搜索标题或文件路径",
                        cx,
                    )))
                    .child(
                        self.icon_action(
                            "publish-refresh",
                            "refresh-cw",
                            "刷新",
                            false,
                            cx,
                            Self::open_publications,
                        )
                        .disabled(busy),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .border_t_1()
                    .border_color(border_soft())
                    .id("website-article-list")
                    .overflow_y_scroll()
                    .child(list),
            )
            .child(
                line()
                    .border_t_1()
                    .border_color(border_soft())
                    .pt(px(12.))
                    .child(hint(format!("共 {count} 篇")))
                    .child(divider())
                    .child(hint("拉取会创建本地副本，保留原稿。")),
            )
    }

    fn publication_feedback(&self) -> Div {
        let panel = &self.features.notes.publishing;
        let text = panel.busy.unwrap_or(&panel.message);
        let color = if panel.error {
            danger_text()
        } else {
            fg_secondary()
        };
        line().when(!text.is_empty() && !panel.open, |s| {
            s.when_else(
                panel.busy.is_some(),
                |s| s.child(gpui_component::spinner::Spinner::new()),
                |s| {
                    s.child(kit_icon(
                        if panel.error {
                            "circle-alert"
                        } else {
                            "circle-check"
                        },
                        16.,
                        color,
                    ))
                },
            )
            .child(hint(text.to_owned()).min_w_0().text_color(color))
        })
    }

    pub(in crate::app::notebook) fn website_page(&self, cx: &mut Context<Self>) -> Div {
        let target = self
            .state
            .publishing
            .site
            .clone()
            .and_then(|site| site.validate().ok());
        let mut content = sheet("website-page", 1100.);
        if let Some(site) = target {
            let url = site.url.clone();
            content = content
                .child(
                    line()
                        .child(page_title("网站文章"))
                        .child(div().flex_1())
                        .child(
                            self.icon_action(
                                "visit-blog",
                                "external-link",
                                site.url.clone(),
                                false,
                                cx,
                                move |_, cx| cx.open_url(&url),
                            )
                            .ghost()
                            .max_w(px(400.)),
                        ),
                )
                .child(self.publication_feedback())
                .child(self.publication_rows(&site, cx));
        } else {
            content = content.child(page_title("网站文章")).child(
                div()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap(px(14.))
                    .child(kit_icon("globe", 34., fg_secondary()))
                    .child(
                        div()
                            .text_size(px(18.))
                            .font_weight(WEIGHT_SEMIBOLD)
                            .child("连接你的博客"),
                    )
                    .child(hint("保存站点信息后，就可以在这里查看、拉取和管理文章。"))
                    .child(self.icon_action(
                        "connect-site",
                        "settings-2",
                        "发布设置",
                        true,
                        cx,
                        |app, cx| {
                            app.open_publish_settings(cx);
                            app.features.notes.publishing.after_setup = Some(Section::Website);
                        },
                    )),
            );
        }
        page_frame(content)
    }

    pub(in crate::app::notebook) fn publish_settings_page(&self, cx: &mut Context<Self>) -> Div {
        let panel = &self.features.notes.publishing;
        let busy = panel.busy.is_some();
        let changed = self.draft_site().ok() != self.state.publishing.site
            || self.state.publishing.site.is_none();
        page_frame(
            sheet("site-page", 760.)
                .child(
                    line()
                        .child(page_title("发布设置"))
                        .child(div().flex_1())
                        .child(hint(if self.state.publishing.site.is_none() {
                            "尚未配置"
                        } else if changed {
                            "有未保存的修改"
                        } else {
                            "已保存"
                        })),
                )
                .child(
                    div()
                        .flex_1()
                        .min_h_0()
                        .id("site-scroll")
                        .overflow_y_scroll()
                        .child(self.site_fields(cx).px(px(2.)).py(px(6.))),
                )
                .child(self.publication_feedback())
                .child(
                    line()
                        .border_t_1()
                        .border_color(border_soft())
                        .pt(px(16.))
                        .child(
                            self.icon_action(
                                "publish-check",
                                "plug",
                                "测试连接",
                                false,
                                cx,
                                |a, cx| a.configure_site(true, cx),
                            )
                            .disabled(busy),
                        )
                        .child(div().flex_1())
                        .when(changed && self.state.publishing.site.is_some(), |s| {
                            s.child(
                                self.icon_action(
                                    "reset-site",
                                    "undo-2",
                                    "还原",
                                    false,
                                    cx,
                                    |a, cx| {
                                        a.load_site_fields();
                                        cx.notify()
                                    },
                                )
                                .disabled(busy),
                            )
                        })
                        .child(
                            self.icon_action(
                                "publish-config-save",
                                "save",
                                if panel.after_setup.is_some() {
                                    "保存并继续"
                                } else {
                                    "保存设置"
                                },
                                true,
                                cx,
                                |a, cx| a.configure_site(false, cx),
                            )
                            .disabled(busy),
                        ),
                ),
        )
    }
}

fn page_frame(content: Div) -> Div {
    ws::split(false).child(
        ws::document()
            .items_center()
            .px(px(26.))
            .py(px(22.))
            .child(content),
    )
}

fn sheet(id: &'static str, width: f32) -> Div {
    div()
        .debug_selector(move || id.into())
        .flex()
        .flex_col()
        .flex_1()
        .min_h_0()
        .w_full()
        .max_w(px(width))
        .gap(px(16.))
}

fn page_title(title: &'static str) -> Div {
    div()
        .text_size(px(24.))
        .line_height(px(34.))
        .font_weight(WEIGHT_SEMIBOLD)
        .child(title)
}

fn section_heading(symbol: &'static str, title: &'static str) -> Div {
    line()
        .border_b_1()
        .border_color(border_soft())
        .pb(px(10.))
        .child(kit_icon(symbol, 17., fg_secondary()))
        .child(
            div()
                .text_size(px(16.))
                .font_weight(WEIGHT_SEMIBOLD)
                .child(title),
        )
}
