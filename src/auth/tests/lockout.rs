use super::super::*;

fn ip(octets: [u8; 4]) -> IpAddr {
    IpAddr::V4(std::net::Ipv4Addr::from(octets))
}

#[test]
fn strategy_off_never_locks_out() {
    let client = ip([198, 51, 100, 10]);
    for _ in 0..10 {
        record_auth_failure(client, 3600);
    }
    assert_eq!(
        check_lockout(client, "off", 1, 3600, 1, 3600),
        None,
        "`off` must ignore both per-IP and global counters"
    );
}

#[test]
fn per_ip_lockout_trips_at_the_threshold() {
    let client = ip([198, 51, 100, 11]);
    assert_eq!(check_lockout(client, "ip", 3, 3600, 10_000, 3600), None);
    assert_eq!(get_fail_count(client), 0);

    let first = record_auth_failure(client, 3600);
    let second = record_auth_failure(client, 3600);
    assert_eq!((first, second), (1, 2));
    assert_eq!(get_fail_count(client), 2);
    assert_eq!(check_lockout(client, "ip", 3, 3600, 10_000, 3600), None);

    let third = record_auth_failure(client, 3600);
    assert_eq!(third, 3);
    let retry_after = check_lockout(client, "ip", 3, 3600, 10_000, 3600)
        .expect("the third failure locks the IP out");
    assert!(retry_after <= 3600 && retry_after > 0, "unexpected retry_after {retry_after}");
}

#[test]
fn default_strategy_is_per_ip() {
    // `check_lockout` falls through to the per-IP branch for any strategy that
    // is not "off" or "global"; the empty string (an unset setting) must behave
    // like the default `ip`.
    let client = ip([198, 51, 100, 12]);
    record_auth_failure(client, 3600);
    assert!(check_lockout(client, "", 1, 3600, 10_000, 3600).is_some());
}

#[test]
fn global_lockout_trips_once_the_global_counter_reaches_the_limit() {
    // Use a long window so concurrent record_auth_failure calls in other tests
    // cannot reset the window under this assertion.
    let client = ip([198, 51, 100, 13]);
    record_auth_failure(client, u64::MAX);

    assert!(
        check_lockout(client, "global", 1, 3600, 1, u64::MAX).is_some(),
        "at least one recorded failure must lock out a global_max of 1"
    );
    assert_eq!(
        check_lockout(client, "global", 1, 3600, u32::MAX, u64::MAX),
        None,
        "a maximum no real counter can reach must never lock out"
    );
}

#[test]
fn failure_counts_are_tracked_per_ip() {
    let first = ip([198, 51, 100, 14]);
    let second = ip([198, 51, 100, 15]);
    record_auth_failure(first, 3600);
    record_auth_failure(first, 3600);
    record_auth_failure(second, 3600);

    assert_eq!(get_fail_count(first), 2);
    assert_eq!(get_fail_count(second), 1);
    assert_eq!(get_fail_count(ip([198, 51, 100, 16])), 0);
}
