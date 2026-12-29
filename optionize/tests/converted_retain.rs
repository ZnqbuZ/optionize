//! `retain` on converted fields, which `with(eq = ...)` makes possible.

use core::net::{IpAddr, Ipv4Addr};
use core::time::Duration;

use optionize::{Baseline, Downgrade, Load, Merge, Retain, TryLoad, Upgrade, optionized};
use optionize_test_models as models;

#[optionized]
#[derive(Debug, Clone, PartialEq)]
struct Config {
    name: String,
    #[optionize(as = u64, with(
        from = Duration::from_secs,
        into = |timeout| timeout.as_secs(),
        eq = |timeout, seconds| timeout.as_secs() == *seconds,
    ))]
    timeout: Duration,
    #[optionize(flatten, as = u64, with(
        from = Duration::from_millis,
        into = |interval| interval.as_millis() as u64,
        eq = same_millis,
    ))]
    interval: Duration,
}

fn same_millis(interval: &Duration, millis: &u64) -> bool {
    interval.as_millis() == u128::from(*millis)
}

fn config(timeout: u64, interval: u64) -> Config {
    Config {
        name: "node".into(),
        timeout: Duration::from_secs(timeout),
        interval: Duration::from_millis(interval),
    }
}

fn patch(timeout: Option<u64>, interval: u64) -> ConfigOptional {
    ConfigOptional {
        name: None,
        timeout,
        interval,
    }
}

#[test]
fn subjects_are_compared_through_the_function() {
    let current = config(1, 2);
    let mut same = current.clone().downgrade();
    assert!(!same.retain(&current));
    assert_eq!(same, patch(None, 2));

    let mut changed = config(3, 2).downgrade();
    assert!(changed.retain(&current));
    assert_eq!(changed, patch(Some(3), 2));

    // A flattened field keeps its value and still counts as a change.
    let mut flattened = config(1, 4).downgrade();
    assert!(flattened.retain(&current));
    assert_eq!(flattened, patch(None, 4));
}

#[test]
fn objects_are_compared_by_the_type_they_hold() {
    let mut same = patch(Some(1), 2);
    assert!(!same.retain(&patch(Some(1), 2)));
    assert_eq!(same, patch(None, 2));
    for (baseline, remaining) in [
        (patch(None, 2), patch(Some(1), 2)),
        (patch(Some(3), 2), patch(Some(1), 2)),
        (patch(Some(1), 4), patch(None, 2)),
    ] {
        let mut update = patch(Some(1), 2);
        assert!(update.retain(&baseline));
        assert_eq!(update, remaining);
    }
}

#[test]
fn nested_fields_are_compared_too() {
    #[optionized]
    struct Parent {
        #[optionize(nest)]
        config: Config,
        #[optionize(nest)]
        spare: Option<Config>,
    }

    let current = Parent {
        config: config(1, 2),
        spare: Some(config(3, 4)),
    };
    let mut same = ParentOptional {
        config: Some(patch(Some(1), 2)),
        spare: Some(Some(patch(Some(3), 4))),
    };
    assert!(!same.retain(&current));
    assert!(same.config.is_none() && same.spare.is_none());
}

#[test]
fn the_annotated_field_comes_first_in_the_function() {
    #[optionized]
    #[optionize(subject = models::DurationSubject)]
    struct SecondsPatch {
        #[optionize(as = Duration, with(
            from = |timeout: Duration| timeout.as_secs(),
            into = Duration::from_secs,
            eq = |seconds, timeout| *seconds == timeout.as_secs(),
        ))]
        timeout: Option<u64>,
    }

    let current = models::DurationSubject {
        timeout: Duration::from_secs(5),
    };
    assert!(!SecondsPatch { timeout: Some(5) }.retain(&current));
    assert!(SecondsPatch { timeout: Some(6) }.retain(&current));

    // Both types are `u64` here, so nothing but the order of the arguments says which is which:
    // first the value of the annotated field, then that of the `as` type.
    #[optionized]
    struct Delay {
        #[optionize(as = u64, with(
            from = |seconds| seconds * 1000,
            eq = |millis, seconds| *millis == seconds * 1000,
        ))]
        millis: u64,
    }

    let current = Delay { millis: 3000 };
    assert!(!DelayOptional { millis: Some(3) }.retain(&current));
    assert!(DelayOptional { millis: Some(4) }.retain(&current));
}

#[test]
fn the_function_may_be_that_of_partial_eq() {
    #[optionized]
    struct Peer {
        #[optionize(as = Ipv4Addr, with(from = IpAddr::V4, eq = PartialEq::eq))]
        address: IpAddr,
    }

    let current = Peer {
        address: Ipv4Addr::LOCALHOST.into(),
    };
    let patch = |address| PeerOptional {
        address: Some(address),
    };
    assert!(!patch(Ipv4Addr::LOCALHOST).retain(&current));
    assert!(patch(Ipv4Addr::BROADCAST).retain(&current));
}

#[test]
fn fallible_and_borrowed_objects_compare_raw_values() {
    #[optionized]
    #[optionize(name = "&{}Raw")]
    struct Port {
        #[optionize(as = String, with(
            try_from = |raw: &String| raw.parse::<u16>(),
            eq = |port, raw| raw.parse() == Ok(*port),
        ))]
        number: u16,
    }

    let raw = |number: &str| PortRaw {
        number: Some(number.into()),
    };
    let mut port = Port { number: 80 };
    // "080" and 80 are equal, because `eq` compares the parsed number and not the text.
    assert!(!raw("080").retain(&port));
    assert!(raw("x").retain(&port));
    let mut update = raw("81");
    assert!(update.retain(&port));
    port.try_load(&update).unwrap();
    assert_eq!(port.number, 81);
}

#[test]
fn custom_baselines_know_either_type() {
    struct Subject(Duration);
    struct Object(u64);

    impl Baseline<Config, ConfigOptional> for Subject {
        fn trim(&self, patch: &mut ConfigOptional) -> bool {
            patch
                .timeout
                .take_if(|timeout| *timeout == self.0.as_secs());
            !patch.is_empty()
        }
    }

    impl Baseline<Config, ConfigOptional> for Object {
        fn trim(&self, patch: &mut ConfigOptional) -> bool {
            patch.timeout.take_if(|timeout| *timeout == self.0);
            !patch.is_empty()
        }
    }

    // Neither baseline knows the flattened field, so it counts as an update, and `retain`
    // returns `true`.
    let mut update = patch(Some(1), 0);
    assert!(update.retain(&Subject(Duration::from_secs(1))));
    assert_eq!(update.timeout, None);
    let mut update = patch(Some(1), 0);
    assert!(update.retain(&Object(1)));
    assert_eq!(update.timeout, None);
}

#[test]
fn the_function_restricts_no_other_operation() {
    // `Raw` does not implement `PartialEq`, so an object cannot be compared with another
    // object.
    struct Raw(u64);

    #[optionized]
    struct Timeout {
        #[optionize(as = Raw, with(
            from = |raw| Duration::from_secs(raw.0),
            eq = |after, raw| after.as_secs() == raw.0,
        ))]
        after: Duration,
    }

    let mut subject = TimeoutOptional {
        after: Some(Raw(1)),
    }
    .upgrade()
    .unwrap();
    subject.load(TimeoutOptional {
        after: Some(Raw(2)),
    });
    assert_eq!(subject.after, Duration::from_secs(2));
    // It can still be compared with the subject, because that uses the function in
    // `with(eq = ...)`.
    let mut same = TimeoutOptional {
        after: Some(Raw(2)),
    };
    assert!(!same.retain(&subject));
    assert!(same.after.is_none());
}
