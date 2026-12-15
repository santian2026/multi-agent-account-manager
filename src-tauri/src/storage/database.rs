use super::*;
use rusqlite::{params, Connection, TransactionBehavior};
use serde::de::DeserializeOwned;
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::sync::Mutex;

const SCHEMA: i64 = 1;
const TABLES: &[&str] = &[
  "state", "accounts", "groups", "group_members", "conversations", "topics", "proxy_pools",
  "proxy_nodes", "external_agents", "custom_providers", "prompt_templates", "notes",
];
const GROUP_WINDOW: usize = 120;
const DIRECT_WINDOW: usize = 80;

type DbResult<T> = Result<T, Box<dyn std::error::Error + Send + Sync>>;
type Key = (&'static str, String, String);
type Fingerprint = (usize, [u8; 32]);

#[derive(Clone, Copy)]
pub enum MessageWrites<'a> {
  All,
  Only(&'a str),
  Unchanged,
}

#[derive(Default)]
struct Index {
  rows: HashMap<Key, Fingerprint>,
  starts: HashMap<String, usize>,
}

struct Database {
  connection: Connection,
  index: Index,
}

pub struct AccountStorage {
  database: Option<Mutex<Database>>,
  legacy: Option<PathBuf>,
  error: Option<String>,
}

fn account_id(provider: &ProviderId, uuid: &str) -> String {
  format!("{}:{uuid}", provider.as_str())
}

fn chat_id(chat: &CueDirectChatRecord) -> String {
  account_id(chat.provider_id.as_ref().unwrap_or(&ProviderId::cue()), &chat.account_uuid)
}

fn direct_owner(id: &str, topic: Option<&str>) -> String {
  format!("direct:{id}:{}", topic.unwrap_or_default())
}

fn create_schema(connection: &Connection) -> DbResult<()> {
  for table in TABLES {
    connection.execute_batch(&format!(
      "CREATE TABLE {table} (
        owner TEXT NOT NULL, id TEXT NOT NULL, position INTEGER NOT NULL,
        payload TEXT NOT NULL, PRIMARY KEY(owner, id)
      ) WITHOUT ROWID;"
    ))?;
  }
  connection.execute_batch(
    "CREATE TABLE threads (
       owner TEXT PRIMARY KEY NOT NULL, first_live INTEGER NOT NULL
     );
     CREATE TABLE messages (
       owner TEXT NOT NULL REFERENCES threads(owner) ON DELETE CASCADE,
       id TEXT NOT NULL, position INTEGER NOT NULL, payload TEXT NOT NULL,
       PRIMARY KEY(owner, id)
     );
     CREATE INDEX message_order ON messages(owner, position);
     CREATE TABLE tasks (
       owner TEXT NOT NULL, id TEXT NOT NULL, payload TEXT NOT NULL,
       PRIMARY KEY(owner, id),
       FOREIGN KEY(owner, id) REFERENCES messages(owner, id) ON DELETE CASCADE
     ) WITHOUT ROWID;"
  )?;
  connection.pragma_update(None, "user_version", SCHEMA)?;
  Ok(())
}

fn cache_start(messages: &[GroupChatMessage], limit: usize) -> usize {
  let mut start = messages.len().saturating_sub(limit);
  if start == 0 {
    return 0;
  }
  for (position, message) in messages.iter().enumerate() {
    if matches!(message.status, GroupReplyStatus::Queued | GroupReplyStatus::Sending
      | GroupReplyStatus::Streaming | GroupReplyStatus::WaitingApproval)
      || message.task.as_ref().is_some_and(|task| task.submission_unconfirmed)
    {
      let parent = message.task.as_ref().and_then(|task| {
        messages[..position].iter().position(|item| item.id == task.user_msg_id)
      }).or_else(|| messages[..position].iter().rposition(|item| item.role == "user"));
      start = start.min(parent.unwrap_or(position));
    }
  }
  start
}

struct Writer<'a> {
  connection: &'a Connection,
  old: &'a Index,
  next: Index,
  messages: MessageWrites<'a>,
}

impl Writer<'_> {
  fn put(
    &mut self, table: &'static str, owner: &str, id: &str, position: usize, record: &impl Serialize,
  ) -> DbResult<()> {
    let payload = serde_json::to_string(record)?;
    let key = (table, owner.to_owned(), id.to_owned());
    let stamp = (position, Sha256::digest(payload.as_bytes()).into());
    if self.old.rows.get(&key) != Some(&stamp) {
      if table == "tasks" {
        self.connection.prepare_cached(
          "INSERT INTO tasks(owner,id,payload) VALUES(?1,?2,?3)
           ON CONFLICT(owner,id) DO UPDATE SET payload=excluded.payload"
        )?.execute(params![owner, id, payload])?;
      } else {
        self.connection.prepare_cached(&format!(
          "INSERT INTO {table}(owner,id,position,payload) VALUES(?1,?2,?3,?4)
           ON CONFLICT(owner,id) DO UPDATE SET position=excluded.position,payload=excluded.payload"
        ))?.execute(params![owner, id, position, payload])?;
      }
    }
    if self.next.rows.insert(key, stamp).is_some() {
      return Err(format!("{table} 中有重复记录，已取消保存").into());
    }
    Ok(())
  }

  fn collection<T: Serialize>(
    &mut self, table: &'static str, owner: &str, items: &[T], id: impl Fn(&T) -> String,
  ) -> DbResult<()> {
    for (position, item) in items.iter().enumerate() {
      self.put(table, owner, &id(item), position, item)?;
    }
    Ok(())
  }

  fn messages(&mut self, owner: String, messages: &[GroupChatMessage], limit: usize) -> DbResult<()> {
    if messages.is_empty() {
      return Ok(());
    }
    let base = self.old.starts.get(&owner).copied().unwrap_or_default();
    let start = base + cache_start(messages, limit);
    if self.next.starts.insert(owner.clone(), start).is_some() {
      return Err("会话标识重复，已取消保存".into());
    }
    if self.old.starts.get(&owner) != Some(&start) {
      self.connection.prepare_cached(
        "INSERT INTO threads(owner,first_live) VALUES(?1,?2)
         ON CONFLICT(owner) DO UPDATE SET first_live=excluded.first_live"
      )?.execute(params![owner, start])?;
    }
    for (offset, message) in messages.iter().enumerate() {
      let position = base + offset;
      let unchanged = match self.messages {
        MessageWrites::All => false,
        MessageWrites::Only(id) => message.id != id,
        MessageWrites::Unchanged => true,
      };
      if unchanged && position >= start {
        let key = ("messages", owner.clone(), message.id.clone());
        if let Some(stamp) = self.old.rows.get(&key).filter(|stamp| stamp.0 == position) {
          if self.next.rows.insert(key, *stamp).is_some() {
            return Err("消息标识重复，已取消保存".into());
          }
          let task_key = ("tasks", owner.clone(), message.id.clone());
          if let Some(task_stamp) = self.old.rows.get(&task_key) {
            self.next.rows.insert(task_key, *task_stamp);
          }
          continue;
        }
      }
      if let Some(task) = &message.task {
        let mut body = message.clone();
        body.task = None;
        self.put("messages", &owner, &message.id, position, &body)?;
        self.put("tasks", &owner, &message.id, position, task)?;
      } else {
        self.put("messages", &owner, &message.id, position, message)?;
      }
    }
    Ok(())
  }

  fn write(mut self, store: &AccountsStoreFile) -> DbResult<Index> {
    self.put("state", "", "settings", 0, &store.settings)?;
    self.put("state", "", "session", 1, &(store.version, &store.last_committed, &store.pending_cleanup))?;
    self.collection("accounts", "", &store.accounts, |account| account_id(&account.provider_id, &account.uuid))?;
    self.collection("external_agents", "", &store.external_agents, |agent| agent.id.clone())?;
    self.collection("custom_providers", "", &store.custom_providers, |provider| provider.id.clone())?;
    self.collection("prompt_templates", "", &store.prompt_templates, |template| template.id.clone())?;
    self.collection("notes", "", &store.notes, |note| note.id.clone())?;
    for (position, pool) in store.proxy_pools.iter().enumerate() {
      let mut head = pool.clone();
      head.subscription_nodes.clear();
      self.put("proxy_pools", "", &pool.id, position, &head)?;
      self.collection("proxy_nodes", &pool.id, &pool.subscription_nodes, |node| node.id.clone())?;
    }
    for (position, group) in store.group_chats.iter().enumerate() {
      let head = GroupChatRecord {
        id: group.id.clone(), name: group.name.clone(), created_at_ms: group.created_at_ms,
        shared_context: group.shared_context.clone(), shared_skills: group.shared_skills.clone(),
        member_roles: group.member_roles.clone(), workflow_mode: group.workflow_mode,
        max_relay_hops: group.max_relay_hops, commander: group.commander.clone(),
        thread_bindings: group.thread_bindings.clone(), cross_member_context: group.cross_member_context,
        members: Vec::new(), messages: Vec::new(),
      };
      self.put("groups", "", &group.id, position, &head)?;
      self.collection("group_members", &group.id, &group.members, |member| account_id(&member.provider_id, &member.uuid))?;
      self.messages(format!("group:{}", group.id), &group.messages, GROUP_WINDOW)?;
    }
    for (position, chat) in store.cue_direct_chats.iter().enumerate() {
      let id = chat_id(chat);
      let head = CueDirectChatRecord {
        provider_id: chat.provider_id.clone(), account_uuid: chat.account_uuid.clone(),
        thread_url: chat.thread_url.clone(), last_remote_event_id: chat.last_remote_event_id.clone(),
        active_topic_id: chat.active_topic_id.clone(), active_topic_title: chat.active_topic_title.clone(),
        archived_topics: Vec::new(), messages: Vec::new(),
      };
      self.put("conversations", "", &id, position, &head)?;
      self.messages(direct_owner(&id, chat.active_topic_id.as_deref()), &chat.messages, DIRECT_WINDOW)?;
      for (topic_position, topic) in chat.archived_topics.iter().enumerate() {
        let head = DirectChatTopic {
          id: topic.id.clone(), title: topic.title.clone(), thread_url: topic.thread_url.clone(),
          last_remote_event_id: topic.last_remote_event_id.clone(), updated_at_ms: topic.updated_at_ms,
          messages: Vec::new(),
        };
        self.put("topics", &id, &topic.id, topic_position, &head)?;
        self.messages(direct_owner(&id, Some(&topic.id)), &topic.messages, DIRECT_WINDOW)?;
      }
    }

    for owner in self.old.starts.keys() {
      if !self.next.starts.contains_key(owner) {
        self.connection.prepare_cached("DELETE FROM threads WHERE owner=?1")?.execute([owner])?;
      }
    }
    for key @ (table, owner, id) in self.old.rows.keys() {
      if !self.next.rows.contains_key(key) {
        self.connection.prepare_cached(&format!("DELETE FROM {table} WHERE owner=?1 AND id=?2"))?
          .execute(params![owner, id])?;
      }
    }
    self.next.rows.retain(|(table, owner, _), (position, _)| {
      !matches!(*table, "messages" | "tasks") || *position >= self.next.starts[owner]
    });
    Ok(self.next)
  }
}

struct Reader<'a> {
  connection: &'a Connection,
  index: Index,
  full: bool,
}

impl Reader<'_> {
  fn collection<T: DeserializeOwned>(&mut self, table: &'static str, owner: &str) -> DbResult<Vec<T>> {
    let mut statement = self.connection.prepare_cached(&format!(
      "SELECT id,position,payload FROM {table} WHERE owner=?1 ORDER BY position"
    ))?;
    let mut rows = statement.query([owner])?;
    let mut items = Vec::new();
    while let Some(row) = rows.next()? {
      let id = row.get(0)?;
      let position = row.get(1)?;
      let payload: String = row.get(2)?;
      self.index.rows.insert((table, owner.to_owned(), id), (position, Sha256::digest(payload.as_bytes()).into()));
      items.push(serde_json::from_str(&payload)?);
    }
    Ok(items)
  }

  fn messages(&mut self, owner: String) -> DbResult<Vec<GroupChatMessage>> {
    let Some(&start) = self.index.starts.get(&owner) else {
      return Ok(Vec::new());
    };
    let mut statement = self.connection.prepare_cached(
      "SELECT m.id,m.position,m.payload,t.payload FROM messages m
       LEFT JOIN tasks t ON m.owner=t.owner AND m.id=t.id
       WHERE m.owner=?1 AND m.position>=?2 ORDER BY m.position"
    )?;
    let first = if self.full { 0 } else { start };
    let mut rows = statement.query(params![&owner, first])?;
    let mut messages = Vec::new();
    while let Some(row) = rows.next()? {
      let id: String = row.get(0)?;
      let position: usize = row.get(1)?;
      let payload: String = row.get(2)?;
      let mut message: GroupChatMessage = serde_json::from_str(&payload)?;
      if message.id != id || position != first + messages.len() {
        return Err("消息标识或顺序不匹配".into());
      }
      if position >= start {
        self.index.rows.insert(("messages", owner.clone(), id.clone()), (position, Sha256::digest(payload.as_bytes()).into()));
      }
      if let Some(task) = row.get::<_, Option<String>>(3)? {
        message.task = Some(serde_json::from_str(&task)?);
        if position >= start {
          self.index.rows.insert(("tasks", owner.clone(), id), (position, Sha256::digest(task.as_bytes()).into()));
        }
      }
      messages.push(message);
    }
    if messages.is_empty() || first + messages.len() <= start {
      return Err("数据库缺少会话消息".into());
    }
    Ok(messages)
  }

  fn load(connection: &Connection, full: bool) -> DbResult<(AccountsStoreFile, Index)> {
    let mut reader = Reader { connection, full, index: Index::default() };
    let mut statement = connection.prepare("SELECT owner,first_live FROM threads")?;
    reader.index.starts = statement.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
      .collect::<rusqlite::Result<_>>()?;
    let mut state: Vec<Value> = reader.collection("state", "")?;
    if state.len() != 2 {
      return Err("数据库缺少应用配置".into());
    }
    let (version, last_committed, pending_cleanup) = serde_json::from_value(state.remove(1))?;
    if version != STORE_VERSION {
      return Err("不支持此账号数据版本".into());
    }
    let mut store = AccountsStoreFile {
      version, last_committed, pending_cleanup, settings: serde_json::from_value(state.remove(0))?,
      accounts: reader.collection("accounts", "")?,
      group_chats: reader.collection("groups", "")?,
      cue_direct_chats: reader.collection("conversations", "")?,
      external_agents: reader.collection("external_agents", "")?,
      proxy_pools: reader.collection("proxy_pools", "")?,
      custom_providers: reader.collection("custom_providers", "")?,
      prompt_templates: reader.collection("prompt_templates", "")?,
      notes: reader.collection("notes", "")?,
    };
    for pool in &mut store.proxy_pools {
      pool.subscription_nodes = reader.collection("proxy_nodes", &pool.id)?;
    }
    for group in &mut store.group_chats {
      group.members = reader.collection("group_members", &group.id)?;
      group.messages = reader.messages(format!("group:{}", group.id))?;
    }
    for chat in &mut store.cue_direct_chats {
      let id = chat_id(chat);
      chat.messages = reader.messages(direct_owner(&id, chat.active_topic_id.as_deref()))?;
      chat.archived_topics = reader.collection("topics", &id)?;
      for topic in &mut chat.archived_topics {
        topic.messages = reader.messages(direct_owner(&id, Some(&topic.id)))?;
      }
    }
    Ok((store, reader.index))
  }
}

fn conversations<'a>(
  groups: &'a mut [GroupChatRecord],
  chats: &'a mut [CueDirectChatRecord],
) -> impl Iterator<Item = (String, &'a mut Vec<GroupChatMessage>, usize)> {
  let groups = groups.iter_mut().map(|group| {
    (format!("group:{}", group.id), &mut group.messages, GROUP_WINDOW)
  });
  let direct = chats.iter_mut().flat_map(|chat| {
    let id = chat_id(chat);
    let active = direct_owner(&id, chat.active_topic_id.as_deref());
    std::iter::once((active, &mut chat.messages, DIRECT_WINDOW))
      .chain(chat.archived_topics.iter_mut().map(move |topic| {
        (direct_owner(&id, Some(&topic.id)), &mut topic.messages, DIRECT_WINDOW)
      }))
  });
  groups.chain(direct)
}

fn trim_cache(store: &mut AccountsStoreFile) {
  for (_, messages, limit) in conversations(&mut store.group_chats, &mut store.cue_direct_chats) {
    let start = cache_start(messages, limit);
    messages.drain(..start);
  }
}

fn prepare_topics(store: &mut AccountsStoreFile) {
  for chat in &mut store.cue_direct_chats {
    if chat.active_topic_id.is_none() && chat.messages.len() > DIRECT_WINDOW {
      chat.active_topic_id = Some(format!("topic-{}", Uuid::new_v4().simple()));
    }
  }
}

fn recover_interrupted(store: &mut AccountsStoreFile) -> bool {
  let mut changed = false;
  let groups = store.group_chats.iter_mut().flat_map(|group| &mut group.messages);
  let direct = store.cue_direct_chats.iter_mut().flat_map(|chat| {
    chat.messages.iter_mut().chain(chat.archived_topics.iter_mut().flat_map(|topic| &mut topic.messages))
  });
  for message in groups.chain(direct) {
    if matches!(message.status, GroupReplyStatus::Queued | GroupReplyStatus::Sending | GroupReplyStatus::Streaming) {
      changed = true;
      if let Some(task) = &mut message.task {
        task.submission_unconfirmed |= message.status == GroupReplyStatus::Streaming;
      }
      if message.task.is_some() || message.content.trim().is_empty() {
        message.status = GroupReplyStatus::Error;
        message.error.get_or_insert_with(|| "上次应用退出时未完成生成".to_string());
      } else {
        message.status = GroupReplyStatus::Done;
      }
    } else if message.status == GroupReplyStatus::WaitingApproval && message.pending_approval.is_none() {
      changed = true;
      message.status = GroupReplyStatus::Error;
      message.error.get_or_insert_with(|| "上次授权请求状态不完整".to_string());
    }
  }
  changed
}

impl Database {
  fn filter_history(&self, store: &mut AccountsStoreFile) -> DbResult<()> {
    let mut query = self.connection.prepare_cached(
      "SELECT EXISTS(SELECT 1 FROM messages WHERE owner=?1 AND id=?2 AND position<?3)"
    )?;
    for (owner, messages, _) in conversations(&mut store.group_chats, &mut store.cue_direct_chats) {
      let Some(&start) = self.index.starts.get(&owner).filter(|start| **start > 0) else {
        continue;
      };
      let mut duplicates = HashSet::new();
      for message in messages.iter() {
        if !self.index.rows.contains_key(&("messages", owner.clone(), message.id.clone()))
          && query.query_row(params![owner, &message.id, start], |row| row.get::<_, bool>(0))?
        {
          duplicates.insert(message.id.clone());
        }
      }
      if !duplicates.is_empty() {
        messages.retain(|message| !duplicates.contains(&message.id));
      }
    }
    Ok(())
  }

  fn open(directory: &Path) -> DbResult<(Self, AccountsStoreFile)> {
    fs::create_dir_all(directory)?;
    let path = directory.join("accounts.db");
    let legacy = directory.join("accounts.json");
    let backup = directory.join("accounts.json.bak");
    let mut connection = Connection::open(path)?;
    connection.busy_timeout(std::time::Duration::from_secs(5))?;
    connection.execute_batch("PRAGMA foreign_keys=ON; PRAGMA synchronous=FULL;")?;
    let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let version: i64 = transaction.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    let mut migrated = false;
    let (mut store, index) = match version {
      0 => {
        let nonempty: bool = transaction.query_row(
          "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table')", [], |row| row.get(0)
        )?;
        if nonempty || backup.try_exists()? {
          return Err("账号数据库未初始化且存在旧数据，已停止写入".into());
        }
        migrated = legacy.try_exists()?;
        let mut source = if migrated { read_legacy(&legacy)? } else { AccountsStoreFile::default() };
        prepare_topics(&mut source);
        create_schema(&transaction)?;
        let writer = Writer { connection: &transaction, old: &Index::default(), next: Index::default(), messages: MessageWrites::All };
        writer.write(&source)?;
        let (copy, index) = Reader::load(&transaction, true)?;
        if copy != source {
          return Err("账号数据导入校验失败".into());
        }
        let check: String = transaction.query_row("PRAGMA quick_check", [], |row| row.get(0))?;
        if check != "ok" {
          return Err("数据库完整性校验失败".into());
        }
        (copy, index)
      }
      SCHEMA => Reader::load(&transaction, false)?,
      _ => return Err("数据库版本不兼容，请使用更新版本的叠号".into()),
    };
    transaction.commit()?;
    connection.execute_batch("PRAGMA journal_mode=WAL;")?;
    if migrated {
      if let Err(error) = fs::rename(&legacy, &backup) {
        eprintln!("旧数据保留在原路径，备份重命名失败：{error}");
      }
      trim_cache(&mut store);
    }
    let mut database = Self { connection, index };
    if recover_interrupted(&mut store) {
      database.save(&mut store, MessageWrites::All)?;
    }
    Ok((database, store))
  }

  fn save(&mut self, store: &mut AccountsStoreFile, messages: MessageWrites<'_>) -> DbResult<()> {
    prepare_topics(store);
    if matches!(messages, MessageWrites::All) {
      self.filter_history(store)?;
    }
    let transaction = self.connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let writer = Writer { connection: &transaction, old: &self.index, next: Index::default(), messages };
    let next = writer.write(store)?;
    transaction.commit()?;
    self.index = next;
    trim_cache(store);
    Ok(())
  }
}

impl AccountStorage {
  pub(super) fn open(legacy: &Path) -> (Self, AccountsStoreFile, Option<String>) {
    let directory = legacy.parent().unwrap_or_else(|| Path::new("."));
    // Portable migration was needed but failed and left a marker: do
    // not let Database::open create a fresh empty accounts.db here,
    // because that sentinel would seal the legacy data out and the
    // migration would never retry. Surface the failure, stop writes,
    // and keep the retry opportunity for the next launch. If sentinel
    // data has since appeared (migration succeeded or the user copied
    // data in manually), the marker is stale and ignored.
    if !has_account_store_data(directory)
      && !matches!(
        directory.join(PORTABLE_MIGRATION_FAILED_MARKER).try_exists(),
        Ok(false)
      )
    {
      let detail = fs::read_to_string(directory.join(PORTABLE_MIGRATION_FAILED_MARKER))
        .map(|text| text.trim().chars().take(500).collect::<String>())
        .unwrap_or_default();
      let notice = if detail.is_empty() {
        "旧数据迁移未完成，已停止写入且未创建空库；旧数据仍在原位置，修复后重启将自动重试迁移"
          .to_string()
      } else {
        format!(
          "旧数据迁移未完成，已停止写入且未创建空库；旧数据仍在原位置，修复后重启将自动重试迁移。{detail}"
        )
      };
      return (
        Self { database: None, legacy: None, error: Some(notice.clone()) },
        AccountsStoreFile::default(),
        Some(notice),
      );
    }
    match Database::open(directory) {
      Ok((database, store)) => (
        Self { database: Some(Mutex::new(database)), legacy: None, error: None }, store, None
      ),
      Err(error) => {
        let database = directory.join("accounts.db");
        let uninitialized = match database.try_exists() {
          Ok(false) => true,
          Ok(true) => Connection::open_with_flags(&database, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
            .and_then(|connection| connection.query_row(
              "SELECT (SELECT user_version FROM pragma_user_version)=0 AND NOT EXISTS(SELECT 1 FROM sqlite_master)",
              [], |row| row.get::<_, bool>(0)
            )).unwrap_or(false),
          Err(_) => false,
        };
        if uninitialized && matches!(directory.join("accounts.json.bak").try_exists(), Ok(false)) {
          if let Ok(mut store) = read_legacy(legacy) {
            recover_interrupted(&mut store);
            return (
              Self { database: None, legacy: Some(legacy.to_path_buf()), error: None }, store,
              Some(format!("数据迁移未完成，暂用原存储，下次启动自动重试：{error}")),
            );
          }
        }
        let notice = format!("无法加载本地账号数据，已停止写入并保留原文件：{error}");
        (
          Self { database: None, legacy: None, error: Some(notice.clone()) },
          AccountsStoreFile::default(), Some(notice),
        )
      }
    }
  }

  pub fn error(&self) -> Option<&str> {
    self.error.as_deref()
  }

  pub fn history_starts(&self) -> HashMap<String, usize> {
    let Some(database) = self.database.as_ref().and_then(|database| database.lock().ok()) else {
      return HashMap::new();
    };
    database.index.starts.iter().filter(|(_, start)| **start > 0)
      .map(|(key, start)| (key.clone(), *start)).collect()
  }

  pub fn include_history(
    &self, groups: &mut [GroupChatRecord], chats: &mut [CueDirectChatRecord],
  ) -> Result<(), String> {
    let Some(database) = &self.database else {
      return Ok(());
    };
    let database = database.lock().map_err(|_| "数据库状态异常")?;
    for (owner, messages, _) in conversations(groups, chats) {
      let start = database.index.starts.get(&owner).copied().unwrap_or_default();
      if start == 0 {
        continue;
      }
      let mut history = Self::read_history(&database.connection, &owner, start, start)?;
      history.append(messages);
      *messages = history;
    }
    Ok(())
  }

  pub fn find_sync_blob_sha256(&self, safe_name: &str) -> Option<String> {
    let database = self.database.as_ref()?.lock().ok()?;
    let mut statement = database
      .connection
      .prepare_cached("SELECT payload FROM messages WHERE instr(payload, ?1) > 0")
      .ok()?;
    let mut rows = statement.query([safe_name]).ok()?;
    while let Ok(Some(row)) = rows.next() {
      let Ok(payload) = row.get::<_, String>(0) else {
        continue;
      };
      let Ok(message) = serde_json::from_str::<GroupChatMessage>(&payload) else {
        continue;
      };
      if let Some(sha) = message.media.into_iter().find_map(|m| {
        if m.local_path.as_deref().map(str::trim) == Some(safe_name) {
          m.sync_blob_sha256
        } else {
          None
        }
      }) {
        return Some(sha);
      }
    }
    None
  }

  pub fn history(directory: &Path, owner: &str, before: usize) -> Result<Vec<GroupChatMessage>, String> {
    let mut connection = Connection::open_with_flags(
      directory.join("accounts.db"), rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY
    ).map_err(|error| error.to_string())?;
    connection
      .busy_timeout(std::time::Duration::from_secs(5))
      .map_err(|error| error.to_string())?;
    let transaction = connection.transaction().map_err(|error| error.to_string())?;
    let start: usize = transaction.query_row(
      "SELECT COALESCE((SELECT first_live FROM threads WHERE owner=?1), 0)", [owner], |row| row.get(0)
    ).map_err(|error| error.to_string())?;
    if before == 0 || before > start {
      return Err("当前会话已变更，请重新加载".into());
    }
    Self::read_history(&transaction, owner, before, 40)
  }

  fn read_history(
    connection: &Connection, owner: &str, before: usize, limit: usize,
  ) -> Result<Vec<GroupChatMessage>, String> {
    let mut statement = connection.prepare_cached(
      "SELECT m.payload,t.payload FROM messages m
       LEFT JOIN tasks t ON m.owner=t.owner AND m.id=t.id
       WHERE m.owner=?1 AND m.position<?2 ORDER BY m.position DESC LIMIT ?3"
    ).map_err(|error| error.to_string())?;
    let rows = statement.query_map(params![owner, before, limit], |row| {
      Ok((row.get::<_, String>(0)?, row.get::<_, Option<String>>(1)?))
    })
      .map_err(|error| error.to_string())?;
    let mut messages = Vec::new();
    for row in rows {
      let (payload, task) = row.map_err(|error| error.to_string())?;
      let mut message: GroupChatMessage = serde_json::from_str(&payload).map_err(|error| error.to_string())?;
      message.task = task.as_deref().map(serde_json::from_str).transpose().map_err(|error| error.to_string())?;
      messages.push(message);
    }
    if messages.len() != limit.min(before) {
      return Err("历史消息读取不完整".to_string());
    }
    messages.reverse();
    Ok(messages)
  }

  pub fn save(&mut self, store: &mut AccountsStoreFile, messages: MessageWrites<'_>) -> Result<(), String> {
    if let Some(database) = &mut self.database {
      return database.get_mut().map_err(|_| "数据库状态异常".to_string())?
        .save(store, messages).map_err(|error| format!("保存本地数据失败：{error}"));
    }
    if let Some(legacy) = &self.legacy {
      return save_store_atomic(legacy, store);
    }
    Err(self.error.clone().unwrap_or_else(|| "本地存储不可用".to_string()))
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  struct TempDir(PathBuf);

  impl TempDir {
    fn new(prefix: &str) -> Self {
      let path = std::env::temp_dir().join(format!("diehao-db-{prefix}-{}", Uuid::new_v4().simple()));
      fs::create_dir_all(&path).unwrap();
      Self(path)
    }
  }

  impl Drop for TempDir {
    fn drop(&mut self) {
      let _ = fs::remove_dir_all(&self.0);
    }
  }

  fn make_msg(id: &str, role: &str, content: &str, status: GroupReplyStatus) -> GroupChatMessage {
    GroupChatMessage {
      id: id.to_string(),
      role: role.to_string(),
      sender: None,
      sender_name: if role == "user" { "我".to_string() } else { "AI".to_string() },
      content: content.to_string(),
      created_at_ms: 1_700_000_000_000,
      status,
      targets: Vec::new(),
      error: None,
      stage_label: None,
      hop_depth: 0,
      auto_routed_channel: None,
      media: Vec::new(),
      pending_approval: None,
      remote_id: None,
      note_actions: Vec::new(),
      reply_to_id: None,
      task: None,
    }
  }

  fn make_group(id: &str, messages: Vec<GroupChatMessage>) -> GroupChatRecord {
    GroupChatRecord {
      id: id.to_string(),
      name: "Test Group".to_string(),
      members: Vec::new(),
      created_at_ms: 1_700_000_000_000,
      messages,
      shared_context: String::new(),
      shared_skills: Vec::new(),
      member_roles: Vec::new(),
      workflow_mode: GroupWorkflowMode::Parallel,
      max_relay_hops: 2,
      commander: None,
      thread_bindings: Vec::new(),
      cross_member_context: true,
    }
  }

  #[test]
  fn legacy_json_migrates_to_sqlite_and_creates_backup() {
    let dir = TempDir::new("migrate");
    let legacy = dir.0.join("accounts.json");
    let mut initial = AccountsStoreFile::default();
    initial.group_chats.push(make_group(
      "g1",
      vec![
        make_msg("m1", "user", "hello", GroupReplyStatus::Done),
        make_msg("m2", "assistant", "world", GroupReplyStatus::Done),
      ],
    ));
    save_store_atomic(&legacy, &initial).unwrap();

    let (storage, store, notice) = AccountStorage::open(&legacy);
    assert!(notice.is_none());
    assert!(storage.error().is_none());
    assert!(dir.0.join("accounts.db").exists());
    assert!(dir.0.join("accounts.json.bak").exists());
    assert!(!legacy.exists());
    assert_eq!(store.group_chats.len(), 1);
    assert_eq!(store.group_chats[0].messages.len(), 2);

    drop(storage);
    let (reopened, restored, notice2) = AccountStorage::open(&legacy);
    assert!(notice2.is_none());
    assert!(reopened.error().is_none());
    assert_eq!(restored, store);
  }

  #[test]
  fn sliding_window_history_pagination_and_include_history() {
    let dir = TempDir::new("window");
    let legacy = dir.0.join("accounts.json");
    let (mut storage, mut store, notice) = AccountStorage::open(&legacy);
    assert!(notice.is_none());

    let msgs: Vec<GroupChatMessage> = (0..135)
      .map(|i| make_msg(&format!("m{i}"), "user", &format!("msg-{i}"), GroupReplyStatus::Done))
      .collect();
    store.group_chats.push(make_group("g1", msgs));
    storage.save(&mut store, MessageWrites::All).unwrap();

    assert_eq!(store.group_chats[0].messages.len(), GROUP_WINDOW);
    assert_eq!(store.group_chats[0].messages[0].id, "m15");
    assert_eq!(storage.history_starts().get("group:g1").copied(), Some(15));

    let page = AccountStorage::history(&dir.0, "group:g1", 15).unwrap();
    assert_eq!(page.len(), 15);
    assert_eq!(page[0].id, "m0");
    assert_eq!(page[14].id, "m14");

    let mut groups_copy = store.group_chats.clone();
    let mut chats_copy = store.cue_direct_chats.clone();
    storage.include_history(&mut groups_copy, &mut chats_copy).unwrap();
    assert_eq!(groups_copy[0].messages.len(), 135);
    assert_eq!(groups_copy[0].messages[0].id, "m0");
    assert_eq!(groups_copy[0].messages[134].id, "m134");
  }

  #[test]
  fn filter_history_deduplicates_already_archived_messages_on_sync() {
    let dir = TempDir::new("dedup");
    let legacy = dir.0.join("accounts.json");
    let (mut storage, mut store, _) = AccountStorage::open(&legacy);

    let msgs: Vec<GroupChatMessage> = (0..130)
      .map(|i| make_msg(&format!("m{i}"), "user", &format!("msg-{i}"), GroupReplyStatus::Done))
      .collect();
    store.group_chats.push(make_group("g1", msgs));
    storage.save(&mut store, MessageWrites::All).unwrap();
    assert_eq!(storage.history_starts().get("group:g1").copied(), Some(10));

    store.group_chats[0]
      .messages
      .insert(0, make_msg("m2", "user", "msg-2", GroupReplyStatus::Done));
    store.group_chats[0]
      .messages
      .push(make_msg("m130", "user", "msg-130", GroupReplyStatus::Done));
    storage.save(&mut store, MessageWrites::All).unwrap();

    assert_eq!(storage.history_starts().get("group:g1").copied(), Some(11));
    assert_eq!(store.group_chats[0].messages.len(), GROUP_WINDOW);
    assert_eq!(store.group_chats[0].messages.last().unwrap().id, "m130");
  }

  #[test]
  fn interrupted_streaming_task_recovers_and_pins_cache_window() {
    let dir = TempDir::new("recover");
    let legacy = dir.0.join("accounts.json");
    let (mut storage, mut store, _) = AccountStorage::open(&legacy);

    let mut msgs: Vec<GroupChatMessage> = (0..130)
      .map(|i| make_msg(&format!("m{i}"), "user", &format!("msg-{i}"), GroupReplyStatus::Done))
      .collect();
    let mut streaming = make_msg("m6", "assistant", "partial", GroupReplyStatus::Streaming);
    streaming.task = Some(Box::new(GroupReplyTask::new("m5", "prompt", GroupTaskKind::CommanderPlan)));
    msgs[6] = streaming;

    store.group_chats.push(make_group("g1", msgs));
    storage.save(&mut store, MessageWrites::All).unwrap();
    drop(storage);

    let (reopened, restored, notice) = AccountStorage::open(&legacy);
    assert!(notice.is_none());
    assert_eq!(reopened.history_starts().get("group:g1").copied(), Some(5));
    let recovered = restored.group_chats[0]
      .messages
      .iter()
      .find(|m| m.id == "m6")
      .expect("streaming task should remain in live window");
    assert_eq!(recovered.status, GroupReplyStatus::Error);
    assert!(recovered.task.as_ref().unwrap().submission_unconfirmed);
  }

  #[test]
  fn find_sync_blob_sha256_locates_media_in_cold_history() {
    let dir = TempDir::new("cold-media");
    let legacy = dir.0.join("accounts.json");
    let (mut storage, mut store, _) = AccountStorage::open(&legacy);

    let mut msgs: Vec<GroupChatMessage> = (0..130)
      .map(|i| make_msg(&format!("m{i}"), "user", &format!("msg-{i}"), GroupReplyStatus::Done))
      .collect();
    msgs[0].media.push(GroupMediaAttachment {
      kind: "image".to_string(),
      url: "https://example.invalid/a.png".to_string(),
      mime_type: Some("image/png".to_string()),
      name: Some("a.png".to_string()),
      local_path: Some("cold_shot_1.png".to_string()),
      text_preview: None,
      size_bytes: Some(1024),
      sync_blob_sha256: Some("deadbeef1234".to_string()),
    });
    store.group_chats.push(make_group("g1", msgs));
    storage.save(&mut store, MessageWrites::All).unwrap();

    assert!(store.group_chats[0].messages.iter().all(|m| m.id != "m0"));
    assert_eq!(
      storage.find_sync_blob_sha256("cold_shot_1.png").as_deref(),
      Some("deadbeef1234")
    );
    assert!(storage.find_sync_blob_sha256("missing.png").is_none());
  }

  #[test]
  fn migration_failed_marker_blocks_empty_store_creation() {
    let dir = TempDir::new("marker");
    let legacy = dir.0.join("accounts.json");
    fs::write(dir.0.join(PORTABLE_MIGRATION_FAILED_MARKER), "copy failed").unwrap();

    let (mut storage, mut store, notice) = AccountStorage::open(&legacy);
    assert!(notice.is_some());
    assert!(storage.error().is_some());
    assert!(storage.save(&mut store, MessageWrites::All).is_err());
    // No empty store may be created while migration is still pending.
    assert!(!dir.0.join("accounts.db").exists());
    assert!(!legacy.exists());
    drop(storage);

    // Once real data is present the marker is stale and ignored.
    save_store_atomic(&legacy, &AccountsStoreFile::default()).unwrap();
    let (reopened, _store, notice2) = AccountStorage::open(&legacy);
    assert!(notice2.is_none());
    assert!(reopened.error().is_none());
    assert!(dir.0.join("accounts.db").exists());
  }

  #[test]
  fn corrupt_database_stops_writes_and_reports_error() {
    let dir = TempDir::new("corrupt");
    let legacy = dir.0.join("accounts.json");
    fs::write(dir.0.join("accounts.db"), b"not-a-sqlite-file").unwrap();
    fs::write(dir.0.join("accounts.json.bak"), b"{}").unwrap();

    let (mut storage, mut store, notice) = AccountStorage::open(&legacy);
    assert!(notice.is_some());
    assert!(storage.error().is_some());
    assert!(storage.save(&mut store, MessageWrites::All).is_err());
  }
}
