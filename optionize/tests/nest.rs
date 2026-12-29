//! `nest` without a type. The macro then uses the struct on the other side of the mapping that
//! the nested struct belongs to.

use optionize::{Downgrade, Load, Merge, Retain, TryLoad, Upgrade, optionized};

mod model {
    use optionize::optionized;

    #[optionized]
    #[derive(Debug, Clone, PartialEq)]
    pub struct Endpoint<'a, Port> {
        pub host: &'a str,
        pub port: Port,
    }
}

#[optionized]
#[derive(Debug, Clone, PartialEq)]
struct Cluster<'a, Port> {
    #[optionize(nest)]
    primary: model::Endpoint<'a, Port>,
    #[optionize(flatten, nest)]
    fallback: model::Endpoint<'a, Port>,
}

#[test]
fn paths_and_generic_arguments_are_kept() {
    let host = String::from("localhost");
    let endpoint = |port| model::Endpoint { host: &host, port };
    let mut subject = Cluster {
        primary: endpoint(1_u16),
        fallback: endpoint(2),
    };
    let mut patch = subject.clone().downgrade();
    patch.merge(ClusterOptional {
        primary: Some(model::EndpointOptional {
            host: None,
            port: Some(3),
        }),
        fallback: model::EndpointOptional {
            host: None,
            port: None,
        },
    });
    assert!(patch.retain(&subject));
    subject.load(patch);
    assert_eq!(subject.primary, endpoint(3));
    let patch = subject.clone().downgrade();
    assert_eq!(patch.upgrade().unwrap(), subject);
}

#[optionized]
#[optionize(name = "&{}Raw")]
#[derive(Debug, PartialEq)]
struct Leaf {
    #[optionize(as = String, with(try_from = |raw: &String| raw.parse::<u16>()))]
    value: u16,
}

#[optionized]
#[optionize(name = "&{}Raw")]
#[derive(Debug, PartialEq)]
struct Tree {
    #[optionize(nest)]
    leaf: Leaf,
}

#[test]
fn borrowed_structs_nest_borrowed_objects() {
    let mut raw = TreeRaw {
        leaf: Some(LeafRaw {
            value: Some("x".into()),
        }),
    };
    assert!((&raw).upgrade().is_err());
    raw.leaf = Some(LeafRaw {
        value: Some("7".into()),
    });
    let tree = Tree {
        leaf: Leaf { value: 7 },
    };
    assert_eq!((&raw).upgrade().unwrap(), tree);
}

macro_rules! parents {
    ($($Name:ident => $Child:ty),+) => {$(
        #[optionized]
        struct $Name {
            #[optionize(nest)]
            child: $Child,
        }
    )+};
}

#[optionized]
struct Child {
    value: u32,
}

parents! { Parent => Child }

#[test]
fn types_forwarded_through_a_macro_are_named() {
    let parent = ParentOptional {
        child: Some(ChildOptional { value: Some(1) }),
    };
    assert_eq!(parent.upgrade().unwrap().child.value, 1);
}

mod wire {
    use optionize::optionized;

    #[optionized]
    #[optionize(name = "EndpointPatch", attrs(derive(Debug, Clone, PartialEq)))]
    #[derive(Debug, Clone, PartialEq)]
    pub struct Endpoint<Port> {
        pub port: Port,
    }
}

type Maybe<Value> = Option<Value>;
type Address = wire::Endpoint<u16>;

/// The parent finds the objects although they are not imported and have other names than its
/// own object would suggest, and although the types of its fields are aliases.
#[test]
fn the_nested_type_declares_its_object() {
    #[optionized]
    #[derive(Debug, Clone, PartialEq)]
    struct Service {
        #[optionize(nest)]
        address: Address,
        #[optionize(nest)]
        fallback: Maybe<Address>,
    }

    let mut service = Service {
        address: wire::Endpoint { port: 1 },
        fallback: None,
    };
    service
        .try_load(ServiceOptional {
            address: Some(wire::EndpointPatch { port: None }),
            fallback: Some(Some(wire::EndpointPatch { port: Some(2) })),
        })
        .unwrap();
    assert_eq!(service.address.port, 1);
    assert_eq!(service.fallback, Some(wire::Endpoint { port: 2 }));
}

/// With `object = ...`, `nest` needs no type either.
#[test]
fn existing_objects_need_no_type() {
    #[derive(Debug, PartialEq)]
    struct ServicePatch<Port> {
        address: Option<wire::EndpointPatch<Port>>,
    }

    #[optionized]
    #[optionize(object = ServicePatch::<Port>)]
    struct Service<Port> {
        #[optionize(nest)]
        address: wire::Endpoint<Port>,
    }

    let mut service = Service {
        address: wire::Endpoint { port: 1_u16 },
    };
    service.load(ServicePatch {
        address: Some(wire::EndpointPatch { port: Some(2) }),
    });
    assert_eq!(service.address.port, 2);
}

/// With `subject = ...`, the annotated struct is the object, and `nest` finds the subject that
/// the nested object declares.
#[test]
fn external_subjects_need_no_type() {
    mod external {
        #[derive(Debug, PartialEq)]
        pub struct Endpoint {
            pub port: u16,
        }
        #[derive(Debug, PartialEq)]
        pub struct Service {
            pub address: Endpoint,
            pub fallback: Endpoint,
        }
    }

    #[optionized]
    #[optionize(subject = external::Endpoint)]
    struct Endpoint {
        port: Option<u16>,
    }
    #[optionized]
    #[optionize(subject = external::Service)]
    struct Service {
        #[optionize(nest)]
        address: Option<Endpoint>,
        #[optionize(flatten, nest)]
        fallback: Endpoint,
    }

    let mut service = external::Service {
        address: external::Endpoint { port: 1 },
        fallback: external::Endpoint { port: 2 },
    };
    service.load(Service {
        address: Some(Endpoint { port: Some(3) }),
        fallback: Endpoint { port: None },
    });
    assert_eq!(service.address.port, 3);
    assert_eq!(service.fallback.port, 2);
}

/// The nested objects are generated, but the parent is not annotated, so its patch is declared
/// with `subject = ...`.
#[test]
fn generated_objects_know_their_subject() {
    #[derive(Debug, PartialEq)]
    struct Service {
        address: Address,
        fallback: Option<Address>,
        backup: Address,
    }

    #[optionized]
    #[optionize(subject = Service)]
    struct ServicePatch {
        #[optionize(nest)]
        address: Option<wire::EndpointPatch<u16>>,
        #[optionize(nest)]
        fallback: Option<Option<wire::EndpointPatch<u16>>>,
        #[optionize(flatten, nest)]
        backup: wire::EndpointPatch<u16>,
    }

    let patch = |port| wire::EndpointPatch { port };
    let mut service = ServicePatch {
        address: Some(patch(Some(1))),
        fallback: Some(None),
        backup: patch(Some(2)),
    }
    .upgrade()
    .unwrap();
    service
        .try_load(ServicePatch {
            address: None,
            fallback: Some(Some(patch(Some(3)))),
            backup: patch(None),
        })
        .unwrap();
    assert_eq!(
        service,
        Service {
            address: wire::Endpoint { port: 1 },
            fallback: Some(wire::Endpoint { port: 3 }),
            backup: wire::Endpoint { port: 2 },
        }
    );
}

/// `attrs` adds a second `#[optionized]`, so the generated object is itself a subject. What `nest`
/// finds then depends on the parent.
#[test]
fn a_struct_can_be_a_subject_and_an_object() {
    #[optionized]
    #[optionize(attrs(derive(Debug, PartialEq), optionized))]
    #[derive(Debug, PartialEq)]
    struct Child {
        port: u16,
    }
    #[derive(Debug, PartialEq)]
    struct Parent {
        child: Child,
    }

    #[optionized]
    #[optionize(subject = Parent)]
    struct Patch {
        #[optionize(nest)]
        child: Option<ChildOptional>,
    }
    let child = ChildOptional { port: Some(1) };
    assert_eq!(
        Patch { child: Some(child) }.upgrade().unwrap().child,
        Child { port: 1 }
    );

    #[optionized]
    struct Draft {
        #[optionize(nest)]
        child: ChildOptional,
    }
    let child = ChildOptionalOptional {
        port: Some(Some(2)),
    };
    assert_eq!(
        DraftOptional { child: Some(child) }
            .upgrade()
            .unwrap()
            .child,
        ChildOptional { port: Some(2) }
    );
}

/// `attrs` adds a second `#[optionized]` to an object, which gives it a second subject. `nest`
/// finds the subject of the last `#[optionized]`.
#[test]
fn an_object_can_have_two_subjects() {
    #[derive(Debug, PartialEq)]
    struct Second {
        port: u16,
    }
    #[optionized]
    #[optionize(attrs(optionized, optionize(subject = Second)))]
    #[derive(Debug, PartialEq)]
    struct First {
        port: u16,
    }
    // The same for an object that is not generated.
    #[optionized]
    #[optionize(subject = First, attrs(.., optionized, optionize(subject = Second)))]
    struct Patch {
        port: Option<u16>,
    }
    let generated = || FirstOptional { port: Some(1) };
    assert_eq!(generated().upgrade::<First>().unwrap(), First { port: 1 });
    assert_eq!(generated().upgrade::<Second>().unwrap(), Second { port: 1 });
    let declared = || Patch { port: Some(2) };
    assert_eq!(declared().upgrade::<First>().unwrap(), First { port: 2 });
    assert_eq!(declared().upgrade::<Second>().unwrap(), Second { port: 2 });

    #[derive(Debug, PartialEq)]
    struct Parent {
        first: First,
        generated: Second,
        declared: Second,
    }
    #[optionized]
    #[optionize(subject = Parent)]
    struct ParentPatch {
        #[optionize(nest = First)]
        first: Option<FirstOptional>,
        #[optionize(nest)]
        generated: Option<FirstOptional>,
        #[optionize(nest)]
        declared: Option<Patch>,
    }
    let parent = ParentPatch {
        first: Some(generated()),
        generated: Some(generated()),
        declared: Some(declared()),
    };
    assert_eq!(
        parent.upgrade().unwrap(),
        Parent {
            first: First { port: 1 },
            generated: Second { port: 1 },
            declared: Second { port: 2 },
        }
    );
}
