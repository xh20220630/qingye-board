use super::Listener;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Category {
    Frontend,
    Backend,
    Other,
    Hidden,
}

impl Category {
    pub fn label(self) -> &'static str {
        match self {
            Self::Frontend => "前端",
            Self::Backend => "后端",
            Self::Other => "其他项目",
            Self::Hidden => "其他端口",
        }
    }

    pub fn icon(self) -> &'static str {
        match self {
            Self::Frontend => "globe",
            Self::Backend => "server",
            Self::Other => "box",
            Self::Hidden => "radio",
        }
    }

    pub(super) fn merge(self, other: Self) -> Self {
        match (self, other) {
            (Self::Hidden, kind) | (kind, Self::Hidden) => kind,
            (a, b) if a == b => a,
            _ => Self::Other,
        }
    }
}

// 只保留识别结果。原始参数可能含凭据，不进入快照、搜索或持久化配置。
#[derive(Default, Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub(super) enum Hint {
    #[default]
    None,
    Web,
    Vite,
    Next,
    Nuxt,
    Vue,
    Angular,
    Api,
    Rust,
    Background,
}

fn is_node(name: &str) -> bool {
    matches!(name, "node" | "nodejs" | "bun" | "deno")
}

fn is_python(name: &str) -> bool {
    name.strip_prefix("python")
        .is_some_and(|v| v == "w" || v.chars().all(|c| c.is_ascii_digit() || c == '.'))
        || matches!(
            name,
            "uvicorn" | "gunicorn" | "hypercorn" | "flask" | "django-admin"
        )
}

const WEB_TOOLS: &[(&str, Hint)] = &[
    ("vite", Hint::Vite),
    ("vite.js", Hint::Vite),
    ("vitepress", Hint::Vite),
    ("next", Hint::Next),
    ("next-server", Hint::Next),
    ("nuxt", Hint::Nuxt),
    ("nuxi", Hint::Nuxt),
    ("vue-cli-service", Hint::Vue),
    ("ng", Hint::Angular),
    ("webpack", Hint::Web),
    ("webpack-dev-server", Hint::Web),
    ("react-scripts", Hint::Web),
    ("astro", Hint::Web),
    ("parcel", Hint::Web),
    ("umi", Hint::Web),
    ("rspack", Hint::Web),
    ("rsbuild", Hint::Web),
    ("remix", Hint::Web),
    ("svelte-kit", Hint::Web),
];
const API_TOOLS: &[&str] = &["nest", "nestjs", "express", "fastify", "koa", "nodemon"];
const DEV_SCRIPTS: &[&str] = &["npm run", "pnpm dev", "yarn dev"];
const BACKGROUND: &[&str] = &[
    "/.vscode/",
    "/.vscode-server/",
    "/resources/app/",
    "/jetbrains/",
    "language-server",
    "languageserver",
    "extensionhost",
    "debugpy/adapter",
    "gradledaemon",
    "com.intellij.idea.main",
];

// 两端使用同一份规则，远端只需返回命中的枚举值。
pub(super) fn remote_rules() -> serde_json::Value {
    serde_json::json!({
        "web": WEB_TOOLS, "api": API_TOOLS, "dev": DEV_SCRIPTS, "background": BACKGROUND
    })
}

fn dev_tool(name: &str) -> bool {
    WEB_TOOLS.iter().any(|(tool, _)| *tool == name)
}

fn node_hint(command: &str) -> Hint {
    let words: Vec<_> = command
        .split(|c: char| c.is_whitespace() || matches!(c, '/' | '\\' | '"' | '\'' | '(' | ')'))
        .collect();
    if let Some((_, hint)) = WEB_TOOLS.iter().find(|(tool, _)| words.contains(tool)) {
        *hint
    } else if words.iter().any(|w| {
        API_TOOLS.contains(w) || matches!(w.split('.').next(), Some("server" | "api" | "backend"))
    }) {
        Hint::Api
    } else if DEV_SCRIPTS.iter().any(|s| command.contains(s)) {
        Hint::Web
    } else {
        Hint::None
    }
}

pub(super) fn process_hint(name: &str, path: &str, command: impl FnOnce() -> String) -> Hint {
    let path = path.to_ascii_lowercase().replace('\\', "/");
    if path.contains("/target/debug/") || path.contains("/target/release/") {
        return Hint::Rust;
    }
    let name = name.to_ascii_lowercase();
    let name = name.strip_suffix(".exe").unwrap_or(&name);
    if !is_node(name) && !is_python(name) && !matches!(name, "java" | "javaw" | "dotnet") {
        return Hint::None;
    }
    if background(&path) {
        return Hint::Background;
    }
    let cmd = command().to_ascii_lowercase().replace('\\', "/");
    if background(&cmd) {
        return Hint::Background;
    }
    if is_node(name) {
        node_hint(&cmd)
    } else {
        Hint::None
    }
}

fn background(text: &str) -> bool {
    BACKGROUND.iter().any(|marker| text.contains(marker))
}

impl Listener {
    pub fn framework(&self) -> Option<&'static str> {
        match self.hint {
            Hint::Vite => Some("Vite"),
            Hint::Next => Some("Next.js"),
            Hint::Nuxt => Some("Nuxt"),
            Hint::Vue => Some("Vue CLI"),
            Hint::Angular => Some("Angular"),
            Hint::Rust => Some("Rust"),
            _ => None,
        }
    }

    pub(super) fn category(&self) -> Category {
        use Category::*;
        match self.hint {
            Hint::Background => return Hidden,
            Hint::Web | Hint::Vite | Hint::Next | Hint::Nuxt | Hint::Vue | Hint::Angular => {
                return Frontend;
            }
            Hint::Api | Hint::Rust => return Backend,
            Hint::None => {}
        }
        let name = self.name.to_ascii_lowercase();
        let name = name.strip_suffix(".exe").unwrap_or(&name);
        if dev_tool(name)
            || name.starts_with("next-server ")
            || matches!(name, "npm" | "pnpm" | "yarn")
        {
            Frontend
        } else if is_node(name) {
            match self.port {
                3000 | 4173 | 4200 | 5173..=5180 => Frontend,
                9229 | 9230 => Hidden,
                _ => Backend,
            }
        } else if is_python(name)
            || matches!(
                name,
                "java"
                    | "javaw"
                    | "rust"
                    | "cargo"
                    | "dotnet"
                    | "go"
                    | "ruby"
                    | "puma"
                    | "php"
                    | "php-fpm"
                    | "php-cgi"
            )
        {
            Backend
        } else if matches!(name, "nginx" | "httpd" | "apache2" | "caddy" | "traefik") {
            Other
        } else {
            Hidden
        }
    }
}

pub(super) fn startup(command: &str) -> Option<Category> {
    let cmd = command.to_ascii_lowercase();
    let name = cmd
        .split_whitespace()
        .next()?
        .rsplit(['/', '\\'])
        .next()?
        .trim_end_matches(".exe");
    if is_python(name)
        || matches!(
            name,
            "java" | "javaw" | "cargo" | "go" | "dotnet" | "uv" | "php" | "ruby" | "mvn" | "gradle"
        )
    {
        Some(Category::Backend)
    } else if is_node(name) || dev_tool(name) || matches!(name, "npm" | "pnpm" | "yarn" | "npx") {
        Some(match node_hint(&cmd) {
            Hint::Api => Category::Backend,
            Hint::None if is_node(name) => Category::Backend,
            _ => Category::Frontend,
        })
    } else {
        None
    }
}
