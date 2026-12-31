use super::*;

impl GxboardApp {
    fn start_pairing(&mut self, index: Option<usize>, first: bool, cx: &mut Context<Self>) {
        let p = &mut self.features.entertainment;
        if p.task.is_some() || p.pair.is_some() || p.read_error.is_some() {
            return;
        }
        let name = if let Some(index) = index {
            p.library.profiles[index].name.clone()
        } else {
            let input = self.features.forms.douyin_name.trim();
            if input.is_empty() {
                format!("抖音账号 {}", p.library.profiles.len())
            } else {
                input.chars().take(24).collect()
            }
        };
        p.removing = None;
        p.editing = None;
        p.pair = Some(Pairing {
            index,
            name,
            status: "正在准备独立的抖音登录档案…",
            login: None,
        });
        self.request_douyin(Request::Pair(first), cx);
    }

    pub(super) fn confirm_pairing(&mut self, cx: &mut Context<Self>) {
        let p = &mut self.features.entertainment;
        let Some(pair) = &p.pair else { return };
        let Some((handle, draft_profile)) = &pair.login else {
            return;
        };
        let binding = profiles::Binding {
            handle: handle.clone(),
            folder: draft_profile.folder.clone(),
        };
        let draft = (p.return_channel
            && (p.library.active == 0 || pair.index == Some(p.library.active)))
        .then(|| (self.features.forms.douyin_query.clone(), p.options));
        let mut data = p.library.clone();
        // 先写入档案索引，保存成功后才释放旧登录并接管新目录。
        let index = match pair.index {
            Some(i) => i,
            None => {
                data.profiles.push(Profile::new(pair.name.clone()));
                data.profiles.len() - 1
            }
        };
        let profile = &mut data.profiles[index];
        profile.uid = profile.id.clone();
        profile.session = None;
        let old = profile.web.replace(binding);
        let changed = index != data.active;
        let last = p.profile().id.clone();
        data.active = index;
        if p.commit(data) {
            if let Some((_, mut pending)) = p.pair.take().and_then(|pair| pair.login) {
                pending.commit();
            }
            if let Some(old) = old {
                old.clean();
            }
            self.features.forms.douyin_name.clear();
            if changed {
                self.load_douyin_playback(Some(last));
            } else {
                p.source = Source::Account;
                p.playback.requested_feed = false;
            }
            if let Some((terms, options)) = draft {
                self.features.forms.douyin_query = terms;
                self.features.entertainment.options = options;
                self.show_entertainment(Tab::Channels, cx);
            } else {
                self.show_entertainment(Tab::Home, cx);
            }
            self.set_toast("已绑定抖音账号，登录已保存在本机", cx);
        }
        cx.notify();
    }

    pub(super) fn remove_profile(&mut self, index: usize, cx: &mut Context<Self>) {
        let p = &mut self.features.entertainment;
        if index == 0 || p.removing != Some(index) || index >= p.library.profiles.len() {
            return;
        }
        let active = p.library.active == index;
        match p.library.without_profile(index) {
            Err(error) => p.error = Some(error.into()),
            Ok(data) => {
                if let Some(web) = &p.library.profiles[index].web {
                    web.clean();
                }
                p.parked.remove(&p.library.profiles[index].id);
                p.library = data;
                p.removing = None;
                p.error = None;
                if active {
                    self.load_douyin_playback(None);
                }
                self.set_toast("已移除账号和关联记录", cx);
            }
        }
        cx.notify();
    }

    pub(in crate::app) fn douyin_accounts(&self, cx: &mut Context<Self>) -> Div {
        let p = &self.features.entertainment;
        let locked = p.task.is_some() || p.pair.is_some();
        let mut main = col()
            .gap(px(16.))
            .debug_selector(|| "douyin-accounts".to_string())
            .child(
                row()
                    .gap(px(12.))
                    .child(logo(40.))
                    .child(
                        col()
                            .flex_1()
                            .gap(px(2.))
                            .child(heading("抖音"))
                            .child(muted(
                                "用手机在抖音官网扫码。每个账号独立保存登录，搜索和推荐在青野中展示。",
                            )),
                    )
                    .child(self.icon_action(
                        "dy-back",
                        "arrow-up-right",
                        "打开抖音",
                        false,
                        cx,
                        |a, c| a.show_entertainment(Tab::Home, c),
                    )),
            );
        if let Some(error) = p.read_error {
            return main.child(muted(error).text_color(danger_text()));
        }
        if let Some(error) = &p.error {
            main = main.child(muted(error.clone()).text_color(danger_text()));
        }
        if let Some(pair) = &p.pair {
            let mut view = ws::panel()
                .p(px(18.))
                .items_center()
                .gap(px(12.))
                .child(heading(pair.name.clone()));
            if let Some((handle, _)) = &pair.login {
                view = view
                    .child(muted(pair.status))
                    .child(heading(format!("抖音号  {handle}")));
            } else {
                view = view.child(ui::Loading::banner(pair.status, &ui::art::STATION));
            }
            view = view.child(
                row()
                    .child(
                        self.icon_action("dy-cancel-pair", "x", "取消", false, cx, |a, c| {
                            a.cancel_pairing();
                            c.notify();
                        }),
                    )
                    .when(pair.login.is_some(), |s| {
                        s.child(self.icon_action(
                            "dy-confirm-pair",
                            "check",
                            "确认绑定",
                            true,
                            cx,
                            Self::confirm_pairing,
                        ))
                    }),
            );
            return main.child(view);
        }
        if p.task.is_some() {
            main = main.child(self.douyin_progress(cx));
        }
        if p.library.profiles.len() > 1 {
            let mut list = col().gap(px(6.)).child(heading("本机账号"));
            for (i, profile) in p.library.profiles.iter().enumerate().skip(1) {
                let bound = !profile.uid.is_empty();
                let selected = p.library.active == i;
                let label = if let Some(web) = &profile.web {
                    format!("抖音号  {} · 本机档案", web.handle)
                } else if bound {
                    format!("UID  {} · 旧版档案，请另行扫码添加", profile.uid)
                } else {
                    "待确认 · 继续扫码或移除".into()
                };
                let mut item = col()
                    .gap(px(8.))
                    .border_b_1()
                    .border_color(border_soft())
                    .py(px(10.));
                if p.editing == Some(i) {
                    item = item.child(
                        row()
                            .child(div().flex_1().min_w_0().child(self.input_box(
                                InputId::DouyinName,
                                "账号备注",
                                cx,
                            )))
                            .child(self.icon_action(
                                "dy-save-name",
                                "check",
                                "保存",
                                true,
                                cx,
                                move |a, c| {
                                    let name = a.features.forms.douyin_name.trim();
                                    if name.is_empty() {
                                        a.set_toast("请填写账号备注", c);
                                        return;
                                    }
                                    let p = &mut a.features.entertainment;
                                    let mut data = p.library.clone();
                                    data.profiles[i].name = name.chars().take(24).collect();
                                    if p.commit(data) {
                                        p.editing = None;
                                        a.features.forms.douyin_name.clear();
                                    }
                                    c.notify();
                                },
                            ))
                            .child(mini("dy-cancel-name", "x", "取消重命名").on_click(
                                cx.listener(|a, _, _, c| {
                                    a.features.entertainment.editing = None;
                                    a.features.forms.douyin_name.clear();
                                    c.notify();
                                }),
                            )),
                    );
                } else if p.removing == Some(i) {
                    item = item
                        .child(
                            muted(format!(
                                "移除「{}」的{}、规则与拦截记录？此操作无法撤销。{}",
                                profile.name,
                                if profile
                                    .web
                                    .as_ref()
                                    .is_some_and(profiles::Binding::retained)
                                {
                                    "绑定"
                                } else {
                                    "本机会话"
                                },
                                if profile
                                    .web
                                    .as_ref()
                                    .is_some_and(profiles::Binding::retained)
                                {
                                    "原验证窗口的登录将保留。"
                                } else {
                                    ""
                                }
                            ))
                            .text_color(danger_text()),
                        )
                        .child(
                            row()
                                .child(self.icon_action(
                                    "dy-keep",
                                    "x",
                                    "取消",
                                    false,
                                    cx,
                                    |a, c| {
                                        a.features.entertainment.removing = None;
                                        c.notify();
                                    },
                                ))
                                .child(
                                    self.icon_action(
                                        "dy-remove",
                                        "trash",
                                        "确认移除",
                                        false,
                                        cx,
                                        move |a, c| a.remove_profile(i, c),
                                    )
                                    .danger(),
                                ),
                        );
                } else {
                    item = item.child(
                        row()
                            .flex_wrap()
                            .child(
                                col()
                                    .flex_1()
                                    .min_w(px(105.))
                                    .gap(px(2.))
                                    .child(heading(profile.name.clone()).text_size(px(14.)))
                                    .child(muted(label).text_size(px(12.)).truncate()),
                            )
                            .when(selected, |s| {
                                s.child(muted("使用中").text_color(success_text_color()))
                            })
                            .when(bound && !selected, |s| {
                                s.child(
                                    self.icon_action(
                                        ("dy-switch", i),
                                        "arrow-left-right",
                                        "切换",
                                        false,
                                        cx,
                                        move |a, c| a.switch_douyin(i, c),
                                    )
                                    .disabled(locked),
                                )
                            })
                            .child(
                                self.icon_action(
                                    ("dy-login", i),
                                    "scan-qr-code",
                                    if bound {
                                        "重新扫码"
                                    } else {
                                        "继续绑定"
                                    },
                                    false,
                                    cx,
                                    move |a, c| a.start_pairing(Some(i), false, c),
                                )
                                .disabled(locked || (bound && profile.web.is_none())),
                            )
                            .child(
                                mini(("dy-edit", i), "pencil", "修改备注")
                                    .disabled(locked)
                                    .on_click(cx.listener(move |a, _, _, c| {
                                        let p = &mut a.features.entertainment;
                                        a.features.forms.douyin_name =
                                            p.library.profiles[i].name.clone();
                                        p.editing = Some(i);
                                        p.removing = None;
                                        c.notify();
                                    })),
                            )
                            .child(
                                mini(("dy-delete", i), "trash", "移除账号")
                                    .disabled(locked)
                                    .on_click(cx.listener(move |a, _, _, c| {
                                        a.features.entertainment.removing = Some(i);
                                        a.features.entertainment.editing = None;
                                        a.features.forms.douyin_name.clear();
                                        c.notify();
                                    })),
                            ),
                    );
                }
                list = list.child(item);
            }
            main = main.child(list);
        }
        if p.editing.is_none() && p.removing.is_none() {
            if p.first_login_available
                && !p
                    .library
                    .profiles
                    .iter()
                    .any(|p| p.web.as_ref().is_some_and(profiles::Binding::retained))
            {
                main = main.child(
                    row()
                        .flex_wrap()
                        .child(muted("本机有已保留的抖音登录，可核对后直接绑定。").flex_1())
                        .child(
                            self.icon_action(
                                "dy-reuse",
                                "user-round",
                                "使用已有登录",
                                false,
                                cx,
                                |a, c| a.start_pairing(None, true, c),
                            )
                            .disabled(locked),
                        ),
                );
            }
            main = main.child(
                ws::panel().p(px(16.)).child(
                    row()
                        .child(div().flex_1().min_w_0().child(self.input_box(
                            InputId::DouyinName,
                            "新账号备注，例如「日常」",
                            cx,
                        )))
                        .child(
                            self.icon_action(
                                "dy-bind",
                                "scan-qr-code",
                                "添加抖音账号",
                                true,
                                cx,
                                |a, c| a.start_pairing(None, false, c),
                            )
                            .disabled(locked),
                        ),
                ),
            );
        }
        main
    }
}
