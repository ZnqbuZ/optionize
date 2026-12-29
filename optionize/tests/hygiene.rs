use optionize::{Downgrade, Retain, Upgrade};

mod models {
    use optionize::optionized;

    #[optionized]
    pub struct LifetimeNames<'v, 'v0> {
        first: &'v str,
        second: &'v0 str,
    }

    impl<'v, 'v0> LifetimeNames<'v, 'v0> {
        pub fn new(first: &'v str, second: &'v0 str) -> Self {
            Self { first, second }
        }

        pub fn values(&self) -> (&'v str, &'v0 str) {
            (self.first, self.second)
        }
    }
}

#[test]
fn generated_lifetimes_avoid_type_parameter_names() {
    let first = String::from("first local borrow");
    let second = String::from("second local borrow");
    let baseline = models::LifetimeNames::new(&first, &second);
    let mut patch = models::LifetimeNames::new(&first, &second).downgrade();
    assert!(!patch.retain(&baseline));
    assert_eq!(baseline.values(), (first.as_str(), second.as_str()));

    let patch = models::LifetimeNames::new(&first, &second).downgrade();
    patch.validate().unwrap();
    assert_eq!(
        patch.upgrade().unwrap().values(),
        (first.as_str(), second.as_str())
    );
}

#[test]
fn generated_lifetimes_avoid_field_and_where_clause_binders() {
    use optionize::{Patch, optionized};

    #[optionized]
    #[optionize(partial, marked)]
    struct CallbackConfig<Callback>
    where
        Callback: for<'s> Fn(&'s str),
    {
        #[optionize(skip)]
        first: for<'v> fn(&'v str),
        #[optionize(skip)]
        second: Callback,
        value: u32,
    }

    fn assert_first(value: &str) {
        assert_eq!(value, "first");
    }

    fn assert_second(value: &str) {
        assert_eq!(value, "second");
    }

    let first = String::from("first");
    let second = String::from("second");
    let mut baseline = CallbackConfig {
        first: assert_first,
        second: assert_second,
        value: 1,
    };

    let mut patch = CallbackConfig {
        first: assert_second,
        second: assert_second,
        value: 2,
    }
    .downgrade();
    assert!(patch.retain(&baseline));
    patch.patch(&mut baseline);
    assert_eq!(baseline.value, 2);
    (baseline.first)(&first);
    (baseline.second)(&second);
}

pub mod helper_names {
    use optionize::optionized;

    #[optionized]
    #[optionize(name = "__NamedOptionizeStaged")]
    pub struct Named {
        pub value: u32,
    }

    #[derive(PartialEq)]
    pub struct __FieldTypeOptionizeStaged {
        pub value: u32,
    }

    #[optionized]
    pub struct Generic<
        __GenericOptionizeStaged,
        __GenericOptionizeStaged0,
        __GenericOptionizeStaged1,
    > {
        pub first: __GenericOptionizeStaged,
        pub second: __GenericOptionizeStaged0,
        pub third: __GenericOptionizeStaged1,
    }

    #[optionized]
    pub struct FieldType {
        pub value: __FieldTypeOptionizeStaged,
    }

    pub struct __ReverseOptionizeStaged {
        pub value: u32,
    }

    #[optionized]
    #[optionize(subject = "__ReverseOptionizeStaged")]
    pub struct Reverse {
        pub value: Option<u32>,
    }

    pub mod string_object {
        use optionize::optionized;

        pub struct __SubjectOptionizeStaged {
            pub value: Option<u32>,
        }

        #[optionized]
        #[optionize(object = "__SubjectOptionizeStaged")]
        pub struct Subject {
            pub value: u32,
        }
    }
}

#[test]
fn generated_names_avoid_object_generic_and_field_type_names() {
    use helper_names::*;

    let baseline = Named { value: 1 };
    let mut patch = Named { value: 1 }.downgrade::<__NamedOptionizeStaged>();
    assert!(!patch.retain(&baseline));

    let baseline = Generic {
        first: 3_u32,
        second: "borrowed",
        third: false,
    };
    let mut patch = Generic {
        first: 3_u32,
        second: "borrowed",
        third: false,
    }
    .downgrade();
    assert!(!patch.retain(&baseline));

    let baseline = FieldType {
        value: __FieldTypeOptionizeStaged { value: 4 },
    };
    let mut patch = FieldType {
        value: __FieldTypeOptionizeStaged { value: 4 },
    }
    .downgrade();
    assert!(!patch.retain(&baseline));
}

#[test]
fn generated_names_avoid_paths_in_attribute_strings() {
    let baseline = helper_names::__ReverseOptionizeStaged { value: 5 };
    let mut patch = helper_names::Reverse { value: Some(5) };
    assert!(!patch.retain(&baseline));

    let baseline = helper_names::string_object::Subject { value: 6 };
    let mut patch = helper_names::string_object::__SubjectOptionizeStaged { value: Some(6) };
    assert!(!patch.retain(&baseline));
}

#[test]
fn raw_field_names_preserve_renamed_mappings() {
    use optionize::{Patch, optionized};
    use optionize_test_models as models;

    #[optionized]
    struct RawSubject {
        #[optionize(name = "{}_value")]
        r#type: u32,
    }

    #[optionized]
    #[optionize(subject = models::NestedSubject)]
    struct RawPatch {
        #[optionize(name = "value")]
        r#type: Option<u32>,
    }

    let patch = RawSubject { r#type: 7 }.downgrade();
    assert_eq!(patch.type_value, Some(7));
    let subject = patch.upgrade().unwrap();
    assert_eq!(subject.r#type, 7);
    assert!(!subject.downgrade().retain(&RawSubject { r#type: 7 }));

    let mut subject = models::NestedSubject { value: 8 };
    let mut patch = RawPatch { r#type: Some(8) };
    assert!(!patch.retain(&subject));
    assert!(patch.r#type.is_none());
    patch.r#type = Some(9);
    patch.patch(&mut subject);
    assert_eq!(subject.value, 9);

    let patch = subject.downgrade::<RawPatch>();
    assert_eq!(patch.r#type, Some(9));
    assert_eq!(patch.upgrade().unwrap().value, 9);
}

#[test]
fn generated_names_avoid_those_in_functions() {
    use optionize::optionized;

    struct _Subject;
    impl _Subject {
        const PORT: u16 = 80;
    }

    struct _Object;
    impl _Object {
        const OFFSET: u32 = 1;
    }

    #[optionized]
    struct Config {
        #[optionize(default = _Subject::PORT)]
        port: u16,
        #[optionize(as = u32, with(
            from = |value| u64::from(value - _Object::OFFSET),
            into = |value| value as u32 + _Object::OFFSET,
        ))]
        size: u64,
    }

    let patch = ConfigOptional {
        port: None,
        size: Some(8),
    };
    let config = patch.upgrade().unwrap();
    assert_eq!((config.port, config.size), (80, 7));
    assert_eq!(config.downgrade().size, Some(8));
}

#[test]
fn generated_names_avoid_those_in_templates() {
    use optionize::optionized;

    #[optionized]
    #[optionize(name = "_Subject")]
    struct Child {
        port: u16,
    }

    #[optionized]
    struct Subject {
        #[optionize(nest = "_{}")]
        child: Child,
        #[optionize(nest = "_{}", default(|_| Child { port: 1 }))]
        other: Child,
    }

    let patch = Subject {
        child: Child { port: 80 },
        other: Child { port: 81 },
    }
    .downgrade();
    patch.validate().unwrap();
    let config = patch.upgrade().unwrap();
    assert_eq!((config.child.port, config.other.port), (80, 81));
}

/// Every type has the methods of the trait `Anything`, and they take `self`. In
/// `errors.push(error)`, the compiler would prefer this `push` to the one of `Vec`, which takes
/// `&mut self`. So generated code has to call such methods by their path.
#[test]
fn generated_calls_avoid_methods_of_traits_in_scope() {
    use optionize::{TryLoad, optionized};

    #[expect(dead_code)]
    trait Anything: Sized {
        fn push<Value>(self, _: Value) {}
        fn extend<Values>(self, _: Values) {}
        fn missing<Field>(self, _: Field) {}
        fn converted<Field, Value>(self, _: Field, _: Value) {}
        fn nested<Field, Value>(self, _: Field, _: Value) {}
        fn finish(self) {}
    }
    impl<Any> Anything for Any {}

    #[optionized]
    struct Child {
        #[optionize(as = i64, with(try_from, into = i64::from))]
        small: u8,
    }
    #[optionized]
    struct Parent {
        #[optionize(nest)]
        child: Child,
        port: u16,
    }

    let patch = || ParentOptional {
        child: Some(ChildOptional { small: Some(300) }),
        port: None,
    };
    assert_eq!(patch().validate().unwrap_err().len(), 1);
    let mut parent = Parent {
        child: Child { small: 1 },
        port: 2,
    };
    assert_eq!(parent.try_load(patch()).unwrap_err().len(), 1);
    assert_eq!((parent.child.small, parent.port), (1, 2));
}
