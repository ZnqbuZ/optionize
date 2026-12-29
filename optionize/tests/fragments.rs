//! Structs that a `macro_rules!` generates from the fragments that it is given.

use optionize::{Downgrade, Load, Retain, Upgrade, optionized};

#[rustfmt::skip]
macro_rules! scaled {
    ($Name:ident, $Value:ty, $Raw:ty, $default:path) => {
        #[optionized]
        #[derive(Debug, PartialEq)]
        struct $Name {
            #[optionize(default($default))]
            named: $Value,
            #[optionize(as = $Raw, with(
                from = |raw: $Raw| <$Value>::from(raw) * 3,
                into = |value: $Value| (value / 3) as $Raw,
                eq = |value, raw| *value == <$Value>::from(*raw) * 3,
            ))]
            converted: $Value,
        }
    };
}

fn seven<Object>(_: &Object) -> u32 {
    7
}

scaled!(Scaled, u32, u8, seven);

#[test]
fn functions_and_their_types_may_be_fragments() {
    let patch = |converted| ScaledOptional {
        named: None,
        converted: Some(converted),
    };
    let mut scaled = patch(5).upgrade().unwrap();
    assert_eq!(
        scaled,
        Scaled {
            named: 7,
            converted: 15,
        }
    );
    assert!(!patch(5).retain(&scaled));

    scaled.load(patch(4));
    assert_eq!(scaled.converted, 12);
    assert_eq!(scaled.downgrade().converted, Some(4));
}

const fn pick(double: bool) -> fn(u8) -> u32 {
    if double {
        |raw| u32::from(raw) * 2
    } else {
        |raw| u32::from(raw)
    }
}

macro_rules! three {
    () => {
        |_| 3
    };
}

macro_rules! defaults {
    ($Name:ident, $default:expr, $value:expr) => {
        #[optionized]
        #[derive(Debug, PartialEq)]
        struct $Name {
            #[optionize(default($default))]
            fragment: u32,
            #[optionize(default(three!()))]
            expanded: u32,
            #[optionize(default({ three!() }))]
            block: u32,
            #[optionize(default(move |_| 3))]
            moved: u32,
            #[optionize(default = $value)]
            value: u32,
            #[optionize(as = u8, with(from = pick(true), into = |value| value as u8))]
            called: u32,
        }
    };
}

defaults!(Defaults, |_| 3, 1 + 2);

/// `default(...)` accepts any expression that is a function of the right type, not only a path
/// or a closure.
#[test]
fn functions_may_be_any_expression() {
    let patch = DefaultsOptional {
        fragment: None,
        expanded: None,
        block: None,
        moved: None,
        value: None,
        called: Some(5),
    };
    let expected = Defaults {
        fragment: 3,
        expanded: 3,
        block: 3,
        moved: 3,
        value: 3,
        called: 10,
    };
    assert_eq!(patch.upgrade().unwrap(), expected);
}
