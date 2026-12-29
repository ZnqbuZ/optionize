//! Mappings generated in a Rust 2021 crate that denies lints on generated code.

use core::marker::PhantomData;

use optionize::{Downgrade, Load, Merge, Retain, TryLoad, Upgrade};
use optionize_test_downstream::external::{Peer, WirePatch};
use optionize_test_downstream::{
    Config, ConfigOptional, Endpoint, EndpointOptional, Interval, IntervalOptional, Limits,
    LimitsOptional, Pair, PairOptional, PeerPatch, Seconds, ServiceOptional, Snapshot,
    SnapshotOptional, Wire,
};

fn endpoint(port: u16) -> Endpoint {
    Endpoint {
        host: "localhost".into(),
        port,
    }
}

fn config() -> Config<'static, u8> {
    Config {
        name: "node",
        label: None,
        verbose: false,
        endpoint: endpoint(80),
        fallback: endpoint(81),
        timeout: Seconds(5),
        retries: 1,
        data: 7,
    }
}

#[test]
fn generated_mappings_run_every_operation() {
    let mut patch = ConfigOptional {
        name: Some("node"),
        label: Some(Some("edge".into())),
        verbose: true,
        endpoint: Some(EndpointOptional {
            host: None,
            port: Some(80),
        }),
        fallback: EndpointOptional {
            host: None,
            port: Some(82),
        },
        timeout: Some(9),
        retries: None,
        _marker: PhantomData,
    };
    assert!(patch.retain(&config()));
    assert_eq!(patch.name, None);
    assert_eq!(patch.endpoint, None);
    assert_eq!(patch.label, Some(Some("edge".into())));

    patch.merge(ConfigOptional {
        name: Some("edge"),
        label: None,
        verbose: true,
        endpoint: None,
        fallback: EndpointOptional {
            host: None,
            port: None,
        },
        timeout: None,
        retries: Some(2),
        _marker: PhantomData,
    });
    let mut config = config();
    config.load(patch);
    assert_eq!(config.name, "edge");
    assert_eq!(config.label.as_deref(), Some("edge"));
    assert!(config.verbose);
    assert_eq!(config.fallback, endpoint(82));
    assert_eq!(config.timeout, Seconds(9));
    assert_eq!(config.retries, 2);

    let mut patch = config.downgrade::<ConfigOptional<u8>>();
    patch.retries = None;
    let config = patch.upgrade().unwrap();
    assert_eq!(config.retries, 3);
    assert_eq!(config.data, 0);
    assert_eq!(config.timeout, Seconds(9));
}

#[test]
fn conversion_functions_run_in_both_directions() {
    let patch = Interval {
        every: core::time::Duration::from_secs(2),
    }
    .downgrade();
    assert_eq!(patch, IntervalOptional { every: Some(2) });
    let interval = patch.upgrade().unwrap();
    assert_eq!(interval.every.as_secs(), 2);
}

#[test]
fn fields_may_have_names_that_are_keywords_in_a_later_edition() {
    let mut snapshot = Snapshot {
        r#gen: 1,
        r#async: 2,
    };
    snapshot.load(SnapshotOptional {
        r#gen: Some(3),
        r#try: None,
    });
    let mut patch = snapshot.downgrade();
    assert_eq!(
        patch,
        SnapshotOptional {
            r#gen: Some(3),
            r#try: Some(2),
        }
    );
    patch.r#gen = None;
    assert_eq!(patch.upgrade().unwrap_err()[0].field.to_string(), "`gen`");
}

#[test]
fn struct_defaults_fill_missing_fields() {
    let limits = LimitsOptional {
        connections: None,
        retries: None,
    }
    .upgrade()
    .unwrap();
    assert_eq!(
        limits,
        Limits {
            connections: 64,
            retries: 3,
            burst: 8,
        }
    );
}

#[test]
fn optional_children_and_one_way_conversions_run_every_operation() {
    let patch = |endpoint, timeout| ServiceOptional {
        endpoint,
        limits: Some(LimitsOptional {
            connections: Some(1),
            retries: None,
        }),
        timeout,
    };
    let mut service = patch(Some(None), Some(2)).upgrade().unwrap();
    assert_eq!(service.endpoint, None);
    assert_eq!(service.limits.burst, 8);

    let incomplete = EndpointOptional {
        host: None,
        port: Some(80),
    };
    assert!(
        service
            .try_load(patch(Some(Some(incomplete)), Some(9)))
            .is_err()
    );
    assert_eq!(service.timeout.as_secs(), 2);
    let complete = || EndpointOptional {
        host: Some("localhost".into()),
        port: Some(80),
    };
    service
        .try_load(patch(Some(Some(complete())), Some(3)))
        .unwrap();
    assert_eq!(service.endpoint, Some(endpoint(80)));
    assert!(!patch(Some(Some(complete())), Some(3)).retain(&service));
}

#[test]
fn tuple_and_external_mappings_run_every_operation() {
    let pair = PairOptional(Some(1), Some("one".into())).upgrade().unwrap();
    assert_eq!(pair, Pair(1, "one".into()));
    assert!(PairOptional(None, None).validate().is_err());

    let mut peer = Peer {
        address: "localhost".into(),
        weight: Some(1),
    };
    let mut patch = PeerPatch {
        host: Some("localhost".into()),
        weight: Some(None),
    };
    assert!(patch.retain(&peer));
    assert_eq!(patch.host, None);
    peer.load(patch);
    assert_eq!(peer.weight, None);
    let patch = peer.downgrade::<PeerPatch>();
    let peer = patch.upgrade().unwrap();
    assert_eq!(peer.address, "localhost");

    let patch = Wire { value: 4 }.downgrade::<WirePatch>();
    assert_eq!(patch.value, Some(4));
    let wire = patch.upgrade().unwrap();
    assert_eq!(wire, Wire { value: 4 });
}
