use std::collections::{HashSet, VecDeque};
use std::time::SystemTime;

use serde::{Deserialize, Serialize};

use crate::{Error, Result, Video, VideoBatch};

/// 默认不跳过任何视频。仅匹配标题，明确放行的短语优先。
#[derive(Default, Debug, Clone, Serialize, Deserialize)]
pub struct Rules {
    pub version: u64,
    pub block: Vec<String>,
    pub allow: Vec<String>,
}

impl Rules {
    fn matched(&self, video: &Video) -> Option<&str> {
        if self.block.is_empty() {
            return None;
        }
        let title = video.title.to_lowercase();
        let matches = |word: &String| {
            let word = word.trim();
            !word.is_empty() && title.contains(&word.to_lowercase())
        };
        if self.allow.iter().any(matches) {
            return None;
        }
        self.block
            .iter()
            .find(|word| matches(word))
            .map(|word| word.trim())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BlockedVideo {
    pub uid: String,
    pub video: Video,
    pub matched: String,
    pub rule_version: u64,
    pub blocked_at: SystemTime,
    pub restored: bool,
}

#[derive(Clone)]
struct Entry {
    video: Video,
    allow_once: bool,
}

/// 一个账号的一轮待看队列和拦截记录。调用方决定是否保存记录。
#[derive(Clone)]
pub struct WatchQueue {
    uid: String,
    seen: HashSet<String>,
    pending: VecDeque<Entry>,
    blocked: Vec<BlockedVideo>,
}

impl WatchQueue {
    pub fn new(uid: &str) -> Self {
        Self {
            uid: uid.to_owned(),
            seen: HashSet::new(),
            pending: VecDeque::new(),
            blocked: Vec::new(),
        }
    }

    pub fn append(&mut self, batch: VideoBatch) -> Result<()> {
        if batch.uid != self.uid {
            return Err(Error::AccountMismatch);
        }
        for video in batch.videos {
            if self.seen.insert(video.id.clone()) {
                self.pending.push_back(Entry {
                    video,
                    allow_once: false,
                });
            }
        }
        Ok(())
    }

    pub fn remaining(&self) -> usize {
        self.pending.len()
    }

    pub(crate) fn has_seen(&self, id: &str) -> bool {
        self.seen.contains(id)
    }

    /// 预览和结果列表共用放行条件，不暴露被过滤的视频标题。
    pub fn visible<'a>(&'a self, rules: &'a Rules) -> impl Iterator<Item = &'a Video> {
        self.pending
            .iter()
            .filter(|entry| entry.allow_once || rules.matched(&entry.video).is_none())
            .map(|entry| &entry.video)
    }

    pub fn preview(&self, rules: &Rules) -> Option<&Video> {
        self.pending
            .iter()
            .find(|entry| entry.allow_once || rules.matched(&entry.video).is_none())
            .map(|entry| &entry.video)
    }

    /// 桌面端提交记录后接管历史。跨会话放回时仍需核对原始账号。
    pub fn drain_blocked(&mut self) -> Vec<BlockedVideo> {
        std::mem::take(&mut self.blocked)
    }

    pub fn restore_saved(&mut self, record: &BlockedVideo) -> Result<bool> {
        if self.uid != record.uid {
            return Err(Error::AccountMismatch);
        }
        if record.restored {
            return Ok(false);
        }
        self.seen.insert(record.video.id.clone());
        self.pending.retain(|e| e.video.id != record.video.id);
        self.pending.push_front(Entry {
            video: record.video.clone(),
            allow_once: true,
        });
        Ok(true)
    }

    pub fn take_next(&mut self, rules: &Rules) -> Option<Video> {
        while let Some(entry) = self.pending.pop_front() {
            if !entry.allow_once
                && let Some(matched) = rules.matched(&entry.video)
            {
                self.blocked.push(BlockedVideo {
                    uid: self.uid.clone(),
                    video: entry.video,
                    matched: matched.to_owned(),
                    rule_version: rules.version,
                    blocked_at: SystemTime::now(),
                    restored: false,
                });
            } else {
                return Some(entry.video);
            }
        }
        None
    }

    pub fn blocked(&self) -> &[BlockedVideo] {
        &self.blocked
    }

    /// 将误拦的视频放回队首，仅放行一次，保留原命中记录。
    pub fn restore(&mut self, video_id: &str) -> bool {
        let Some(record) = self
            .blocked
            .iter_mut()
            .find(|r| r.video.id == video_id && !r.restored)
        else {
            return false;
        };
        record.restored = true;
        self.pending.push_front(Entry {
            video: record.video.clone(),
            allow_once: true,
        });
        true
    }
}
