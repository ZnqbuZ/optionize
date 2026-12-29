//! Calls of `upgrade`, `validate`, and `downgrade` that name the type on the other side of the
//! mapping, or let the compiler infer it.

use optionize::{Downgrade, Upgrade, optionized};

mod model {
    #[derive(Debug, Clone, PartialEq)]
    pub struct Config<Value> {
        pub value: Value,
    }
}

#[optionized]
#[optionize(subject = model::Config::<Value>)]
#[derive(Debug, PartialEq)]
struct Patch<Value> {
    value: Option<Value>,
}

#[optionized]
#[optionize(subject = model::Config::<Value>)]
#[derive(Debug, PartialEq)]
struct Preset<Value> {
    #[optionize(flatten)]
    value: Value,
}

#[optionized]
#[derive(Debug, PartialEq)]
struct Single<'s> {
    name: &'s str,
}

struct Shared {
    value: Option<u32>,
}

#[optionized]
#[optionize(object = Shared)]
#[derive(Debug, PartialEq)]
struct Strict {
    value: u32,
}

#[optionized]
#[optionize(object = Shared)]
#[derive(Debug, PartialEq)]
struct Lenient {
    #[optionize(default)]
    value: u32,
}

#[test]
fn downgrading_names_one_of_several_objects() {
    let config = model::Config { value: 7 };
    assert_eq!(
        config.clone().downgrade::<Patch<_>>(),
        Patch { value: Some(7) }
    );
    assert_eq!(
        config.clone().downgrade::<Preset<u8>>(),
        Preset { value: 7 }
    );
    let preset: Preset<_> = config.downgrade();
    assert_eq!(preset.value, 7);
}

#[test]
fn upgrading_names_one_of_several_subjects() {
    let shared = Shared { value: None };
    assert!(shared.validate::<Strict>().is_err());
    shared.validate::<Lenient>().unwrap();
    assert_eq!(shared.upgrade::<Lenient>().unwrap(), Lenient { value: 0 });

    let strict: Strict = Shared { value: Some(7) }.upgrade().unwrap();
    assert_eq!(strict.value, 7);
}

#[test]
fn a_single_target_is_inferred() {
    let name = String::from("node");
    let single = Single { name: &name };
    let patch = single.downgrade();
    assert_eq!(patch.name, Some("node"));
    patch.validate().unwrap();
    let single = patch.upgrade().unwrap();
    assert_eq!(single.name, "node");
}

#[test]
fn methods_are_functions_for_the_chosen_target() {
    let configs = || [1, 2].map(|value| model::Config { value });
    let patches = configs().map(Downgrade::downgrade::<Patch<_>>);
    assert_eq!(patches[1].value, Some(2));
    let patches = configs().map(model::Config::downgrade::<Patch<_>>);
    assert_eq!(patches[1].value, Some(2));

    let singles = [Single { name: "node" }].map(Single::downgrade);
    assert_eq!(singles[0].name, Some("node"));

    let shared = || [Shared { value: Some(1) }];
    let strict = shared().map(Shared::upgrade::<Strict>);
    assert_eq!(strict[0].as_ref().unwrap().value, 1);
    let function = Shared::upgrade as fn(_) -> Result<Lenient, _>;
    assert_eq!(shared().map(function)[0].as_ref().unwrap().value, 1);
}

#[test]
fn generic_code_names_its_parameters() {
    fn round_trip<Subject, Object>(subject: Subject) -> Option<Subject>
    where
        Subject: Downgrade<Object>,
        Object: Upgrade<Subject>,
    {
        let object = subject.downgrade::<Object>();
        object.validate().ok()?;
        object.upgrade().ok()
    }

    let config = round_trip::<_, Patch<_>>(model::Config { value: 7 });
    assert_eq!(config.unwrap().value, 7);
}
