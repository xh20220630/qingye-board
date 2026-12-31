use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
pub(crate) use crate::dpapi::transform;

#[derive(Serialize, Deserialize)]
#[serde(untagged)]
enum Saved {
    Protected { dpapi: String },
    Legacy(String),
}

pub fn serialize<S: Serializer>(s: &String, serializer: S) -> Result<S::Ok, S::Error> {
    if s.is_empty() {
        return serializer.serialize_str("");
    }
    let data = transform(s.as_bytes(), true).map_err(serde::ser::Error::custom)?;
    Saved::Protected {
        dpapi: STANDARD.encode(data),
    }
    .serialize(serializer)
}

pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    match Saved::deserialize(d)? {
        Saved::Legacy(text) => Ok(text),
        Saved::Protected { dpapi } => {
            let data = STANDARD.decode(dpapi).map_err(serde::de::Error::custom)?;
            let bytes = transform(&data, false).map_err(serde::de::Error::custom)?;
            String::from_utf8(bytes).map_err(serde::de::Error::custom)
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn legacy_credentials_are_protected_on_next_save() {
        let old = r#"{"settings":{"ai_api_key":"fake-value"},"ssh_profiles":[{"password":"ssh-secret"}],"account":{"token":"auth-token"}}"#;
        let state: crate::store::PersistentState = serde_json::from_str(old).unwrap();
        let saved = serde_json::to_string(&state).unwrap();
        for value in ["fake-value", "ssh-secret", "auth-token"] {
            assert!(!saved.contains(value))
        }
        let loaded: crate::store::PersistentState = serde_json::from_str(&saved).unwrap();
        assert_eq!(loaded.settings.ai_api_key, "fake-value");
        assert_eq!(loaded.ssh_profiles[0].password, "ssh-secret");
        assert_eq!(loaded.account.token, "auth-token");
    }
}
