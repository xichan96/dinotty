use base64::Engine;
use std::path::PathBuf;
use tracing::info;

/// Host key 验证错误
#[derive(Debug)]
pub enum HostKeyError {
    /// 首次连接，host key 未知
    UnknownHost { host: String, port: u16, fingerprint: String },
    /// host key 与已知的不匹配（可能被篡改）
    KeyMismatch { host: String, stored_fingerprint: String, received_fingerprint: String },
}

/// `known_hosts` 文件中的条目
struct KnownHostEntry {
    host: String,
    port: u16,
    _key_type: String,
    key_data: String,
}

/// Host key 验证器
pub struct HostKeyVerifier {
    known_hosts_path: PathBuf,
    #[cfg(test)]
    _temp_dir: Option<tempfile::TempDir>,
}

impl Default for HostKeyVerifier {
    fn default() -> Self {
        Self::new()
    }
}

impl HostKeyVerifier {
    #[must_use]
    pub fn new() -> Self {
        let config_dir = crate::settings::config_dir();
        std::fs::create_dir_all(&config_dir).ok();
        Self {
            known_hosts_path: config_dir.join("known_hosts"),
            #[cfg(test)]
            _temp_dir: None,
        }
    }

    #[cfg(test)]
    pub fn new_temp() -> Self {
        let dir = tempfile::tempdir().unwrap();
        Self { known_hosts_path: dir.path().join("known_hosts"), _temp_dir: Some(dir) }
    }

    /// 验证 host key
    ///
    /// # Errors
    /// Returns `HostKeyError` if the key is unknown or mismatched.
    pub fn verify(
        &self,
        host: &str,
        port: u16,
        key_bytes: &[u8],
        _key_type: &str,
    ) -> Result<(), HostKeyError> {
        let entries = self.load_known_hosts();

        // 查找匹配的 host:port
        // An entry is about an address, port included. The key recorded for port 22
        // says nothing about another server on another port of the same host.
        if let Some(entry) = entries.iter().find(|e| e.host == host && e.port == port) {
            if entry.key_data == base64_encode(key_bytes) {
                return Ok(());
            }
            return Err(HostKeyError::KeyMismatch {
                host: host.to_string(),
                stored_fingerprint: format!("SHA256:{}", sha256_fingerprint(&entry.key_data)),
                received_fingerprint: format!(
                    "SHA256:{}",
                    sha256_fingerprint_from_bytes(key_bytes)
                ),
            });
        }

        // 首次连接
        Err(HostKeyError::UnknownHost {
            host: host.to_string(),
            port,
            fingerprint: format!("SHA256:{}", sha256_fingerprint_from_bytes(key_bytes)),
        })
    }

    /// 接受并保存 host key
    ///
    /// # Errors
    /// Returns an error if the file I/O fails.
    pub fn accept_and_save(
        &self,
        host: &str,
        port: u16,
        key_bytes: &[u8],
        key_type: &str,
    ) -> Result<(), std::io::Error> {
        let entry = format_host_entry(host, port, key_bytes, key_type);

        let mut content = if self.known_hosts_path.exists() {
            std::fs::read_to_string(&self.known_hosts_path)?
        } else {
            String::new()
        };

        // 移除同一地址的旧条目。按解析出的地址比对，而不是按行首的前缀：
        // 记录 `10.0.0.1` 不能把 `10.0.0.10` 的条目一起带走。
        content = content
            .lines()
            .filter(|line| !is_entry_for(line, host, port))
            .collect::<Vec<_>>()
            .join("\n");

        if !content.is_empty() && !content.ends_with('\n') {
            content.push('\n');
        }
        content.push_str(&entry);
        content.push('\n');

        std::fs::write(&self.known_hosts_path, content)?;

        crate::platform::fs::set_private_file_permissions(&self.known_hosts_path)?;

        info!("Saved host key for {}:{}", host, port);
        Ok(())
    }

    fn load_known_hosts(&self) -> Vec<KnownHostEntry> {
        let Ok(content) = std::fs::read_to_string(&self.known_hosts_path) else {
            return Vec::new();
        };

        content
            .lines()
            .filter_map(|line| {
                let line = line.trim();
                if line.is_empty() || line.starts_with('#') {
                    return None;
                }
                let parts: Vec<&str> = line.splitn(3, ' ').collect();
                if parts.len() < 3 {
                    return None;
                }
                let (host, port) = parse_host_port(parts[0]);
                Some(KnownHostEntry {
                    host,
                    port,
                    _key_type: parts[1].to_string(),
                    key_data: parts[2].to_string(),
                })
            })
            .collect()
    }
}

fn parse_host_port(host_field: &str) -> (String, u16) {
    if let Some(bracket_start) = host_field.find('[') {
        if let Some(bracket_end) = host_field.find(']') {
            let host = &host_field[bracket_start + 1..bracket_end];
            let port_str = &host_field[bracket_end + 1..];
            let port = port_str.trim_start_matches(':').parse::<u16>().unwrap_or(22);
            return (host.to_string(), port);
        }
    }
    (host_field.to_string(), 22)
}

/// `known_hosts` 里写在行首的地址：22 端口只写主机名，其他端口写成 `[host]:port`。
fn format_host_field(host: &str, port: u16) -> String {
    if port == 22 {
        host.to_string()
    } else {
        format!("[{host}]:{port}")
    }
}

/// Whether a line of `known_hosts` is the entry for `host` on `port`.
fn is_entry_for(line: &str, host: &str, port: u16) -> bool {
    let (entry_host, entry_port) = parse_host_port(line.split(' ').next().unwrap_or_default());
    entry_host == host && entry_port == port
}

fn format_host_entry(host: &str, port: u16, key_bytes: &[u8], key_type: &str) -> String {
    let host_field = format_host_field(host, port);
    let key_data = base64_encode(key_bytes);
    format!("{host_field} {key_type} {key_data}")
}

fn base64_encode(data: &[u8]) -> String {
    use base64::Engine;
    base64::engine::general_purpose::STANDARD.encode(data)
}

fn sha256_fingerprint(key_data: &str) -> String {
    use base64::Engine;
    use sha2::Digest;
    let decoded = base64::engine::general_purpose::STANDARD.decode(key_data).unwrap_or_default();
    let hash = sha2::Sha256::digest(&decoded);
    base64::engine::general_purpose::STANDARD.encode(hash)
}

fn sha256_fingerprint_from_bytes(key_bytes: &[u8]) -> String {
    use sha2::Digest;
    let hash = sha2::Sha256::digest(key_bytes);
    base64::engine::general_purpose::STANDARD.encode(hash)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_host_key_verifier_unknown_host() {
        let verifier = HostKeyVerifier::new_temp();
        let key_bytes = b"test-key-data";
        assert!(matches!(
            verifier.verify("unknown.host", 22, key_bytes, "ssh-rsa"),
            Err(HostKeyError::UnknownHost { .. })
        ));
    }

    #[test]
    fn test_host_key_verifier_mismatch() {
        let verifier = HostKeyVerifier::new_temp();
        let key1 = b"key-data-1";
        let key2 = b"key-data-2";
        verifier.accept_and_save("host", 22, key1, "ssh-rsa").unwrap();
        assert!(matches!(
            verifier.verify("host", 22, key2, "ssh-rsa"),
            Err(HostKeyError::KeyMismatch { .. })
        ));
    }

    #[test]
    fn test_host_key_verifier_match() {
        let verifier = HostKeyVerifier::new_temp();
        let key = b"test-key-data";
        verifier.accept_and_save("host", 22, key, "ssh-rsa").unwrap();
        assert!(verifier.verify("host", 22, key, "ssh-rsa").is_ok());
    }

    #[test]
    fn test_host_key_custom_port() {
        let verifier = HostKeyVerifier::new_temp();
        let key = b"test-key-data";
        verifier.accept_and_save("host", 2222, key, "ssh-rsa").unwrap();
        assert!(verifier.verify("host", 2222, key, "ssh-rsa").is_ok());
    }

    /// Recording a host leaves the entries of every other host where they
    /// were. The removal used to go by the start of the line, so recording
    /// `10.0.0.1` took the entry of `10.0.0.10` with it, and `[nas]:2222`
    /// that of `[nas]:22222`. A host without its entry is met as a stranger
    /// again, and whatever key it presents next is trusted.
    #[test]
    fn saving_a_key_keeps_the_entries_of_other_hosts() {
        let verifier = HostKeyVerifier::new_temp();
        let others = [
            ("10.0.0.10", 22),
            ("10.0.0.100", 22),
            ("host-a", 22),
            ("nas.example.org", 22),
            ("nas", 22222),
        ];
        for (host, port) in others {
            verifier.accept_and_save(host, port, b"other key", "ssh-ed25519").unwrap();
        }

        for (host, port) in [("10.0.0.1", 22), ("host", 22), ("nas", 22), ("nas", 2222)] {
            verifier.accept_and_save(host, port, b"new key", "ssh-ed25519").unwrap();
        }

        for (host, port) in others {
            assert!(
                verifier.verify(host, port, b"other key", "ssh-ed25519").is_ok(),
                "the entry of {host}:{port} is gone"
            );
        }
    }

    /// The key recorded for port 22 says nothing about another server on
    /// another port of the same host. It used to be consulted for every port,
    /// which refused that server as a man in the middle.
    #[test]
    fn an_entry_for_one_port_does_not_speak_for_another() {
        let verifier = HostKeyVerifier::new_temp();
        let key_22 = b"key of the server on port 22";
        let key_2222 = b"key of the server on port 2222";
        verifier.accept_and_save("host", 22, key_22, "ssh-ed25519").unwrap();

        assert!(matches!(
            verifier.verify("host", 2222, key_2222, "ssh-ed25519"),
            Err(HostKeyError::UnknownHost { .. })
        ));

        // The other server is met for the first time, and each keeps its own key.
        verifier.accept_and_save("host", 2222, key_2222, "ssh-ed25519").unwrap();
        assert!(verifier.verify("host", 22, key_22, "ssh-ed25519").is_ok());
        assert!(verifier.verify("host", 2222, key_2222, "ssh-ed25519").is_ok());
        assert!(matches!(
            verifier.verify("host", 22, key_2222, "ssh-ed25519"),
            Err(HostKeyError::KeyMismatch { .. })
        ));
    }

    /// Meeting the same address again with another key replaces its entry,
    /// and leaves the one entry behind.
    #[test]
    fn saving_again_for_the_same_address_replaces_the_entry() {
        let verifier = HostKeyVerifier::new_temp();
        verifier.accept_and_save("host", 2222, b"old key", "ssh-ed25519").unwrap();
        verifier.accept_and_save("host", 2222, b"new key", "ssh-ed25519").unwrap();

        let file = std::fs::read_to_string(&verifier.known_hosts_path).unwrap();
        assert_eq!(file.lines().count(), 1, "{file}");
        assert!(verifier.verify("host", 2222, b"new key", "ssh-ed25519").is_ok());
        assert!(matches!(
            verifier.verify("host", 2222, b"old key", "ssh-ed25519"),
            Err(HostKeyError::KeyMismatch { .. })
        ));
    }
}
