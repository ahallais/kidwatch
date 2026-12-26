//! The chat history. The server keeps messages for a short time only, so every message it gives
//! is also written to a file of the app's data folder (one per account, one JSON message per
//! line) and the page is served from that file.

use std::collections::HashSet;
use std::io::Write;
use std::path::{Path, PathBuf};

use kidwatch_api::Message;

#[derive(Default)]
pub(crate) struct Store {
    /// The account the loaded history belongs to.
    qid: String,
    path: PathBuf,
    /// Oldest first.
    msgs: Vec<Message>,
    ids: HashSet<i64>,
}

impl Store {
    /// Loads the history of this account, unless it is the one already loaded.
    pub(crate) fn open(&mut self, dir: &Path, qid: &str) {
        if self.qid == qid && !self.path.as_os_str().is_empty() {
            return;
        }
        let safe: String = qid.chars().filter(|c| c.is_ascii_alphanumeric()).collect();
        *self = Store { qid: qid.to_string(), path: dir.join(format!("chat-{safe}.jsonl")), ..Default::default() };
        let text = std::fs::read_to_string(&self.path).unwrap_or_default();
        // A line cut short by a crash is skipped.
        for m in text.lines().filter_map(|l| serde_json::from_str::<Message>(l).ok()) {
            if let Some(id) = m.msg_id {
                if self.ids.insert(id) {
                    self.msgs.push(m);
                }
            }
        }
        self.msgs.sort_by_key(|m| m.msg_id);
    }

    /// The newest message we have: what to ask the server from.
    pub(crate) fn last(&self) -> i64 {
        self.msgs.last().and_then(|m| m.msg_id).unwrap_or(0)
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.msgs.is_empty()
    }

    /// Keeps the messages not yet known. Those without an id cannot be kept: they are handed back.
    pub(crate) fn add(&mut self, new: Vec<Message>) -> Vec<Message> {
        let mut loose = Vec::new();
        let mut lines = String::new();
        for m in new {
            match m.msg_id {
                None => loose.push(m),
                Some(id) => {
                    if self.ids.insert(id) {
                        if let Ok(l) = serde_json::to_string(&m) {
                            lines.push_str(&l);
                            lines.push('\n');
                        }
                        self.msgs.push(m);
                    }
                }
            }
        }
        if !lines.is_empty() {
            self.msgs.sort_by_key(|m| m.msg_id);
            let file = std::fs::OpenOptions::new().create(true).append(true).open(&self.path);
            if let Ok(mut f) = file {
                let _ = f.write_all(lines.as_bytes());
            }
        }
        loose
    }

    /// The messages newer than `after` (0 = the whole history).
    pub(crate) fn after(&self, after: i64) -> Vec<Message> {
        self.msgs.iter().filter(|m| m.msg_id.is_some_and(|id| id > after)).cloned().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn msg(id: i64, text: &str) -> Message {
        serde_json::from_value(serde_json::json!({ "msg_id": id, "text": text, "private_msg": 1, "sender_id": "42" })).unwrap()
    }

    #[test]
    fn keeps_messages_across_runs() {
        let dir = std::env::temp_dir().join(format!("kidwatch-chat-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut s = Store::default();
        s.open(&dir, "123");
        assert_eq!(s.last(), 0);
        s.add(vec![msg(20, "b"), msg(10, "a")]);
        s.add(vec![msg(20, "b again"), msg(30, "c")]);
        assert_eq!(s.last(), 30);
        assert_eq!(s.after(10).len(), 2);

        let mut again = Store::default();
        again.open(&dir, "123");
        let all = again.after(0);
        assert_eq!(all.iter().map(|m| m.msg_id.unwrap()).collect::<Vec<_>>(), [10, 20, 30]);
        assert_eq!(all[1].text.as_deref(), Some("b"));
        // What the model does not name is kept too.
        assert_eq!(all[0].extra["private_msg"], 1);

        // Another account has its own history.
        again.open(&dir, "456");
        assert!(again.is_empty());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
