use super::{GxboardApp, state::InputId};
use crate::{
    net::{self, HttpResponse},
    store::{Note, WebDav},
    theme::*,
};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use gpui::{prelude::*, *};

fn endpoint(cfg: &WebDav, name: &str) -> Result<String, String> {
    let url = url::Url::parse(&cfg.folder).map_err(|_| "请先保存 WebDAV 目录")?;
    let local = matches!(url.host_str(), Some("127.0.0.1" | "localhost" | "[::1]"));
    if !(url.scheme() == "https" || url.scheme() == "http" && local)
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err("请填写 HTTPS 目录地址，账号与密码请单独填写".into());
    }
    Ok(format!("{}/{}", url.as_str().trim_end_matches('/'), name))
}

fn request(
    cfg: &WebDav,
    name: &str,
    headers: &str,
    body: Option<&[u8]>,
) -> Result<HttpResponse, String> {
    let url = endpoint(cfg, name)?;
    let mut headers = headers.to_owned();
    if !cfg.username.is_empty() {
        let basic = STANDARD.encode(format!("{}:{}", cfg.username, cfg.password));
        headers.push_str(&format!("\nAuthorization: Basic {basic}"));
    }
    let res = net::request_bytes(
        if body.is_some() { "PUT" } else { "GET" },
        &url,
        &headers,
        body.unwrap_or_default(),
        45,
        false,
    );
    if let Some(e) = res.error {
        return Err(e);
    }
    match res.status {
        Some(200..=299) => Ok(res),
        Some(412) => Err("远端文件已变化，请先拉取并确认合并结果".into()),
        Some(404) => Err("找不到远端文件，请确认目录存在。首次使用可以直接推送".into()),
        Some(s) => Err(format!("WebDAV HTTP {s}")),
        None => Err("未收到有效响应".into()),
    }
}

pub(super) fn upload_image(cfg: &WebDav, path: &str) -> Result<String, String> {
    let (bytes, format) = crate::image_import::read(path)?;
    let ext = format.extensions_str().first().ok_or("不支持的图片格式")?;
    let name = format!("{}.{}", uuid::Uuid::new_v4(), ext);
    request(
        cfg,
        &name,
        &format!("Content-Type: {}\nIf-None-Match: *", format.to_mime_type()),
        Some(&bytes),
    )?;
    endpoint(cfg, &name)
}

fn etag(headers: &str) -> Option<String> {
    headers.lines().rev().find_map(|line| {
        let (key, val) = line.split_once(':')?;
        let val = val.trim();
        (key.eq_ignore_ascii_case("etag")
            && val.starts_with('"')
            && val.ends_with('"')
            && !val.contains(['\r', '\n']))
        .then(|| val.to_owned())
    })
}

pub(super) fn merge(local: &mut Vec<Note>, remote: Vec<Note>) -> (usize, usize) {
    let mut added = 0;
    let mut conflicts = 0;
    for mut other in remote {
        if local.iter().any(|n| {
            n.title == other.title && n.body == other.body && n.quiet_xml == other.quiet_xml
        }) {
            continue;
        }
        if other.id.is_empty() || local.iter().any(|n| n.id == other.id) {
            // The editor may still hold a draft associated with the original local ID.
            if !other.id.is_empty() {
                conflicts += 1;
            }
            other.id = uuid::Uuid::new_v4().to_string();
        }
        local.push(other);
        added += 1;
    }
    (added, conflicts)
}

impl GxboardApp {
    pub(super) fn storage_panel(&self, notes: bool, cx: &mut Context<Self>) -> AnyElement {
        let current = &self.state.webdav.folder;
        let title = if current.is_empty() {
            "尚未保存 WebDAV 目录".to_string()
        } else {
            format!("已保存的目录 · {current}")
        };
        // 图床和文档同步共用存储信息。目录与认证字段都有常驻标签，填入长路径不会盖住保存按钮。
        use crate::ui::{form, workspace};
        workspace::panel()
            .flex_none()
            .gap(px(form::ROW_GAP))
            .p(px(if notes { 12. } else { 20. }))
            .text_size(px(13.))
            .text_color(fg_secondary())
            .child(workspace::heading("cloud", "WebDAV 存储"))
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_color(fg_muted())
                    .child(title),
            )
            .child(form::stacked(
                "远端目录",
                self.input_box(InputId::DavFolder, "https://host/dav/qingye_board/", cx),
            ))
            .child(
                div()
                    .flex()
                    .items_end()
                    .gap(px(form::ROW_GAP))
                    .child(
                        form::stacked("用户名", self.input_box(InputId::DavUser, "用户名", cx))
                            .flex_1()
                            .min_w_0(),
                    )
                    .child(
                        form::stacked(
                            "应用密码",
                            self.input_box(InputId::DavPassword, "应用密码", cx),
                        )
                        .flex_1()
                        .min_w_0(),
                    )
                    .child(
                        self.action("dav-save", "保存配置", false, cx, |app, cx| {
                            if app.features.notes.syncing {
                                return;
                            }
                            let f = &app.features.forms;
                            let mut cfg = WebDav {
                                folder: f.dav_folder.trim().to_string(),
                                username: f.dav_user.trim().to_string(),
                                password: f.dav_password.clone(),
                            };
                            if cfg.folder.is_empty() {
                                cfg = WebDav::default();
                                app.features.forms.dav_user.clear();
                                app.features.forms.dav_password.clear();
                            } else if let Err(e) = endpoint(&cfg, "") {
                                app.set_toast(e, cx);
                                return;
                            }
                            app.state.webdav = cfg;
                            app.features.notes.etag = None;
                            app.persist();
                            app.set_toast("已更新存储设置", cx)
                        })
                        .h(px(form::HEIGHT)),
                    ),
            )
            .when(notes, |s| {
                s.child(div().text_color(fg_muted()).line_height(px(20.)).child(
                    "仅同步已保存的笔记。拉取时保留冲突副本，删除只影响本机。远端以 JSON 保存。",
                ))
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap(px(8.))
                        .items_center()
                        .child(self.action("dav-pull", "拉取并合并", false, cx, |app, cx| {
                            app.sync_notes(false, cx)
                        }))
                        .child(self.action(
                            "dav-push",
                            "推送全部已保存笔记",
                            true,
                            cx,
                            |app, cx| app.sync_notes(true, cx),
                        ))
                        .when(self.features.notes.syncing, |s| {
                            s.child(gpui_component::spinner::Spinner::new())
                        }),
                )
            })
            .into_any_element()
    }

    pub(super) fn sync_notes(&mut self, push: bool, cx: &mut Context<Self>) {
        if self.features.notes.syncing {
            return;
        }
        let cfg = self.state.webdav.clone();
        let tag = self.features.notes.etag.clone();
        let local = self.state.notes.clone();
        if push && local.is_empty() {
            self.set_toast("请先保存笔记", cx);
            return;
        }
        self.features.notes.syncing = true;
        cx.notify();
        let job = cx.background_spawn(async move {
            let name = "gxboard-notes.json";
            if push {
                let lock = tag.map_or("If-None-Match: *".into(), |t| format!("If-Match: {t}"));
                let bytes = serde_json::to_vec(&local).map_err(|e| e.to_string())?;
                if bytes.len() > 4 * 1024 * 1024 {
                    return Err("笔记文件超过 4 MiB".to_owned());
                }
                let res = request(
                    &cfg,
                    name,
                    &format!("Content-Type: application/json\n{lock}"),
                    Some(&bytes),
                )?;
                Ok((etag(&res.headers), None))
            } else {
                let res = request(&cfg, name, "", None)?;
                let notes: Vec<Note> =
                    serde_json::from_str(&res.body).map_err(|e| format!("笔记格式错误：{e}"))?;
                Ok((etag(&res.headers), Some(notes)))
            }
        });
        cx.spawn(async move |this, cx| {
            let result = job.await;
            let _ = this.update(cx, |app, cx| {
                app.features.notes.syncing = false;
                let message = match result {
                    Ok((tag, remote)) => {
                        app.features.notes.etag = tag;
                        if let Some(notes) = remote {
                            let (added, conflicts) = merge(&mut app.state.notes, notes);
                            app.persist();
                            format!("合并 {added} 条，保留 {conflicts} 条冲突副本")
                        } else {
                            "笔记已上传".into()
                        }
                    }
                    Err(e) => e,
                };
                app.features.notes.sync_status = message.clone();
                app.set_toast(message, cx)
            });
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::{Note, WebDav, endpoint, etag, merge};
    #[test]
    fn image_links_and_webdav_use_the_original_bytes() {
        use crate::app::toolbox_ui::image_link;
        use base64::{Engine, engine::general_purpose::STANDARD};
        let temp = tempfile::tempdir().unwrap();
        let file = temp.path().join("服务图 1.png");
        image::RgbImage::new(2, 3).save(&file).unwrap();
        let raw = std::fs::read(&file).unwrap();
        let path = file.to_str().unwrap();
        let data = image_link(path, false).unwrap();
        assert_eq!(
            data,
            format!("data:image/png;base64,{}", STANDARD.encode(&raw))
        );
        assert_eq!(image_link(path, true).unwrap(), format!("![图片]({data})"));
        let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
        let cfg = WebDav {
            folder: format!("http://{}/files", server.server_addr()),
            ..Default::default()
        };
        let worker = std::thread::spawn(move || {
            let mut req = server
                .recv_timeout(std::time::Duration::from_secs(10))
                .unwrap()
                .unwrap();
            assert_eq!(req.method(), &tiny_http::Method::Put);
            assert!(req.url().starts_with("/files/") && req.url().ends_with(".png"));
            let mut body = vec![];
            req.as_reader().read_to_end(&mut body).unwrap();
            assert_eq!(raw, body);
            let name = req.url().to_owned();
            req.respond(tiny_http::Response::empty(201)).unwrap();
            name
        });
        let url = super::upload_image(&cfg, path).unwrap();
        assert!(url.ends_with(&worker.join().unwrap()));
    }
    #[test]
    fn old_notes_and_quiet_styles_merge_without_overwriting_each_other() {
        let old: Note = serde_json::from_str(r#"{"id":"note","title":"笔记","body":"A"}"#).unwrap();
        assert!(old.quiet_xml.is_none());
        let mut local = vec![old.clone()];
        let styled = Note {
            quiet_xml: Some("<u>A</u>".into()),
            ..old
        };
        assert_eq!(merge(&mut local, vec![styled.clone()]), (1, 1));
        assert_eq!(merge(&mut local, vec![styled]), (0, 0));
        let saved = serde_json::to_vec(&local).unwrap();
        assert_eq!(serde_json::from_slice::<Vec<Note>>(&saved).unwrap(), local);
    }

    #[test]
    fn note_conflicts_are_preserved() {
        let a = Note {
            id: "note".into(),
            body: "local".into(),
            ..Default::default()
        };
        let b = Note {
            id: "note".into(),
            body: "remote".into(),
            ..Default::default()
        };
        let mut notes = vec![a.clone()];
        assert_eq!(merge(&mut notes, vec![b.clone()]), (1, 1));
        assert_eq!(merge(&mut notes, vec![b]), (0, 0));
        assert_eq!(notes[0], a);
        assert_ne!(notes[0].id, notes[1].id);
        assert_eq!(etag("ETag: \"abc\"\r\n").as_deref(), Some("\"abc\""));
        assert!(
            endpoint(
                &WebDav {
                    folder: "http://example.com".into(),
                    ..Default::default()
                },
                "test"
            )
            .is_err()
        );
    }
}
