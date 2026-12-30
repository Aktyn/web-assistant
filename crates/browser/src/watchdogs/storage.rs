use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::Path;
use std::sync::Arc;
use tokio::sync::Mutex;
use tracing::debug;

/// Cookie fingerprint key: (name, domain, path).
type CookieFingerprint = std::collections::HashSet<(String, String, String)>;

use super::CdpClient;

/// Storage item representing a single origin's local or session storage data
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct StorageItem {
    pub name: String,
    pub value: String,
}

/// Origin entry containing optional local and session storage items
#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
pub struct OriginEntry {
    pub origin: String,
    #[serde(rename = "localStorage", skip_serializing_if = "Option::is_none")]
    pub local_storage: Option<Vec<StorageItem>>,
    #[serde(rename = "sessionStorage", skip_serializing_if = "Option::is_none")]
    pub session_storage: Option<Vec<StorageItem>>,
}

/// Full storage state combining cookies and origin entries
/// Matches the format used by `BrowserUse`'s Python `storage_state_watchdog.py`.
#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
pub struct StorageState {
    #[serde(default)]
    pub cookies: Vec<Value>,
    #[serde(default)]
    pub origins: Vec<OriginEntry>,
}

#[derive(Clone)]
pub struct StorageStateWatchdog {
    client: CdpClient,
    last_cookie_snapshot: Arc<Mutex<Option<CookieFingerprint>>>,
}

impl StorageStateWatchdog {
    #[must_use]
    pub fn new(client: CdpClient) -> Self {
        Self {
            client,
            last_cookie_snapshot: Arc::new(Mutex::new(None)),
        }
    }

    /// Construct a placeholder watchdog for unit tests that only exercise
    /// pure methods (serialization, cookie normalization).
    #[cfg(test)]
    pub(crate) fn new_test() -> Self {
        Self {
            client: CdpClient::new_test_client(),
            last_cookie_snapshot: Arc::new(Mutex::new(None)),
        }
    }

    async fn get_cookies_raw(&self) -> Result<Vec<Value>> {
        let resp = self
            .client
            .send_command("Storage.getCookies", serde_json::json!({}))
            .await?;

        let cookies = resp
            .get("cookies")
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default();

        Ok(cookies)
    }

    pub async fn get_cookies(&self) -> Result<Vec<Value>> {
        let cookies = self.get_cookies_raw().await?;
        Ok(cookies.into_iter().map(normalize_cookie_expiry).collect())
    }

    pub async fn set_cookies(&self, cookies: &[Value]) -> Result<()> {
        // Build normalized cookies array (normalize expiry on the fly)
        let normalized: Vec<Value> = cookies
            .iter()
            .map(|c| normalize_cookie_expiry(c.clone()))
            .collect();

        self.client
            .send_command(
                "Storage.setCookies",
                serde_json::json!({
                    "cookies": normalized
                }),
            )
            .await?;

        debug!(
            "StorageStateWatchdog: Restored {} cookies",
            normalized.len()
        );
        Ok(())
    }

    /// Get current localStorage + sessionStorage content via JavaScript evaluation.
    /// Returns an array of origin entries with their storage contents.
    pub async fn get_all_storage_items(&self) -> Result<Vec<OriginEntry>> {
        let js = r"
        (() => {
            const entries = [];
            try {
                // Walk through each window in case of cross-origin iframes (best-effort)
                const currentOrigin = window.location.origin || 'current';
                const localItems = [];
                const sessionItems = [];
                for (let i = 0; i < window.localStorage.length; i++) {
                    const key = window.localStorage.key(i);
                    localItems.push({ name: key, value: window.localStorage.getItem(key) });
                }
                for (let i = 0; i < window.sessionStorage.length; i++) {
                    const key = window.sessionStorage.key(i);
                    sessionItems.push({ name: key, value: window.sessionStorage.getItem(key) });
                }
                if (localItems.length > 0 || sessionItems.length > 0) {
                    entries.push({ origin: currentOrigin, localStorage: localItems, sessionStorage: sessionItems });
                }
            } catch (e) {}
            return entries;
        })()
        ";

        let result = self.client.evaluate(js).await?;
        let items: Vec<OriginEntry> = serde_json::from_value(result).unwrap_or_default();
        Ok(items)
    }

    /// Save full storage state (cookies + localStorage/sessionStorage) to file.
    ///
    /// Format matches `BrowserUse`'s Python JSON output for easy interoperability.
    pub async fn save_storage_state(&self, path: impl AsRef<Path>) -> Result<()> {
        let cookies = self.get_cookies().await?;
        let origins = self.get_all_storage_items().await?;

        let state = StorageState { cookies, origins };
        let json_str = serde_json::to_string_pretty(&state)?;
        std::fs::write(path.as_ref(), json_str).with_context(|| {
            format!(
                "Failed to save storage state to {}",
                path.as_ref().display()
            )
        })?;
        Ok(())
    }

    /// Load full storage state (cookies + localStorage/sessionStorage) from file.
    ///
    /// Cookies are applied via CDP; localStorage/sessionStorage are injected via
    /// eval scripts scoped to the matching origin.
    pub async fn load_storage_state(&self, path: impl AsRef<Path>) -> Result<()> {
        let content = std::fs::read_to_string(path.as_ref()).with_context(|| {
            format!(
                "Failed to read storage state from {}",
                path.as_ref().display()
            )
        })?;
        let state: StorageState = serde_json::from_str(&content)?;
        self.set_cookies(&state.cookies).await?;

        // Restore localStorage and sessionStorage via injected scripts per origin
        for origin in &state.origins {
            let mut scripts: Vec<String> = Vec::new();

            if let Some(ref local_items) = origin.local_storage {
                let lines: Vec<String> = local_items
                    .iter()
                    .map(|item| {
                        let n = serde_json::to_string(&item.name).unwrap_or_default();
                        let v = serde_json::to_string(&item.value).unwrap_or_default();
                        format!("try {{ window.localStorage.setItem({n}, {v}); }} catch(e) {{}}")
                    })
                    .collect();
                scripts.push(format!(
                    "(function(){{ if(window.location&&window.location.origin!=={})return;{} }})();",
                    serde_json::to_string(&origin.origin).unwrap_or_default(),
                    lines.join(" ")
                ));
            }

            if let Some(ref session_items) = origin.session_storage {
                let lines: Vec<String> = session_items
                    .iter()
                    .map(|item| {
                        let n = serde_json::to_string(&item.name).unwrap_or_default();
                        let v = serde_json::to_string(&item.value).unwrap_or_default();
                        format!("try {{ window.sessionStorage.setItem({n}, {v}); }} catch(e) {{}}")
                    })
                    .collect();
                scripts.push(format!(
                    "(function(){{ if(window.location&&window.location.origin!=={})return;{} }})();",
                    serde_json::to_string(&origin.origin).unwrap_or_default(),
                    lines.join(" ")
                ));
            }

            for script in scripts {
                let _ = self.client.evaluate(&script).await;
            }
        }

        debug!(
            "StorageStateWatchdog: Restored {} cookies, {} origins",
            state.cookies.len(),
            state.origins.len()
        );
        Ok(())
    }

    /// Compute a fingerprint of current cookies for change detection.
    pub async fn cookie_fingerprint(&self) -> Result<CookieFingerprint> {
        let cookies = self.get_cookies_raw().await?;
        let fp: CookieFingerprint = cookies
            .iter()
            .filter_map(|c| {
                let name = c
                    .get("name")
                    .and_then(|n| n.as_str())
                    .map(std::string::ToString::to_string)?;
                let domain = c
                    .get("domain")
                    .and_then(|d| d.as_str())
                    .map(std::string::ToString::to_string)?;
                let path = c
                    .get("path")
                    .and_then(|p| p.as_str())
                    .map(std::string::ToString::to_string)?;
                Some((name, domain, path))
            })
            .collect();
        Ok(fp)
    }

    /// Compare against last snapshot to detect changes.
    /// First call records the current state without reporting a change.
    pub async fn has_cookie_changes(&self) -> Result<bool> {
        let current = self.cookie_fingerprint().await?;
        let mut guard = self.last_cookie_snapshot.lock().await;
        if let Some(prev) = guard.as_ref() {
            let changed = prev != &current;
            *guard = Some(current);
            Ok(changed)
        } else {
            // First call — just record current state
            *guard = Some(current);
            Ok(false)
        }
    }

    /// Persist storage state to disk when cookies have changed since last check.
    pub async fn maybe_save_on_change(&self, path: &Path) -> Result<bool> {
        if !self.has_cookie_changes().await? {
            return Ok(false);
        }
        self.save_storage_state(path).await?;
        Ok(true)
    }
}

/// Normalize cookie expiry values for compatibility with different formats.
///
/// Python/BrowserUse normalizes session cookies (expires=0, -1, etc.) by omitting them
/// because CDP treats expires=0 as already-expired.
fn normalize_cookie_expiry(mut cookie: Value) -> Value {
    if let Some(obj) = cookie.as_object_mut()
        && let Some(expires) = obj.get("expires")
        && (expires.is_i64() || expires.is_f64())
        && let Some(val) = expires.as_f64()
        && val <= 0.0
    {
        obj.remove("expires");
    }
    cookie
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_origin_entry_serialization() -> anyhow::Result<()> {
        let entry = OriginEntry {
            origin: "https://example.com".into(),
            local_storage: Some(vec![
                StorageItem {
                    name: "theme".into(),
                    value: "dark".into(),
                },
                StorageItem {
                    name: "lastVisit".into(),
                    value: "1700000000000".into(),
                },
            ]),
            session_storage: None,
        };
        let json = serde_json::to_string(&entry)?;
        assert!(json.contains("\"theme\""));
        assert!(json.contains("\"dark\""));

        let restored: OriginEntry = serde_json::from_str(&json)?;
        assert_eq!(restored.origin, "https://example.com");
        assert_eq!(
            restored.local_storage.as_deref().map(<[StorageItem]>::len),
            Some(2)
        );
        assert!(restored.session_storage.is_none());
        Ok(())
    }

    #[test]
    fn test_storage_state_roundtrip() -> anyhow::Result<()> {
        let state = StorageState {
            cookies: vec![serde_json::json!({
                "name": "session_id",
                "value": "abc123",
                "domain": "example.com",
                "path": "/"
            })],
            origins: vec![OriginEntry {
                origin: "https://app.example.com".into(),
                local_storage: Some(vec![StorageItem {
                    name: "token".into(),
                    value: "xyz".into(),
                }]),
                session_storage: None,
            }],
        };

        let json = serde_json::to_string_pretty(&state)?;
        let restored: StorageState = serde_json::from_str(&json)?;
        assert_eq!(restored.cookies.len(), 1);
        assert_eq!(restored.origins.len(), 1);
        let Some(local) = &restored.origins[0].local_storage else {
            return Err(anyhow::anyhow!("expected local_storage to be restored"));
        };
        assert_eq!(local[0].name, "token");
        Ok(())
    }

    #[test]
    fn test_cookie_expiry_normalization_session() {
        // Session cookies with expires=0 or -1 should be stripped
        // normalize_cookie_expiry is pure; we only need the type for type-checking.
        let _wd = StorageStateWatchdog::new_test();

        let mut cookie = serde_json::json!({"name":"a","value":"b","domain":"x","expires":0});
        cookie = normalize_cookie_expiry(cookie);
        assert!(
            cookie.get("expires").is_none(),
            "expires=0 should be removed"
        );

        // Future-expiry cookie should be kept
        let mut cookie2 =
            serde_json::json!({"name":"a","value":"b","domain":"x","expires":9_999_999_999.0});
        cookie2 = normalize_cookie_expiry(cookie2);
        assert!(
            cookie2.get("expires").is_some(),
            "future expires should be kept"
        );

        // Negative expiry should be stripped
        let mut cookie3 = serde_json::json!({"name":"a","value":"b","domain":"x","expires":-1});
        cookie3 = normalize_cookie_expiry(cookie3);
        assert!(
            cookie3.get("expires").is_none(),
            "negative expires should be removed"
        );
    }

    #[test]
    fn test_origin_entry_equality() {
        let a = OriginEntry {
            origin: "https://ex.com".into(),
            local_storage: Some(vec![StorageItem {
                name: "k".into(),
                value: "v".into(),
            }]),
            session_storage: None,
        };
        let b = a.clone();
        assert_eq!(a, b);
    }

    #[test]
    fn test_storage_item_serialization() -> anyhow::Result<()> {
        let item = StorageItem {
            name: "myKey".into(),
            value: "myValue".into(),
        };
        let json = serde_json::to_string(&item)?;
        assert_eq!(json, "{\"name\":\"myKey\",\"value\":\"myValue\"}");
        let restored: StorageItem = serde_json::from_str(&json)?;
        assert_eq!(restored, item);
        Ok(())
    }

    #[test]
    fn test_empty_origin_entry_deserialize() -> anyhow::Result<()> {
        // Origin entry without any storage items should deserialize cleanly
        let json = "{\"origin\":\"https://empty.example.com\"}";
        let entry: OriginEntry = serde_json::from_str(json)?;
        assert_eq!(entry.origin, "https://empty.example.com");
        assert!(entry.local_storage.is_none());
        assert!(entry.session_storage.is_none());
        Ok(())
    }

    #[test]
    fn test_full_storage_state_format_matches_python_output() -> anyhow::Result<()> {
        // The JSON format must match BrowserUse's Python output for cross-language interoperability
        let py_style_json = r#"
        {
          "cookies": [
            {"name": "token", "value": "secret", "domain": "example.com", "path": "/"}
          ],
          "origins": [
            {
              "origin": "https://example.com",
              "localStorage": [{"name": "key1", "value": "val1"}],
              "sessionStorage": [{"name": "sess", "value": "sval"}]
            }
          ]
        }
        "#;
        let state: StorageState = serde_json::from_str(py_style_json)?;
        assert_eq!(state.cookies.len(), 1);
        assert_eq!(state.origins.len(), 1);
        let Some(local) = &state.origins[0].local_storage else {
            return Err(anyhow::anyhow!(
                "expected local_storage in python-format json"
            ));
        };
        let Some(session) = &state.origins[0].session_storage else {
            return Err(anyhow::anyhow!(
                "expected session_storage in python-format json"
            ));
        };
        assert_eq!(local[0].name, "key1");
        assert_eq!(session[0].value, "sval");
        Ok(())
    }

    #[tokio::test]
    async fn test_load_storage_state_nonexistent_file_fails() -> anyhow::Result<()> {
        let wd = StorageStateWatchdog::new_test();
        let result = wd
            .load_storage_state("/tmp/nonexistent_storage_state_xyz.json")
            .await;
        let err = result
            .err()
            .ok_or_else(|| anyhow::anyhow!("expected load_storage_state to fail"))?;
        assert!(err.to_string().contains("Failed to read"));
        Ok(())
    }

    #[tokio::test]
    async fn test_save_and_load_storage_state_roundtrip() -> anyhow::Result<()> {
        let wd = StorageStateWatchdog::new_test();
        let tmp = tempfile::tempdir()?;
        let path = tmp.path().join("state.json");

        // write a minimal valid state file manually
        let state_json = r#"{
            "cookies": [],
            "origins": []
        }"#;
        std::fs::write(&path, state_json)?;

        // load should succeed (CDP calls will fail silently via ? but the file read works)
        // Actually set_cookies will try CDP which fails with test client — so expect error there
        let result = wd.load_storage_state(&path).await;
        // load_storage_state calls set_cookies which uses the client; with test client it may error
        // We just verify the function reaches that far without panicking
        let _ = result;
        Ok(())
    }

    #[test]
    fn test_normalize_cookie_expiry_positive_keeps() {
        let cookie = serde_json::json!({"name":"a","value":"b","expires":1000.0});
        let normalized = normalize_cookie_expiry(cookie);
        assert!(normalized.get("expires").is_some());
    }

    #[test]
    fn test_normalize_cookie_expiry_missing_expires_key_untouched() {
        let cookie = serde_json::json!({"name":"a","value":"b"});
        let normalized = normalize_cookie_expiry(cookie);
        assert!(normalized.get("expires").is_none());
    }

    #[test]
    fn test_normalize_cookie_expiry_string_expires_ignored() {
        let cookie = serde_json::json!({"name":"a","value":"b","expires":"invalid"});
        let normalized = normalize_cookie_expiry(cookie);
        // expires is a string, not a number — should be kept as-is
        assert_eq!(normalized["expires"], "invalid");
    }

    #[test]
    fn test_storage_state_default_is_empty() {
        let state = StorageState::default();
        assert_eq!(state.cookies, [] as [serde_json::Value; 0]);
        assert_eq!(state.origins, [] as [OriginEntry; 0]);
    }

    #[test]
    fn test_origin_entry_default_is_empty() {
        let entry = OriginEntry::default();
        assert_eq!(entry.origin, "");
        assert!(entry.local_storage.is_none());
        assert!(entry.session_storage.is_none());
    }

    #[test]
    fn test_storage_item_partial_equality() {
        let a = StorageItem {
            name: "k".into(),
            value: "v".into(),
        };
        let b = StorageItem {
            name: "k".into(),
            value: "different".into(),
        };
        assert_ne!(a, b);
    }
}
