use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::ptr::{null, null_mut};
use windows_sys::Win32::{
    Foundation::LocalFree,
    Security::Cryptography::{
        CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
    },
};

#[derive(Serialize, Deserialize)]
#[serde(untagged)]
enum Saved {
    Protected { dpapi: String },
    Legacy(String),
}

pub(crate) fn transform(input: &[u8], protect: bool) -> Result<Vec<u8>, String> {
    let data = CRYPT_INTEGER_BLOB {
        cbData: input.len().try_into().map_err(|_| "凭据过长")?,
        pbData: input.as_ptr().cast_mut(),
    };
    let mut result = CRYPT_INTEGER_BLOB::default();
    // DPAPI borrows the input for this call. The output must be released with LocalFree.
    unsafe {
        let status = if protect {
            CryptProtectData(
                &data,
                null(),
                null(),
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut result,
            )
        } else {
            CryptUnprotectData(
                &data,
                null_mut(),
                null(),
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut result,
            )
        };
        if status == 0 {
            return Err(std::io::Error::last_os_error().to_string());
        }
        let bytes = if result.cbData == 0 {
            Vec::new()
        } else {
            std::slice::from_raw_parts(result.pbData, result.cbData as usize).to_vec()
        };
        LocalFree(result.pbData.cast());
        Ok(bytes)
    }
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
        let old = r#"{"settings":{"ai_api_key":"fake-value"},"databases":[{"password":"db-secret"}],"api_suites":[{"steps":[{"headers":"auth-token"}]}]}"#;
        let state: crate::store::PersistentState = serde_json::from_str(old).unwrap();
        let saved = serde_json::to_string(&state).unwrap();
        for value in ["fake-value", "db-secret", "auth-token"] {
            assert!(!saved.contains(value))
        }
        let loaded: crate::store::PersistentState = serde_json::from_str(&saved).unwrap();
        assert_eq!(loaded.settings.ai_api_key, "fake-value");
        assert_eq!(loaded.databases[0].password, "db-secret");
        assert_eq!(loaded.api_suites[0].steps[0].headers, "auth-token");
    }
}
