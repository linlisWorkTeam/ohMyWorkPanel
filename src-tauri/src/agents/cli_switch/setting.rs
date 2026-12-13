//! Compare the adapter and update its settings under one write lock.
use super::{check, db, Error, Member, Transaction};
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
enum Field {
    Model,
    ApiKey,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Setting {
    expected_adapter: String,
    field: Field,
    // Omission must not be mistaken for an explicit request to clear a field.
    #[serde(deserialize_with = "Deserialize::deserialize")]
    value: Option<String>,
}

pub(crate) fn update(
    tx: &Transaction<'_>,
    group: &str,
    member: &str,
    input: Setting,
    desktop: bool,
) -> Result<Member, Error> {
    check(tx, group, member, &input.expected_adapter)?;
    let value = input
        .value
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    if value.is_some_and(|s| s.chars().any(char::is_control)) {
        return Err(Error::Invalid);
    }
    match input.field {
        Field::Model => {
            if value.is_some_and(|s| s.starts_with('-') || s.len() > 512) {
                return Err(Error::Invalid);
            }
            if input.expected_adapter == "opencode"
                && !value.is_some_and(crate::agents::effort::opencode_model)
                && crate::agents::effort::load(tx, member, "opencode")
                    .map_err(|_| Error::ClearEffort)?
                    .is_some()
            {
                return Err(Error::ClearEffort);
            }
            db::set_member_model(tx, member, value).map_err(|_| Error::Storage)?;
        }
        Field::ApiKey if desktop && input.expected_adapter == "codex" => {
            db::set_member_api_key(tx, member, value).map_err(|_| Error::Storage)?;
            if db::get_agent_api_key(tx, member)
                .map_err(|_| Error::Storage)?
                .as_deref()
                != value
            {
                return Err(Error::Storage);
            }
        }
        Field::ApiKey => return Err(Error::Denied),
    }
    let saved = db::get_member(tx, member).map_err(|_| Error::Storage)?;
    if saved.adapter.as_deref() != Some(input.expected_adapter.as_str())
        || matches!(input.field, Field::Model) && saved.model.as_deref() != value
    {
        return Err(Error::Storage);
    }
    Ok(saved)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn old_editor_cannot_set_a_key_or_model_on_the_replacement_cli() {
        let file = tempfile::NamedTempFile::new().unwrap();
        db::init_db(file.path()).unwrap();
        let mut c = db::open_db(file.path()).unwrap();
        let tx = c.transaction().unwrap();
        tx.execute_batch("INSERT INTO groups(id,name,workspace_path,owner_member_id,created_at)
            VALUES('tools','Tools','work','u',1);
            INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,created_at)
            VALUES('agent','tools','agent','Coder','','',1);
            INSERT INTO agent_profiles(member_id,adapter,runtime_status,updated_at)
            VALUES('agent','codex','ready',1);").unwrap();
        let save = |adapter: &str, field: &str, value: Option<&str>, desktop| {
            let change = serde_json::from_value(
                json!({"expectedAdapter":adapter,"field":field,"value":value}),
            )
            .unwrap();
            update(&tx, "tools", "agent", change, desktop)
        };
        assert!(serde_json::from_value::<Setting>(
            json!({"expectedAdapter":"codex","field":"model"})
        )
        .is_err());
        assert!(matches!(
            save("codex", "apiKey", Some("fixture"), false),
            Err(Error::Denied)
        ));
        save("codex", "apiKey", Some("fixture"), true).unwrap();
        let encrypted: String = tx
            .query_row(
                "SELECT api_key FROM agent_profiles WHERE member_id='agent'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_ne!(encrypted, "fixture");
        assert!(matches!(
            save("codex", "model", Some("--flag"), true),
            Err(Error::Invalid)
        ));
        super::super::apply(
            &tx,
            "tools",
            "agent",
            super::super::Input {
                expected_adapter: "codex".into(),
                adapter: "opencode".into(),
            },
        )
        .unwrap();
        for field in ["apiKey", "model"] {
            assert!(matches!(
                save("codex", field, Some("stale"), true),
                Err(Error::Stale)
            ));
        }
        assert!(db::get_agent_api_key(&tx, "agent").unwrap().is_none());
        assert!(db::get_member(&tx, "agent").unwrap().model.is_none());
        assert!(matches!(
            save("opencode", "apiKey", Some("fixture"), true),
            Err(Error::Denied)
        ));
        save("opencode", "model", Some("chosen"), false).unwrap();
        assert_eq!(
            db::get_member(&tx, "agent").unwrap().model.as_deref(),
            Some("chosen")
        );
        save("opencode", "model", None, false).unwrap();
        assert!(db::get_member(&tx, "agent").unwrap().model.is_none());
    }
}
