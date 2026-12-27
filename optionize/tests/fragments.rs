//! Structs that a `macro_rules!` generates from the fragments that it is given.

use optionize::{Downgrade, Load, Upgrade, optionized};

#[rustfmt::skip]
macro_rules! scaled {
    ($name:ident, $value:ty, $raw:ty, $default:path) => {
        #[optionized]
        #[derive(Debug, PartialEq)]
        struct $name {
            #[optionize(default = $default)]
            named: $value,
            #[optionize(as = $raw, with(
                from = |raw: $raw| <$value>::from(raw) * 3,
                into = |value: $value| (value / 3) as $raw,
            ))]
            converted: $value,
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

    scaled.load(patch(4));
    assert_eq!(scaled.converted, 12);
    assert_eq!(scaled.downgrade().converted, Some(4));
}
