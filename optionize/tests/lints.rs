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
