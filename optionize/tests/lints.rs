//! Tests that the generated code respects the lint levels in the crate of the user.

// With `forbid`, an `allow` for one of these lints in the generated code is an error. They are
// lints of clippy, so only clippy can check this, and not the compiler.
#[forbid(
    clippy::all,
    clippy::expect_used,
    clippy::init_numbered_fields,
    clippy::type_complexity,
    clippy::unwrap_used,
    unused
)]
mod forbidden {
    use optionize::optionized;

    #[optionized]
    #[derive(Debug, PartialEq)]
    pub struct Child(pub u32, #[optionize(default)] pub String);

    #[optionized]
    #[derive(Debug, PartialEq)]
    pub struct Parent(#[optionize(nest)] pub Child, pub u32);
}

#[test]
fn generated_code_compiles_where_lints_are_forbidden() {
    use optionize::Upgrade;

    let parent = forbidden::ParentOptional(Some(forbidden::ChildOptional(Some(1), None)), Some(2));
    assert_eq!(
        parent.upgrade().unwrap(),
        forbidden::Parent(forbidden::Child(1, String::new()), 2)
    );
}

// The macro moves the functions in the options out of the struct. The lint levels of the struct
// and of the field must still apply to them.
#[deny(clippy::needless_return, non_snake_case, unused_must_use)]
#[allow(clippy::let_and_return, clippy::no_effect)]
mod levels {
    use optionize::optionized;

    fn parse(value: u8) -> Result<u32, std::fmt::Error> {
        Ok(value.into())
    }

    #[optionized]
    #[optionize(default = { parse(1); return OnStruct::default(); })]
    #[allow(clippy::needless_return, non_snake_case, unused_must_use)]
    #[derive(Debug, Default, PartialEq)]
    pub struct OnStruct {
        #[optionize(default = { parse(1); let Value = 5; return Value; })]
        pub value: u32,
        pub other: u32,
    }

    #[optionized]
    #[derive(Debug, PartialEq)]
    pub struct OnFields {
        #[allow(clippy::needless_return, non_snake_case, unused_must_use)]
        #[optionize(default(|_| { parse(1); let Value = 5; return Value; }))]
        pub value: u32,
        #[allow(clippy::needless_return, non_snake_case, unused_must_use)]
        #[optionize(as = u8, with(
            try_from = |raw| { parse(raw); let Raw = raw; return parse(Raw); },
            into = |value: u32| { parse(1); let Value = value; return Value as u8; },
            eq = |value, raw| { parse(1); let Raw = *raw; return u32::from(Raw) == *value; },
        ))]
        pub converted: u32,
    }
}

#[test]
fn functions_follow_the_lint_levels_next_to_them() {
    use optionize::{Downgrade, Retain, Upgrade};

    let patch = levels::OnStructOptional {
        value: None,
        other: None,
    };
    assert_eq!(
        patch.upgrade().unwrap(),
        levels::OnStruct { value: 5, other: 0 }
    );

    let patch = levels::OnFieldsOptional {
        value: None,
        converted: Some(3),
    };
    let baseline = patch.upgrade().unwrap();
    assert_eq!(baseline.value, 5);
    let mut patch = levels::OnFields { ..baseline }.downgrade();
    assert_eq!(patch.converted, Some(3));
    assert!(!patch.retain(&levels::OnFields {
        value: 5,
        converted: 3,
    }));
}
