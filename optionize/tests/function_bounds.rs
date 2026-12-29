//! Functions in options that need bounds which the struct does not have. They are written in a
//! `where` clause in front of the function, and only apply to the operations that call it.

use std::fmt::Display;
use std::marker::PhantomData;
use std::str::FromStr;

use optionize::{Downgrade, Load, Merge, Patch, Retain, TryLoad, TryPatch, Upgrade, optionized};
use optionize_test_models as models;

trait Initial {
    const INITIAL: Self;
}

impl Initial for u32 {
    const INITIAL: Self = 7;
}

/// A type that implements none of the traits that the functions need.
#[derive(Debug, Clone, PartialEq)]
struct Opaque;

mod defaults {
    use super::*;

    #[optionized]
    #[optionize(default(where First: Initial, Second: Initial |_| Pair {
        first: First::INITIAL,
        second: Second::INITIAL,
        last: Vec::new(),
    }))]
    #[derive(Debug, PartialEq)]
    struct Pair<First, Second> {
        first: First,
        second: Second,
        #[optionize(default(
            where First: Clone + Initial,
            |object| object.first.iter().cloned().chain([First::INITIAL]).collect(),
        ))]
        last: Vec<First>,
    }

    #[test]
    fn only_upgrading_needs_what_the_defaults_do() {
        let patch = PairOptional {
            first: Some(1),
            second: None,
            last: None,
        };
        let expected = Pair {
            first: 1,
            second: 7,
            last: vec![1, 7],
        };
        assert_eq!(patch.upgrade().unwrap(), expected);

        let pair = || Pair {
            first: Opaque,
            second: Opaque,
            last: Vec::new(),
        };
        let mut subject = pair();
        let mut patch = pair().downgrade();
        assert!(!patch.retain(&subject));
        patch.merge(pair().downgrade());
        subject.load(patch);
        assert_eq!(subject, pair());
    }
}

mod conversions {
    use super::*;

    #[optionized]
    #[derive(Debug, PartialEq)]
    struct Text<Value> {
        #[optionize(as = String, with(
            try_from(where Value: FromStr, Value::Err: std::error::Error + Send + Sync + 'static, |raw| raw.parse::<Value>()),
            into(where Value: Display |value| value.to_string()),
            eq(where Value: Display |value, raw| value.to_string() == *raw),
        ))]
        value: Value,
        #[optionize(flatten)]
        kind: PhantomData<Value>,
    }

    fn text<Value>(value: Value) -> Text<Value> {
        Text {
            value,
            kind: PhantomData,
        }
    }

    fn patch<Value>(value: Option<&str>) -> TextOptional<Value> {
        TextOptional {
            value: value.map(String::from),
            kind: PhantomData,
        }
    }

    #[test]
    fn functions_can_be_generic() {
        let mut current = text(80);
        let mut patch = text(81).downgrade::<TextOptional<_>>();
        assert_eq!(patch.value.as_deref(), Some("81"));
        assert!(patch.retain(&current));
        current.try_load(patch).unwrap();
        assert!(!current.downgrade().retain(&text(81)));
        assert!(self::patch::<u16>(Some("x")).upgrade().is_err());
    }

    /// An operation requires the bounds of the function that it calls, but not those of the
    /// other functions.
    #[test]
    fn every_operation_needs_what_its_own_function_does() {
        #[derive(Debug)]
        struct Shown;

        impl Display for Shown {
            fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("shown")
            }
        }

        let mut shown = text(Shown).downgrade();
        assert!(!shown.retain(&text(Shown)));

        #[derive(Debug, PartialEq)]
        struct Parsed(String);

        impl FromStr for Parsed {
            type Err = std::convert::Infallible;

            fn from_str(raw: &str) -> Result<Self, Self::Err> {
                Ok(Self(raw.into()))
            }
        }

        let mut parsed = patch::<Parsed>(Some("a")).upgrade().unwrap();
        patch(Some("b")).try_patch(&mut parsed).unwrap();
        assert_eq!(parsed.value, Parsed("b".into()));

        let mut opaque = patch::<Opaque>(None);
        opaque.merge(patch(Some("c")));
        assert_eq!(opaque.value.as_deref(), Some("c"));
    }

    #[test]
    fn objects_of_external_subjects_have_them_too() {
        #[optionized]
        #[optionize(subject = models::DurationSubject)]
        struct Seconds<Value> {
            #[optionize(as = std::time::Duration, with(
                into(where Value: Into<u64> |seconds| std::time::Duration::from_secs(seconds.into())),
                from(where Value: From<u64>, |timeout| Value::from(timeout.as_secs())),
                eq(where Value: Copy + Into<u64>, |seconds, timeout| (*seconds).into() == timeout.as_secs()),
            ))]
            timeout: Option<Value>,
        }

        let mut subject = Seconds {
            timeout: Some(3u32),
        }
        .upgrade()
        .unwrap();
        Seconds { timeout: Some(4u8) }.patch(&mut subject);
        assert!(
            !Seconds {
                timeout: Some(4u16)
            }
            .retain(&subject)
        );
        assert_eq!(subject.downgrade::<Seconds<u64>>().timeout, Some(4));
    }

    #[test]
    fn borrowed_objects_have_them_too() {
        #[optionized]
        #[optionize(name = "&{}Raw")]
        #[derive(Debug, PartialEq)]
        struct Name<Value> {
            #[optionize(as = String, with(
                from(where Value: for<'r> From<&'r str> |raw: &String| raw.as_str().into()),
            ))]
            value: Value,
            #[optionize(flatten)]
            kind: PhantomData<Value>,
        }

        let raw = NameRaw::<Box<str>> {
            value: Some("a".into()),
            kind: PhantomData,
        };
        assert_eq!(raw.upgrade::<Name<_>>().unwrap().value, "a".into());
        assert_eq!(raw.value.as_deref(), Some("a"));
    }
}

fn initial<Object, Value: Initial>(_: &Object) -> Value {
    Value::INITIAL
}

/// There is no token between the bounds and the function. The macro has to find the beginning
/// of the function, whatever kind of expression it is.
#[test]
fn any_expression_can_follow_the_clause() {
    macro_rules! mapping {
        ($Value:ident: $Bound:path, $function:expr) => {
            #[optionized]
            struct Forms<$Value> {
                #[optionize(default(where $Value: $Bound initial))]
                path: $Value,
                #[optionize(default(where $Value: $Bound, initial::<_, $Value>))]
                turbofish: $Value,
                #[optionize(default(where $Value: $Bound, self::initial::<_, $Value>))]
                qualified: $Value,
                #[optionize(default(where $Value: $Bound, <$Value as Constant>::constant))]
                associated: $Value,
                #[optionize(default(where $Value: $Bound, (|_| $Value::INITIAL)))]
                parentheses: $Value,
                #[optionize(default(where $Value: $Bound { |_| $Value::INITIAL }))]
                block: $Value,
                #[optionize(default(where $Value: $Bound move |_| $Value::INITIAL))]
                moved: $Value,
                #[optionize(default(where $Value: $Bound, $function))]
                fragment: $Value,
                #[optionize(default(where |_| Vec::new()))]
                nothing: Vec<$Value>,
                #[optionize(default(|_| Vec::new()))]
                without: Vec<$Value>,
            }
        };
    }

    trait Constant: Initial {
        fn constant<Object>(_: &Object) -> Self;
    }

    impl<Value: Initial> Constant for Value {
        fn constant<Object>(_: &Object) -> Self {
            Self::INITIAL
        }
    }

    mapping!(Value: Initial, |_| Value::INITIAL);

    let forms = FormsOptional::<u32> {
        path: None,
        turbofish: None,
        qualified: None,
        associated: None,
        parentheses: None,
        block: None,
        moved: None,
        fragment: None,
        nothing: None,
        without: None,
    }
    .upgrade()
    .unwrap();
    let values = [
        forms.path,
        forms.turbofish,
        forms.qualified,
        forms.associated,
        forms.parentheses,
        forms.block,
        forms.moved,
        forms.fragment,
    ];
    assert_eq!(values, [7; 8]);
    assert!(forms.nothing.is_empty() && forms.without.is_empty());
}
