//! Fields that convert into the subject but not back, such as raw input that is
//! parsed and never written.

use core::net::SocketAddr;
use core::time::Duration;

use optionize::{Load, Merge, Patch, Retain, TryLoad, Upgrade, optionized};
use optionize_test_models as models;

#[optionized]
#[derive(Debug, PartialEq)]
struct Endpoint {
    name: String,
    #[optionize(as = String, with(try_from = |raw: String| raw.parse::<SocketAddr>()))]
    address: SocketAddr,
}

#[optionized]
#[derive(Debug, PartialEq)]
struct Cluster {
    #[optionize(nest = EndpointOptional)]
    primary: Endpoint,
    #[optionize(flatten, nest = EndpointOptional)]
    fallback: Endpoint,
}

fn raw(name: &str, address: &str) -> EndpointOptional {
    EndpointOptional {
        name: Some(name.into()),
        address: Some(address.into()),
    }
}

fn endpoint(name: &str, address: &str) -> Endpoint {
    Endpoint {
        name: name.into(),
        address: address.parse().unwrap(),
    }
}

#[test]
fn objects_merge_patch_and_upgrade_without_a_conversion_back() {
    let mut patch = raw("a", "nowhere");
    patch.merge(EndpointOptional {
        name: None,
        address: Some("127.0.0.1:1".into()),
    });
    let mut subject = patch.upgrade().unwrap();
    assert_eq!(subject, endpoint("a", "127.0.0.1:1"));

    assert!(subject.try_load(raw("b", "nowhere")).is_err());
    assert_eq!(subject.name, "a");
    subject.try_load(raw("b", "127.0.0.1:2")).unwrap();
    assert_eq!(subject, endpoint("b", "127.0.0.1:2"));
}

#[test]
fn parents_of_one_way_objects_keep_every_other_operation() {
    let mut patch = ClusterOptional {
        primary: Some(raw("a", "127.0.0.1:1")),
        fallback: raw("b", "127.0.0.1:2"),
    };
    patch.merge(ClusterOptional {
        primary: None,
        fallback: raw("c", "127.0.0.1:3"),
    });
    patch.validate().unwrap();
    let mut subject = patch.upgrade().unwrap();
    assert_eq!(subject.primary, endpoint("a", "127.0.0.1:1"));
    assert_eq!(subject.fallback, endpoint("c", "127.0.0.1:3"));

    let mut patch = ClusterOptional {
        primary: Some(EndpointOptional {
            name: Some("a".into()),
            address: None,
        }),
        fallback: raw("d", "127.0.0.1:4"),
    };
    assert!(patch.retain(&subject));
    assert!(patch.primary.is_none());
    subject.try_load(patch).unwrap();
    assert_eq!(subject.fallback, endpoint("d", "127.0.0.1:4"));
}

#[test]
fn infallible_one_way_conversions_still_patch_infallibly() {
    #[optionized]
    struct Timeout {
        #[optionize(as = u64, with(from = Duration::from_secs))]
        after: Duration,
    }

    fn infallible<Object: Patch<Subject>, Subject>() {}
    infallible::<TimeoutOptional, Timeout>();
    let mut subject = TimeoutOptional { after: Some(1) }.upgrade().unwrap();
    subject.load(TimeoutOptional { after: Some(2) });
    assert_eq!(subject.after, Duration::from_secs(2));
}

#[test]
fn external_subjects_and_borrowed_objects_convert_one_way() {
    #[optionized]
    #[optionize(subject = models::DurationSubject)]
    struct SecondsPatch {
        #[optionize(as = Duration, with(into = Duration::from_secs))]
        timeout: Option<u64>,
    }

    let mut subject = SecondsPatch { timeout: Some(3) }.upgrade().unwrap();
    subject.load(SecondsPatch { timeout: Some(4) });
    assert_eq!(subject.timeout, Duration::from_secs(4));

    #[optionized]
    #[optionize(name = "&{}Raw")]
    struct Port {
        #[optionize(as = String, with(try_from = |raw: &String| raw.parse::<u16>()))]
        number: u16,
    }

    let raw = PortRaw {
        number: Some("80".into()),
    };
    assert_eq!((&raw).upgrade().unwrap().number, 80);
}
