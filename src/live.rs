//! 平台适配器只输出房间状态与消息。界面不接触平台会话、用户资料或原始事件。
mod bridge;
mod douyin;
pub(crate) use douyin::{companion_status, sdk_status};
#[cfg(test)]
mod tests;

use serde::Deserialize;
use std::{collections::VecDeque, path::PathBuf, sync::Arc};
use tokio::sync::mpsc;

pub const LIMIT: usize = 1_000;
pub const BILI_ENDPOINT: &str = "http://127.0.0.1:18423/bilibili/session";
pub const BILI_EXAMPLE: &[u8] = include_bytes!("live/bilibili-backend.mjs");

pub enum Source {
    DouyinCompanion,
    DouyinSdk { session: PathBuf, room: String },
    BilibiliFile(PathBuf),
    BilibiliProject(PathBuf),
    BilibiliEndpoint(String),
    LocalSocket(String),
}

impl Source {
    async fn run(self, tx: &mpsc::Sender<Update>) -> Result<(), &'static str> {
        use serde_json::json;
        let config = match self {
            Self::DouyinCompanion => return douyin::run(None, tx).await,
            Self::DouyinSdk { session, room } => {
                return douyin::run(Some((session, room)), tx).await;
            }
            Self::BilibiliFile(path) => json!({ "session": path }),
            Self::BilibiliProject(path) => {
                const SCRIPT: &str = concat!(
                    include_str!("live/bilibili-backend.mjs"),
                    "\n",
                    include_str!("live/streams.mjs")
                );
                return bridge::run(SCRIPT, json!({ "projectFile":path }), tx).await;
            }
            Self::BilibiliEndpoint(endpoint) => {
                json!({ "endpoint": local_url(&endpoint, "http")? })
            }
            Self::LocalSocket(socket) => json!({ "socket": local_url(&socket, "ws")? }),
        };
        bridge::run(include_str!("live/streams.mjs"), config, tx).await
    }

    pub fn subscribe(self) -> mpsc::Receiver<Update> {
        let (tx, rx) = mpsc::channel(256);
        // 关闭接收端即取消订阅。每次连接都使用独立队列，旧进程无法写入新房间。
        std::thread::spawn(move || {
            let result = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .map_err(|_| "无法启动直播间，请重试")
                .and_then(|runtime| runtime.block_on(self.run(&tx)));
            if let Err(error) = result {
                let _ = tx.blocking_send(Update::Error {
                    reason: error.into(),
                });
            }
        });
        rx
    }
}

fn local_url(input: &str, scheme: &str) -> Result<String, &'static str> {
    let error = if scheme == "http" {
        "请输入本机授权地址，如 http://127.0.0.1:18423/bilibili/session"
    } else {
        "请输入本机 WebSocket 地址，如 ws://127.0.0.1:9000/live"
    };
    let url = url::Url::parse(input.trim()).map_err(|_| error)?;
    if url.scheme() != scheme || !matches!(url.host_str(), Some("127.0.0.1" | "[::1]")) {
        return Err(error);
    }
    if !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err("本机地址不能包含账号、密码、查询参数或片段");
    }
    Ok(url.to_string())
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Room {
    pub id: String,
    #[serde(default)]
    pub title: String,
    pub online: Option<u64>,
    pub likes: Option<u64>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    #[default]
    Idle,
    Starting,
    WaitingLive,
    WaitingWindow,
    WaitingRoom,
    Reading,
    Subscribed,
    Reconnecting,
    Stopped,
    Failed,
}

#[derive(Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Category {
    Chat,
    Gift,
    Like,
    Member,
    Social,
}

#[derive(Debug, Deserialize)]
pub struct Message {
    pub room: String,
    pub id: String,
    pub category: Category,
    pub author: String,
    pub text: String,
    #[serde(deserialize_with = "received_at")]
    pub time: chrono::DateTime<chrono::Local>,
    pub history: bool,
    pub incomplete: bool,
    pub synthetic: bool,
}

fn received_at<'de, D: serde::Deserializer<'de>>(
    input: D,
) -> Result<chrono::DateTime<chrono::Local>, D::Error> {
    chrono::DateTime::parse_from_rfc3339(&String::deserialize(input)?)
        .map(|time| time.with_timezone(&chrono::Local))
        .map_err(serde::de::Error::custom)
}

#[derive(Debug, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Update {
    State {
        status: Status,
        room: Option<Room>,
        gaps: u64,
    },
    Message(Message),
    Error {
        reason: String,
    },
}

#[derive(Default)]
pub struct Feed {
    pub status: Status,
    pub error: Option<String>,
    pub room: Option<Room>,
    pub gaps: u64,
    pub received: u64,
    messages: VecDeque<Arc<Message>>,
    paused: Option<(VecDeque<Arc<Message>>, u64)>,
}

impl Feed {
    pub fn apply(&mut self, update: Update) {
        match update {
            Update::State { status, room, gaps } => {
                if self.room.as_ref().map(|r| &r.id) != room.as_ref().map(|r| &r.id) {
                    self.clear();
                    self.received = 0;
                }
                self.room = room;
                self.status = status;
                self.gaps = gaps;
            }
            Update::Message(message) => {
                if self
                    .room
                    .as_ref()
                    .is_none_or(|room| room.id != message.room)
                    || self.messages.iter().any(|m| m.id == message.id)
                {
                    return;
                }
                if !message.history {
                    self.received += 1;
                }
                if self.messages.len() == LIMIT {
                    self.messages.pop_back();
                }
                self.messages.push_front(Arc::new(message));
            }
            Update::Error { reason } => {
                self.stop();
                self.status = Status::Failed;
                self.error = Some(reason);
            }
        }
    }

    pub fn messages(&self) -> &VecDeque<Arc<Message>> {
        self.paused
            .as_ref()
            .map_or(&self.messages, |(rows, _)| rows)
    }

    pub fn pending(&self) -> Option<u64> {
        self.paused.as_ref().map(|(_, n)| self.received - n)
    }

    pub fn toggle_pause(&mut self) {
        if self.paused.take().is_none() {
            self.paused = Some((self.messages.clone(), self.received));
        }
    }

    pub fn clear(&mut self) {
        self.paused = None;
        self.messages.clear();
    }

    pub fn stop(&mut self) {
        self.paused = None;
        self.status = Status::Stopped;
        if let Some(room) = self.room.as_mut() {
            room.online = None;
            room.likes = None;
        }
    }
}
