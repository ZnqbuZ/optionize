//! Fields whose types differ only in their lifetimes.
//!
//! The compiler ignores lifetimes when it looks for the bound that applies to a type, so
//! ordinary bounds on such fields would be ambiguous. The macro must avoid that without forcing
//! the lifetimes to be the same. To check this, each test returns the field with the longer
//! lifetime from the scope of the shorter one.

use optionize::{
    Downgrade, Error, ErrorKind, Load, Merge, Retain, TryLoad, TryPatch, Upgrade, optionized,
};
use std::borrow::Cow;
use std::num::ParseIntError;

#[optionized]
#[derive(Debug, PartialEq, Clone, Default)]
pub struct Child<'a> {
    pub name: &'a str,
}

#[test]
fn nested_objects() {
    #[optionized]
    struct Parent<'a, 'b> {
        #[optionize(nest)]
        first: Child<'a>,
        #[optionize(nest)]
        second: Child<'b>,
        #[optionize(nest, flatten)]
        third: Child<'a>,
        #[optionize(nest, flatten)]
        fourth: Child<'b>,
    }
    fn parent<'a, 'b>(first: &'a str, second: &'b str) -> Parent<'a, 'b> {
        Parent {
            first: Child { name: first },
            second: Child { name: second },
            third: Child { name: first },
            fourth: Child { name: second },
        }
    }

    let first = String::from("first");
    let (loaded, upgraded) = {
        let second = String::from("second");
        let mut patch = parent("old", &second).downgrade();
        patch.merge(parent(&first, &second).downgrade());

        let mut current = parent("old", &second);
        assert!(patch.retain(&current));
        assert!(patch.first.is_some() && patch.second.is_none());
        current.load(patch);
        assert!(!parent(&first, &second).downgrade().retain(&current));
        assert!(
            !parent(&first, &second)
                .downgrade()
                .retain(&current.downgrade())
        );

        let mut current = parent("old", "old");
        let patch = parent(&first, &second).downgrade::<ParentOptional>();
        assert!(patch.validate().is_ok());
        current.try_load(patch).unwrap();
        let upgraded = parent(&first, &second).downgrade().upgrade().unwrap();
        assert_eq!(upgraded.second, current.second);
        assert_eq!(upgraded.fourth, current.fourth);
        (current.first, upgraded.third)
    };
    assert_eq!((loaded.name, upgraded.name), ("first", "first"));
}

#[test]
fn optional_nested_objects() {
    #[optionized]
    struct Parent<'a, 'b> {
        #[optionize(nest)]
        first: Option<Child<'a>>,
        #[optionize(nest)]
        second: Option<Child<'b>>,
    }

    let first = String::from("first");
    let created = {
        let second = String::from("second");
        let full = || Parent {
            first: Some(Child { name: &first }),
            second: Some(Child { name: &second }),
        };
        let mut current = Parent {
            first: None,
            second: None,
        };
        let incomplete = ParentOptional {
            first: Some(Some(ChildOptional { name: None })),
            second: Some(Some(ChildOptional { name: None })),
        };
        assert_eq!(current.try_load(incomplete).unwrap_err().len(), 2);
        assert!(full().downgrade().retain(&current));
        current.try_load(full().downgrade()).unwrap();
        assert!(!full().downgrade().retain(&current));
        assert_eq!(current.second, full().second);
        current.first
    };
    assert_eq!(created, Some(Child { name: "first" }));
}

#[test]
fn nested_objects_with_static_lifetimes_and_aliases() {
    type Other<'a> = Child<'a>;
    type Fixed = Child<'static>;

    #[optionized]
    struct Parent<'a, 'b> {
        #[optionize(nest)]
        first: Child<'static>,
        #[optionize(nest)]
        second: Child<'a>,
        #[optionize(nest)]
        third: Other<'b>,
        #[optionize(nest)]
        fourth: Fixed,
    }

    let local = String::from("local");
    let parent = || Parent {
        first: Child { name: "first" },
        second: Child { name: &local },
        third: Child { name: &local },
        fourth: Child { name: "fourth" },
    };
    let mut current = parent();
    assert!(!parent().downgrade().retain(&current));
    current.load(parent().downgrade());
    let upgraded = parent().downgrade().upgrade().unwrap();
    let fixed: (Child<'static>, Child<'static>) = (current.first, upgraded.fourth);
    assert_eq!((fixed.0.name, fixed.1.name), ("first", "fourth"));
}

// The generated bounds must be about exactly these lifetimes. Bounds for every lifetime would
// require `Value: 'static`, and could not express that `'b` outlives `'a`.
#[optionized]
#[derive(Debug, PartialEq)]
struct Bounded<'a, 'b: 'a, Value: 'a> {
    name: &'a &'b str,
    #[optionize(flatten)]
    value: Value,
}

#[test]
fn nested_objects_with_related_and_generic_parameters() {
    #[optionized]
    struct Parent<'a, 'b, 'c: 'a + 'b, Value: 'a + 'b> {
        #[optionize(nest)]
        first: Bounded<'a, 'c, Value>,
        #[optionize(nest)]
        second: Bounded<'b, 'c, Value>,
    }
    fn bounded<'a, 'c, Value: 'a>(name: &'a &'c str, value: Value) -> Bounded<'a, 'c, Value> {
        Bounded { name, value }
    }

    let (name, value) = (String::from("name"), String::from("value"));
    let first = name.as_str();
    let kept = {
        let second = name.as_str();
        let parent = || Parent {
            first: bounded(&first, value.as_str()),
            second: bounded(&second, value.as_str()),
        };
        let mut patch = parent().downgrade();
        patch.merge(parent().downgrade());
        let mut current = parent();
        assert!(!patch.retain(&current));
        current.load(parent().downgrade());
        current.try_load(parent().downgrade()).unwrap();
        assert_eq!(current.second, bounded(&second, "value"));
        parent().downgrade().upgrade().unwrap().first
    };
    assert_eq!(kept, bounded(&first, "value"));
}

#[derive(Debug, PartialEq, Clone, Default)]
pub struct Name<'a>(&'a str);

impl<'a> From<&'a str> for Name<'a> {
    fn from(name: &'a str) -> Self {
        Self(name)
    }
}

impl<'a> From<Name<'a>> for &'a str {
    fn from(name: Name<'a>) -> Self {
        name.0
    }
}

#[test]
fn converted_fields() {
    #[optionized]
    struct Parent<'a, 'b> {
        #[optionize(as = "&'a str")]
        first: Name<'a>,
        #[optionize(as = "&'b str")]
        second: Name<'b>,
    }

    let first = String::from("first");
    let kept = {
        let second = String::from("second");
        let patch = || {
            Parent {
                first: Name(&first),
                second: Name(&second),
            }
            .downgrade()
        };
        assert_eq!(patch().second, Some("second"));
        let mut current = patch().upgrade().unwrap();
        current.load(patch());
        assert_eq!(current.second, Name("second"));
        (current.first, patch().first)
    };
    assert_eq!(kept, (Name("first"), Some("first")));
}

#[derive(Debug, PartialEq)]
struct Port<'a>(&'a str, u16);

impl<'a> TryFrom<&'a str> for Port<'a> {
    type Error = ParseIntError;

    fn try_from(port: &'a str) -> Result<Self, Self::Error> {
        Ok(Self(port, port.parse()?))
    }
}

#[test]
fn fallible_and_one_way_conversions() {
    #[optionized]
    struct Parent<'a, 'b> {
        #[optionize(as = "&'a str", with(try_from))]
        first: Port<'a>,
        #[optionize(as = "&'b str", with(try_from))]
        second: Port<'b>,
        #[optionize(as = "&'a str", with(from = Name))]
        third: Name<'a>,
        #[optionize(as = "&'b str", with(from = Name))]
        fourth: Name<'b>,
    }

    let first = String::from("1");
    let kept = {
        let second = String::from("2");
        let patch = |second| ParentOptional {
            first: Some(first.as_str()),
            second: Some(second),
            third: Some(first.as_str()),
            fourth: Some(second),
        };
        let mut current = patch(&second).upgrade().unwrap();
        let errors = current.try_load(patch("two")).unwrap_err();
        assert!(matches!(
            &errors[..],
            [Error {
                kind: ErrorKind::Convert(_),
                ..
            }]
        ));
        assert_eq!(current.second, Port("2", 2));
        current.try_load(patch(&second)).unwrap();
        assert_eq!(current.fourth, Name("2"));
        (current.first, current.third)
    };
    assert_eq!(kept, (Port("1", 1), Name("1")));
}

#[test]
fn defaults() {
    #[optionized]
    #[optionize(marked)]
    #[derive(Debug, PartialEq)]
    struct Parent<'a, 'b, 'c, 'd> {
        #[optionize(default)]
        first: &'a str,
        #[optionize(default)]
        second: &'b str,
        #[optionize(skip)]
        third: Name<'c>,
        #[optionize(skip)]
        fourth: Name<'d>,
    }

    let first = String::from("first");
    let kept = {
        let second = String::from("second");
        let patch = ParentOptional {
            first: Some(first.as_str()),
            second: Some(second.as_str()),
            _marker: Default::default(),
        };
        let parent = patch.upgrade().unwrap();
        assert_eq!((parent.second, parent.fourth), ("second", Name("")));
        parent.first
    };
    assert_eq!(kept, "first");
    let patch = ParentOptional {
        first: None,
        second: None,
        _marker: Default::default(),
    };
    assert_eq!(patch.upgrade().unwrap().first, "");
}

#[test]
fn borrowed_objects() {
    #[optionized]
    #[optionize(name = "&{}Raw")]
    #[derive(Debug, PartialEq, Clone)]
    struct Leaf<'a> {
        name: Cow<'a, str>,
    }

    #[optionized]
    #[optionize(name = "&{}Raw")]
    #[derive(Debug, PartialEq, Clone)]
    struct Parent<'a, 'b> {
        first: Cow<'a, str>,
        second: Cow<'b, str>,
        #[optionize(as = "&'a str")]
        third: Name<'a>,
        #[optionize(as = "&'b str")]
        fourth: Name<'b>,
        #[optionize(nest)]
        fifth: Leaf<'a>,
        #[optionize(nest)]
        sixth: Leaf<'b>,
    }

    let first = String::from("first");
    let kept = {
        let second = String::from("second");
        let parent = Parent {
            first: Cow::Borrowed(&first),
            second: Cow::Borrowed(&second),
            third: Name(&first),
            fourth: Name(&second),
            fifth: Leaf {
                name: Cow::Borrowed(&first),
            },
            sixth: Leaf {
                name: Cow::Borrowed(&second),
            },
        };
        let raw = parent.clone().downgrade::<ParentRaw<'_, '_>>();
        let mut current = (&raw).upgrade().unwrap();
        assert_eq!(current, parent);
        current.load(&raw);
        (&raw).try_patch(&mut current).unwrap();
        assert_eq!(current, parent);
        (current.first, current.third, current.fifth)
    };
    assert_eq!(kept.0, "first");
    assert_eq!((kept.1, kept.2.name.as_ref()), (Name("first"), "first"));
}

#[test]
fn existing_objects_and_subjects() {
    mod existing {
        pub struct ParentPatch<'a, 'b> {
            pub first: Option<super::ChildOptional<'a>>,
            pub second: Option<super::ChildOptional<'b>>,
        }

        pub struct Parent<'a, 'b> {
            pub first: super::Child<'a>,
            pub second: super::Child<'b>,
        }
    }

    #[optionized]
    #[optionize(object = "existing::ParentPatch<'a, 'b>")]
    struct Local<'a, 'b> {
        #[optionize(nest = "ChildOptional<'a>")]
        first: Child<'a>,
        #[optionize(nest = "ChildOptional<'b>")]
        second: Child<'b>,
    }

    #[optionized]
    #[optionize(subject = "existing::Parent<'a, 'b>")]
    struct LocalPatch<'a, 'b> {
        #[optionize(nest = "Child<'a>")]
        first: Option<ChildOptional<'a>>,
        #[optionize(nest = "Child<'b>")]
        second: Option<ChildOptional<'b>>,
    }

    let first = String::from("first");
    let kept = {
        let second = String::from("second");
        let local = || Local {
            first: Child { name: &first },
            second: Child { name: &second },
        };
        let mut patch = local().downgrade::<existing::ParentPatch<'_, '_>>();
        assert!(!patch.retain(&local()));
        let mut current = local();
        current.load(local().downgrade());
        assert_eq!(current.second.name, "second");

        let patch = || LocalPatch {
            first: local().downgrade().first,
            second: local().downgrade().second,
        };
        let mut subject = patch().upgrade().unwrap();
        subject.load(patch());
        assert!(!patch().retain(&subject));
        assert_eq!(subject.second.name, "second");
        (current.first, subject.first)
    };
    assert_eq!((kept.0.name, kept.1.name), ("first", "first"));
}
