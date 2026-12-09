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
