//! Only build external context for turns that may actually consume it.
use crate::{
    adapters::chatbot,
    models::{Group, Member},
};
use rusqlite::Connection;
use std::path::Path;

pub(super) fn is_chatbot(member: &Member) -> bool {
    member.kind == "chatbot"
        || member
            .adapter
            .as_deref()
            .is_some_and(chatbot::is_chatbot_adapter)
}

#[derive(Default)]
pub(super) struct External {
    pub epitaph: String,
    pub memory: String,
    pub wiki: String,
}

pub(super) fn external(
    conn: &Connection,
    group: &Group,
    member: &Member,
    web: bool,
    isolated: bool,
    retrieve_wiki: impl FnOnce() -> String,
) -> External {
    // Check before opening files or spawning the retrieval process. The HTTP
    // transport constructs a separate message window and uses neither.
    if isolated || group.workspace_path.is_empty() || is_chatbot(member) {
        return External::default();
    }
    let mut context = External::default();
    if !web {
        context.epitaph =
            crate::context_seams::epitaph_handoff_block(Path::new(&group.workspace_path), 1200);
        context.memory = crate::groups::workspace_memory::excerpt(conn, group, &member.id, 800);
    }
    context.wiki = retrieve_wiki();
    context
}
