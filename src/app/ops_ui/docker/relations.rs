use super::*;

const LINKS: &str = r#"docker ps -a --no-trunc --format '{{json .Names}} {{json .Image}} {{json (.Label "com.docker.compose.project")}} {{json .Mounts}} {{json .Networks}}'"#;

fn related(resource: Resource, name: &str, tag: &str, raw: &str) -> String {
    if resource == Resource::Disk && name == "构建缓存" {
        return "构建缓存属于构建器，不能从容器列表确定归属。".into();
    }
    let mut lines = vec![];
    for line in raw.lines().filter(|l| !l.trim().is_empty()) {
        let Ok(fields) = serde_json::Deserializer::from_str(line)
            .into_iter::<String>()
            .collect::<Result<Vec<_>, _>>()
        else {
            return "无法解析关联信息，请检查 Docker CLI 版本。".into();
        };
        let [container, image, project, volumes, networks] = fields.as_slice() else {
            return "关联信息不完整".into();
        };
        let includes = |s: &str| s.split(',').any(|v| v.trim() == name);
        let show = match resource {
            Resource::Compose => project == name,
            Resource::Volumes => includes(volumes),
            Resource::Images => {
                image == &format!("{name}:{tag}") || tag == "latest" && image == name
            }
            Resource::Networks => includes(networks),
            Resource::Disk => match name {
                "存储卷" => !volumes.is_empty(),
                "镜像" | "容器" => true,
                _ => false,
            },
            _ => false,
        };
        if show {
            let display = |v: &String| {
                if v.is_empty() {
                    "—".to_string()
                } else {
                    v.clone()
                }
            };
            lines.push(format!(
                "{container}  ·  {image}\n项目 {}   /   卷及挂载 {}   /   网络 {}",
                display(project),
                display(volumes),
                display(networks)
            ));
        }
    }
    if lines.is_empty() {
        "未发现名称匹配的容器。未挂载的卷或按 ID 启动的镜像可能无法关联。".into()
    } else {
        lines.join("\n\n")
    }
}

impl GxboardApp {
    pub(super) fn docker_links(&mut self, index: usize, cx: &mut Context<Self>) {
        let ops = &mut self.features.ops;
        let Some(profile) = self
            .state
            .ssh_profiles
            .iter()
            .find(|p| {
                Some(&p.id) == ops.selected_ssh.as_ref() && ops.detail.sessions.contains(&p.id)
            })
            .cloned()
        else {
            return;
        };
        let ui = &mut ops.detail.docker;
        let Some(item) = ui.rows.get(index) else {
            return;
        };
        let (resource, name, tag) = (ui.resource, item.name.clone(), item.middle.clone());
        let token = Uuid::new_v4();
        ui.relation = Some((
            token,
            format!("{name} · 关联详情"),
            "正在读取容器引用…".into(),
        ));
        cx.notify();
        let task = cx.background_spawn(async move {
            let result = crate::remote::exec(&profile, LINKS, 30);
            if result.error.is_some() || result.code != Some(0) {
                output(result)
            } else {
                related(resource, &name, &tag, &result.stdout)
            }
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |a, cx| {
                if let Some((current, _, text)) = &mut a.features.ops.detail.docker.relation
                    && *current == token
                {
                    *text = result;
                    cx.notify()
                }
            });
        })
        .detach()
    }
}
#[cfg(test)]
mod tests {
    use super::{Resource, related};
    #[test]
    fn links_match_whole_resource_names() {
        let rows = r#""web" "example:1" "shop" "www,data" "bridge"
"build" "example:2" "shop-dev" "data-dev" "dev""#;
        for (kind, name) in [
            (Resource::Compose, "shop"),
            (Resource::Volumes, "data"),
            (Resource::Images, "example"),
        ] {
            let text = related(kind, name, "1", rows);
            assert!(text.contains("web") && !text.contains("build"))
        }
    }
}
