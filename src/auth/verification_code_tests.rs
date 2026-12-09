use super::*;
use std::net::Ipv4Addr;

fn store() -> CodeStore {
    CodeStore::new(300, 5)
}

#[test]
fn generate_code_is_six_digits() {
    for _ in 0..1000 {
        let code = generate_code();
        assert_eq!(code.len(), 6, "code must be 6 digits: {code}");
        assert!(code.chars().all(|c| c.is_ascii_digit()), "code must be digits: {code}");
    }
}

#[test]
fn create_returns_request_id_and_code() {
    let s = store();
    let (req_id, code) = s.create(IpAddr::V4(Ipv4Addr::LOCALHOST)).expect("ok");
    assert_ne!(req_id, "");
    assert_eq!(code.len(), 6);
}

#[test]
fn verify_ok_consumes_code() {
    let s = store();
    let (req_id, code) = s.create(IpAddr::V4(Ipv4Addr::LOCALHOST)).expect("ok");
    assert_eq!(s.verify(&req_id, &code), VerifyOutcome::Ok);
    // Second attempt on same request_id should be Consumed
    assert_eq!(s.verify(&req_id, &code), VerifyOutcome::Consumed);
}

#[test]
fn verify_unknown_request_id() {
    let s = store();
    assert_eq!(s.verify("nonexistent", "123456"), VerifyOutcome::NotFound);
}

#[test]
fn verify_mismatch_increments_attempts() {
    let s = store();
    let (req_id, _code) = s.create(IpAddr::V4(Ipv4Addr::LOCALHOST)).expect("ok");
    // 4 mismatches: each returns Mismatch
    for _ in 0..4 {
        assert_eq!(s.verify(&req_id, "000000"), VerifyOutcome::Mismatch);
    }
    // 5th mismatch: reaches MAX_ATTEMPTS -> TooManyAttempts
    assert_eq!(s.verify(&req_id, "000000"), VerifyOutcome::TooManyAttempts);
    // Subsequent: NotFound (entry removed)
    assert_eq!(s.verify(&req_id, "000000"), VerifyOutcome::NotFound);
}

#[test]
fn verify_correct_after_mismatches_then_consumes() {
    let s = store();
    let (req_id, code) = s.create(IpAddr::V4(Ipv4Addr::LOCALHOST)).expect("ok");
    assert_eq!(s.verify(&req_id, "000000"), VerifyOutcome::Mismatch);
    assert_eq!(s.verify(&req_id, &code), VerifyOutcome::Ok);
    assert_eq!(s.verify(&req_id, &code), VerifyOutcome::Consumed);
}

#[test]
fn rate_limit_blocks_after_max() {
    let s = store();
    let ip = IpAddr::V4(Ipv4Addr::new(1, 2, 3, 4));
    for _ in 0..5 {
        assert!(s.create(ip).is_ok());
    }
    // 6th should be rate limited
    assert!(s.create(ip).is_err());
}

#[test]
fn rate_limit_different_ips_independent() {
    let s = store();
    let ip1 = IpAddr::V4(Ipv4Addr::new(1, 2, 3, 4));
    let ip2 = IpAddr::V4(Ipv4Addr::new(5, 6, 7, 8));
    for _ in 0..5 {
        assert!(s.create(ip1).is_ok());
    }
    // ip1 is rate-limited, but ip2 should still work
    assert!(s.create(ip2).is_ok());
    assert!(s.create(ip1).is_err());
}

#[test]
fn update_ttl_changes_expiry() {
    let s = CodeStore::new(300, 5);
    s.update_ttl(0); // clamp to 1 second
    assert_eq!(s.current_ttl(), Duration::from_secs(1));
}

#[test]
fn update_rate_limit_changes_threshold() {
    let s = store();
    s.update_rate_limit(2);
    let ip = IpAddr::V4(Ipv4Addr::new(9, 9, 9, 9));
    assert!(s.create(ip).is_ok());
    assert!(s.create(ip).is_ok());
    // 3rd blocked after limit lowered to 2
    assert!(s.create(ip).is_err());
}
