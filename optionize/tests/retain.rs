#![deny(unused_lifetimes)]

use core::marker::PhantomData;

use optionize::{
    Baseline, Comparable, Downgrade, Load, Merge, Patch, Retain, TryPatch, Upgrade, optionized,
};
use optionize_test_models as models;

#[optionized]
#[derive(Debug)]
struct Values {
    enabled: bool,
    count: u32,
    label: String,
    items: Vec<u32>,
    optional: Option<u32>,
}

#[derive(Debug, PartialEq)]
struct NoClone(u32);

#[derive(Debug)]
struct NoEq(u32);

#[optionized]
#[derive(Debug)]
struct Uncomparable {
    value: NoEq,
}

#[optionized]
#[derive(Debug)]
struct Generic<Value> {
    value: Value,
}

// Neither of the nested subjects implements `PartialEq`, which is not required either.
#[optionized]
#[derive(Debug)]
struct Inner {
    value: u32,
    label: String,
}

#[optionized]
#[derive(Debug)]
struct Outer {
    #[optionize(nest = InnerOptional)]
    nested: Inner,
    #[optionize(flatten, nest = InnerOptional)]
    flattened: Inner,
}

#[optionized]
#[derive(Debug)]
struct Flattened {
    #[optionize(flatten)]
    value: u32,
    #[optionize(flatten)]
    optional: Option<u32>,
}

#[optionized]
#[optionize(partial, marked)]
#[derive(Debug)]
struct Marked<Value> {
    value: u32,
    #[optionize(skip)]
    ignored: Value,
}

#[optionized]
#[optionize(partial)]
#[derive(Debug)]
struct Tuple(#[optionize(skip)] NoEq, u32, Option<u32>);

#[optionized]
#[derive(Debug)]
struct Unit;

#[optionized]
#[optionize(subject = models::Subject)]
#[derive(Debug)]
struct ForeignSubjectPatch {
    #[optionize(name = "enabled")]
    active: Option<bool>,
    count: Option<u32>,
    label: Option<String>,
    optional: Option<Option<u32>>,
}

#[optionized]
#[optionize(subject = models::NestedSubject)]
#[derive(Debug)]
struct ForeignNestedPatch {
    value: Option<u32>,
}

#[optionized]
#[optionize(subject = models::ContainerSubject)]
#[derive(Debug)]
struct ForeignContainerPatch {
    #[optionize(nest = models::NestedSubject)]
    nested: Option<ForeignNestedPatch>,
    #[optionize(flatten, nest = models::NestedSubject)]
    flattened: ForeignNestedPatch,
}

#[optionized]
#[derive(Debug)]
struct Borrowed<'s> {
    value: &'s str,
}

#[optionized]
#[derive(Debug)]
struct BorrowedContainer<'s> {
    #[optionize(nest = BorrowedOptional::<'s>)]
    nested: Borrowed<'s>,
}

#[optionized]
#[derive(Debug)]
struct UncomparableContainer {
    #[optionize(nest = UncomparableOptional)]
    nested: Uncomparable,
    #[optionize(flatten, nest = UncomparableOptional)]
    flattened: Uncomparable,
}

// A baseline that has nothing to do with the macro. It knows two of the fields, by other names.
struct RenamedBaseline {
    active: Option<bool>,
    title: Option<String>,
}

impl Baseline<Values, ValuesOptional> for RenamedBaseline {
    fn trim(&self, patch: &mut ValuesOptional) -> bool {
        patch
            .enabled
            .take_if(|enabled| self.active == Some(*enabled));
        patch
            .label
            .take_if(|label| self.title.as_ref() == Some(label));
        !patch.is_empty()
    }
}

fn retain_generic<Subject, Patch, Current>(patch: &mut Patch, baseline: &Current) -> bool
where
    Patch: Retain<Subject>,
    Current: Baseline<Subject, Patch::Object>,
{
    patch.retain(baseline)
}

fn empty_inner() -> InnerOptional {
    InnerOptional {
        value: None,
        label: None,
    }
}

#[test]
fn retain_removes_equal_false_zero_empty_and_clear_values() {
    let baseline = Values {
        enabled: false,
        count: 0,
        label: String::new(),
        items: Vec::new(),
        optional: None,
    };
    let mut patch = ValuesOptional {
        enabled: Some(false),
        count: Some(0),
        label: Some(String::new()),
        items: Some(Vec::new()),
        optional: Some(None),
    };

    assert!(!patch.retain(&baseline));
    assert!(patch.enabled.is_none());
    assert!(patch.count.is_none());
    assert!(patch.label.is_none());
    assert!(patch.items.is_none());
    assert!(patch.optional.is_none());
}

#[test]
fn retain_preserves_changed_false_zero_empty_and_clear_values() {
    let baseline = Values {
        enabled: true,
        count: 1,
        label: String::from("old"),
        items: vec![1],
        optional: Some(7),
    };
    let mut patch = ValuesOptional {
        enabled: Some(false),
        count: Some(0),
        label: Some(String::new()),
        items: Some(Vec::new()),
        optional: Some(None),
    };

    assert!(patch.retain(&baseline));
    assert_eq!(patch.enabled, Some(false));
    assert_eq!(patch.count, Some(0));
    assert_eq!(patch.label.as_deref(), Some(""));
    assert_eq!(patch.items.as_deref(), Some([].as_slice()));
    assert_eq!(patch.optional, Some(None));
}

#[test]
fn retain_preserves_unknown_fields_and_explicit_clears() {
    let baseline = ValuesOptional {
        enabled: Some(false),
        count: None,
        label: Some(String::new()),
        items: None,
        optional: None,
    };
    let mut patch = ValuesOptional {
        enabled: Some(false),
        count: Some(0),
        label: Some(String::new()),
        items: None,
        optional: Some(None),
    };

    assert!(patch.retain(&baseline));
    assert_eq!(patch.enabled, None);
    assert_eq!(patch.count, Some(0));
    assert_eq!(patch.label, None);
    assert_eq!(patch.items, None);
    assert_eq!(patch.optional, Some(None));

    let known_clear = ValuesOptional {
        enabled: None,
        count: Some(0),
        label: None,
        items: None,
        optional: Some(None),
    };
    assert!(!patch.retain(&known_clear));
    assert_eq!(patch.count, None);
    assert_eq!(patch.optional, None);
}

#[test]
fn partial_operations_accept_concrete_and_generic_non_equality_types() {
    let patch = Uncomparable { value: NoEq(1) }.downgrade();
    patch.validate().unwrap();
    let mut subject = patch.upgrade().unwrap();
    subject.load(UncomparableOptional {
        value: Some(NoEq(2)),
    });
    assert_eq!(subject.value.0, 2);

    let patch = Generic { value: NoEq(3) }.downgrade();
    patch.validate().unwrap();
    let mut subject = patch.upgrade().unwrap();
    subject.load(GenericOptional {
        value: Some(NoEq(4)),
    });
    assert_eq!(subject.value.0, 4);
}

#[test]
fn retain_accepts_full_and_partial_baselines_without_clone() {
    let baseline = Generic { value: NoClone(5) };
    let mut patch = GenericOptional {
        value: Some(NoClone(5)),
    };
    assert!(!retain_generic(&mut patch, &baseline));
    assert_eq!(patch.value, None);
    assert_eq!(baseline.value, NoClone(5));

    let baseline = GenericOptional { value: None };
    let mut patch = GenericOptional {
        value: Some(NoClone(0)),
    };
    assert!(retain_generic(&mut patch, &baseline));
    assert_eq!(patch.value, Some(NoClone(0)));
}

#[test]
fn retain_reaches_optional_and_flattened_descendants() {
    #[optionized]
    #[derive(Debug)]
    struct Root {
        #[optionize(nest = OuterOptional)]
        outer: Outer,
    }

    let inner = |value, label: &str| Inner {
        value,
        label: label.into(),
    };
    let full = || Root {
        outer: Outer {
            nested: inner(1, "nested"),
            flattened: inner(2, "flattened"),
        },
    };
    let all = || full().downgrade();
    assert!(!all().retain(&full()));
    assert!(!all().retain(&all()));

    // If a single value differs somewhere in the nested objects, only this value remains in the
    // patch.
    let changes: [fn(&mut OuterOptional); 4] = [
        |outer| outer.nested.get_or_insert_with(empty_inner).value = Some(9),
        |outer| outer.nested.get_or_insert_with(empty_inner).label = Some("new".into()),
        |outer| outer.flattened.value = Some(9),
        |outer| outer.flattened.label = Some("new".into()),
    ];
    for change in changes {
        let mut expected = OuterOptional {
            nested: None,
            flattened: empty_inner(),
        };
        change(&mut expected);
        let (mut left, mut right) = (all(), all());
        change(left.outer.as_mut().unwrap());
        change(right.outer.as_mut().unwrap());
        assert!(left.retain(&full()));
        assert!(right.retain(&all()));
        assert_eq!(
            format!("{:?}", left.outer),
            format!("{:?}", Some(&expected))
        );
        assert_eq!(
            format!("{:?}", right.outer),
            format!("{:?}", Some(&expected))
        );
    }

    // If a nested object is missing in the baseline, the baseline does not know its values, so
    // the patch keeps all of them.
    let mut patch = all();
    assert!(patch.retain(&RootOptional { outer: None }));
    assert_eq!(format!("{patch:?}"), format!("{:?}", all()));
    assert!(patch.retain(&RootOptional {
        outer: Some(OuterOptional {
            nested: None,
            flattened: InnerOptional {
                value: Some(2),
                label: None,
            },
        }),
    }));
    let outer = patch.outer.unwrap();
    assert_eq!(
        format!("{:?}", outer.nested),
        format!("{:?}", all().outer.unwrap().nested)
    );
    assert_eq!(outer.flattened.value, None);
    assert_eq!(outer.flattened.label.as_deref(), Some("flattened"));
}

#[test]
fn retain_recurses_without_whole_subject_equality() {
    let baseline = Outer {
        nested: Inner {
            value: 1,
            label: String::from("same"),
        },
        flattened: Inner {
            value: 2,
            label: String::from("same"),
        },
    };
    let mut patch = OuterOptional {
        nested: Some(InnerOptional {
            value: Some(1),
            label: None,
        }),
        flattened: InnerOptional {
            value: Some(2),
            label: Some(String::from("same")),
        },
    };

    assert!(!patch.retain(&baseline));
    assert!(patch.nested.is_none());
    assert_eq!(patch.flattened.value, None);
    assert_eq!(patch.flattened.label, None);
}

#[test]
fn retain_preserves_empty_nested_patches_against_unknown_baselines() {
    let baseline = OuterOptional {
        nested: None,
        flattened: empty_inner(),
    };
    let mut patch = OuterOptional {
        nested: Some(empty_inner()),
        flattened: empty_inner(),
    };

    assert!(patch.retain(&baseline));
    let nested = patch.nested.as_ref().unwrap();
    assert_eq!(nested.value, None);
    assert_eq!(nested.label, None);

    let known = OuterOptional {
        nested: Some(empty_inner()),
        flattened: empty_inner(),
    };
    assert!(!patch.retain(&known));
    assert!(patch.nested.is_none());
}

#[test]
fn retain_removes_only_known_equal_fields_in_nested_patches() {
    let baseline = OuterOptional {
        nested: Some(InnerOptional {
            value: Some(1),
            label: None,
        }),
        flattened: InnerOptional {
            value: None,
            label: Some(String::from("same")),
        },
    };
    let mut patch = OuterOptional {
        nested: Some(InnerOptional {
            value: Some(1),
            label: Some(String::new()),
        }),
        flattened: InnerOptional {
            value: Some(0),
            label: Some(String::from("same")),
        },
    };

    assert!(patch.retain(&baseline));
    let nested = patch.nested.as_ref().unwrap();
    assert_eq!(nested.value, None);
    assert_eq!(nested.label.as_deref(), Some(""));
    assert_eq!(patch.flattened.value, Some(0));
    assert_eq!(patch.flattened.label, None);
}

#[test]
fn retain_preserves_flattened_values_and_reports_changes() {
    let baseline = Flattened {
        value: 0,
        optional: None,
    };
    let mut equal = FlattenedOptional {
        value: 0,
        optional: None,
    };
    assert!(!equal.retain(&baseline));
    assert_eq!(equal.value, 0);
    assert_eq!(equal.optional, None);

    let mut changed = FlattenedOptional {
        value: 1,
        optional: None,
    };
    assert!(changed.retain(&baseline));
    assert_eq!(changed.value, 1);
}

#[test]
fn retain_preserves_flattened_fields_missing_from_independent_baselines() {
    #[optionized]
    struct Config {
        #[optionize(flatten)]
        count: u32,
        #[optionize(flatten, nest = InnerOptional)]
        nested: Inner,
    }

    struct Current {
        count: Option<u32>,
        nested: Option<Inner>,
    }

    impl Baseline<Config, ConfigOptional> for Current {
        fn trim(&self, patch: &mut ConfigOptional) -> bool {
            let count = self.count != Some(patch.count);
            let nested = &mut patch.nested;
            count | self.nested.as_ref().is_none_or(|it| it.trim(nested))
        }
    }

    // The baseline does not know the flattened field. Its value must count as an update, even
    // if it is a value such as 0.
    let mut patch = ConfigOptional {
        count: 0,
        nested: empty_inner(),
    };
    assert!(patch.retain(&Current {
        count: Some(0),
        nested: None,
    }));
    assert_eq!(patch.count, 0);
    assert_eq!(patch.nested.value, None);
    assert_eq!(patch.nested.label, None);

    patch.nested.value = Some(0);
    patch.nested.label = Some(String::new());
    assert!(patch.retain(&Current {
        count: None,
        nested: Some(Inner {
            value: 0,
            label: String::new(),
        }),
    }));
    assert_eq!(patch.count, 0);
    assert_eq!(patch.nested.value, None);
    assert_eq!(patch.nested.label, None);
}

#[test]
fn retain_uses_partial_equality_for_non_reflexive_values() {
    #[optionized]
    struct Measurement {
        value: f64,
        #[optionize(flatten)]
        flattened: f64,
    }

    let baseline = Measurement {
        value: f64::NAN,
        flattened: 0.0,
    };
    let mut patch = MeasurementOptional {
        value: Some(f64::NAN),
        flattened: -0.0,
    };
    assert!(patch.retain(&baseline));
    assert!(patch.value.unwrap().is_nan());
    assert!(patch.flattened.is_sign_negative());

    patch.value = None;
    assert!(!patch.retain(&baseline));
    patch.flattened = f64::NAN;
    assert!(patch.retain(&baseline));
    assert!(patch.flattened.is_nan());
}

#[test]
fn retain_ignores_skipped_fields_markers_and_empty_shapes() {
    let baseline = Marked {
        value: 1,
        ignored: NoEq(2),
    };
    let mut patch = MarkedOptional::<NoEq> {
        value: Some(1),
        _marker: PhantomData,
    };
    assert!(!patch.retain(&baseline));
    assert_eq!(patch.value, None);
    assert_eq!(baseline.ignored.0, 2);

    let baseline = Tuple(NoEq(3), 0, None);
    let mut patch = TupleOptional(Some(0), Some(None));
    assert!(!patch.retain(&baseline));
    assert_eq!(patch.0, None);
    assert_eq!(patch.1, None);
    assert_eq!(baseline.0.0, 3);

    let mut patch = UnitOptional;
    assert!(!patch.retain(&Unit));
    assert!(!patch.retain(&UnitOptional));
}

#[test]
fn retain_accepts_external_subjects_without_wrappers() {
    let baseline = models::Subject {
        enabled: false,
        count: 0,
        label: String::new(),
        optional: None,
    };
    let mut patch = ForeignSubjectPatch {
        active: Some(false),
        count: Some(0),
        label: Some(String::new()),
        optional: Some(None),
    };

    assert!(!retain_generic(&mut patch, &baseline));
    assert_eq!(patch.active, None);
    assert_eq!(patch.count, None);
    assert_eq!(patch.label, None);
    assert_eq!(patch.optional, None);

    let baseline = ForeignSubjectPatch {
        active: None,
        count: None,
        label: None,
        optional: None,
    };
    patch.optional = Some(None);
    assert!(patch.retain(&baseline));
    assert_eq!(patch.optional, Some(None));
}

#[test]
fn retain_infers_local_objects_for_external_nested_subjects() {
    let baseline = models::ContainerSubject {
        nested: models::NestedSubject { value: 1 },
        flattened: models::NestedSubject { value: 2 },
    };
    let mut patch = ForeignContainerPatch {
        nested: Some(ForeignNestedPatch { value: Some(1) }),
        flattened: ForeignNestedPatch { value: Some(2) },
    };

    assert!(!patch.retain(&baseline));
    assert!(patch.nested.is_none());
    assert_eq!(patch.flattened.value, None);
}

#[test]
fn retain_compares_borrowed_values_with_the_subject_and_the_object() {
    let text = String::from("borrowed");
    let patch = || BorrowedOptional { value: Some(&text) };
    assert!(!patch().retain(&Borrowed { value: &text }));
    assert!(!patch().retain(&patch()));
    assert!(patch().retain(&Borrowed { value: "other" }));
}

#[test]
fn partial_operations_accept_nested_objects_without_subject_baselines() {
    struct Child {
        value: u32,
    }

    struct ChildPatch {
        value: Option<u32>,
    }

    impl Downgrade<ChildPatch> for Child {
        fn downgrade<_Object>(self) -> ChildPatch {
            ChildPatch {
                value: Some(self.value),
            }
        }
    }

    impl Merge<Child> for ChildPatch {
        fn is_empty(&self) -> bool {
            self.value.is_none()
        }

        fn merge(&mut self, other: Self) {
            if other.value.is_some() {
                self.value = other.value;
            }
        }
    }

    impl TryPatch<Child> for ChildPatch {
        type Staged = Self;
        type PatchErrors = optionize::ErrorCollection;

        fn stage(self, _: &Child) -> Result<Self, optionize::ErrorCollection> {
            Ok(self)
        }

        fn apply(staged: Self, subject: &mut Child) {
            if let Some(value) = staged.value {
                subject.value = value;
            }
        }
    }

    impl Patch<Child> for ChildPatch {
        fn patch(self, subject: &mut Child) {
            Self::apply(self, subject);
        }
    }

    // `Child` does not implement `Baseline`. This only matters if `retain` is called.
    impl Retain<Child> for ChildPatch {
        type Object = Self;

        fn retain(&mut self, baseline: &(impl Baseline<Child, Self> + ?Sized)) -> bool {
            baseline.trim(self)
        }
    }

    impl Baseline<Child, ChildPatch> for ChildPatch {
        fn trim(&self, patch: &mut ChildPatch) -> bool {
            patch.value.take_if(|value| self.value == Some(*value));
            patch.value.is_some()
        }
    }

    #[optionized]
    #[optionize(partial)]
    struct Parent {
        #[optionize(nest = ChildPatch)]
        child: Child,
    }

    let mut patch = ParentOptional {
        child: Some(ChildPatch { value: Some(1) }),
    };
    patch.merge(ParentOptional {
        child: Some(ChildPatch { value: Some(2) }),
    });

    let mut subject = Parent {
        child: Child { value: 0 },
    };
    patch.patch(&mut subject);
    assert_eq!(subject.child.value, 2);
    let mut patch = subject.downgrade();
    let baseline = ParentOptional {
        child: Some(ChildPatch { value: Some(2) }),
    };
    assert!(!patch.retain(&baseline));
    assert!(patch.child.is_none());
}

#[test]
fn retain_accepts_independent_baselines_with_renamed_and_omitted_fields() {
    let baseline = RenamedBaseline {
        active: Some(false),
        title: Some(String::from("same")),
    };
    let mut patch = ValuesOptional {
        enabled: Some(false),
        count: Some(0),
        label: Some(String::from("same")),
        items: Some(Vec::new()),
        optional: Some(None),
    };

    // The baseline can be a trait object.
    assert!(patch.retain(&baseline as &dyn Baseline<Values, ValuesOptional>));
    assert!(retain_generic(&mut patch, &baseline));
    assert_eq!(patch.enabled, None);
    assert_eq!(patch.label, None);
    assert_eq!(patch.count, Some(0));
    assert_eq!(patch.items.as_deref(), Some([].as_slice()));
    assert_eq!(patch.optional, Some(None));
    assert_eq!(baseline.active, Some(false));
    assert_eq!(baseline.title.as_deref(), Some("same"));
}

/// Another patch for the same subject, written by hand. Its `retain` moves the update into the
/// generated object and compares that. So it works with every baseline of the generated object.
#[derive(Debug, PartialEq)]
struct CountOnly(Option<u32>);

impl Retain<Values> for CountOnly {
    type Object = ValuesOptional;

    fn retain(&mut self, baseline: &(impl Baseline<Values, ValuesOptional> + ?Sized)) -> bool {
        let mut patch = ValuesOptional {
            enabled: None,
            count: self.0.take(),
            label: None,
            items: None,
            optional: None,
        };
        patch.retain(baseline);
        self.0 = patch.count;
        !self.is_empty()
    }
}

impl Baseline<Values, ValuesOptional> for CountOnly {
    fn trim(&self, patch: &mut ValuesOptional) -> bool {
        patch.count.take_if(|count| self.0 == Some(*count));
        !patch.is_empty()
    }
}

impl Merge<Values> for CountOnly {
    fn is_empty(&self) -> bool {
        self.0.is_none()
    }

    fn merge(&mut self, other: Self) {
        self.0 = other.0.or(self.0);
    }
}

impl TryPatch<Values> for CountOnly {
    type Staged = Self;
    type PatchErrors = [optionize::Error; 0];

    fn stage(self, _: &Values) -> Result<Self, Self::PatchErrors> {
        Ok(self)
    }

    fn apply(staged: Self, subject: &mut Values) {
        subject.count = staged.0.unwrap_or(subject.count);
    }
}

#[test]
fn hand_written_patches_reuse_the_baselines_of_a_generated_object() {
    let values = || Values {
        enabled: false,
        count: 1,
        label: String::new(),
        items: Vec::new(),
        optional: None,
    };
    let mut changed = CountOnly(Some(2));
    assert!(changed.retain(&values()));
    assert_eq!(changed, CountOnly(Some(2)));

    // The baselines are the subject, the generated object, a patch of the same type, and a type
    // that is neither.
    let same = || CountOnly(Some(1));
    assert!(!same().retain(&values()));
    assert!(!same().retain(&values().downgrade::<ValuesOptional>()));
    assert!(!same().retain(&same()));
    assert!(same().retain(&RenamedBaseline {
        active: None,
        title: None,
    }));

    // Also in generic code, and if the patch and the baseline are `Option`s.
    assert!(!retain_generic(&mut same(), &values()));
    assert!(!Some(same()).retain(&Some(values())));
    assert!(!Some(same()).retain(&Some(same())));
    assert!(Some(changed).retain(&Some(values())));
    assert!(Some(same()).retain(&None::<Values>));
}

#[test]
fn hand_written_patches_reuse_those_baselines_as_nested_fields() {
    #[optionized]
    #[optionize(partial)]
    struct Parent {
        #[optionize(nest = CountOnly)]
        wrapped: Values,
        #[optionize(flatten, nest = CountOnly)]
        flattened: Values,
    }

    let values = |count| Values {
        enabled: false,
        count,
        label: String::new(),
        items: Vec::new(),
        optional: None,
    };
    let parent = Parent {
        wrapped: values(1),
        flattened: values(2),
    };
    let patch = |wrapped, flattened| ParentOptional {
        wrapped: Some(CountOnly(Some(wrapped))),
        flattened: CountOnly(Some(flattened)),
    };
    for (wrapped, flattened, remains) in [(1, 2, false), (3, 2, true), (1, 3, true)] {
        let mut full = patch(wrapped, flattened);
        assert_eq!(full.retain(&parent), remains);
        assert_eq!(full.wrapped.is_some(), wrapped == 3);
        assert_eq!(full.flattened.0.is_some(), flattened == 3);
        assert_eq!(patch(wrapped, flattened).retain(&patch(1, 2)), remains);
    }
}

#[test]
fn retain_is_idempotent_and_preserves_sequential_application() {
    fn subject(count: u32, optional: Option<u32>) -> Values {
        Values {
            enabled: true,
            count,
            label: String::from("untouched"),
            items: vec![7],
            optional,
        }
    }

    fn patch(count: Option<u32>, optional: Option<Option<u32>>) -> ValuesOptional {
        ValuesOptional {
            enabled: None,
            count,
            label: None,
            items: None,
            optional,
        }
    }

    // Leaving, clearing, and setting the field are three different updates. This must also work
    // if the baseline does not know the value in the subject.
    let optional_updates = [None, Some(None), Some(Some(0)), Some(Some(1))];
    for initial_count in [0, 1] {
        for initial_optional in [None, Some(0), Some(1)] {
            for baseline_count in [None, Some(0), Some(1)] {
                for baseline_optional in optional_updates {
                    for next_count in [None, Some(0), Some(1)] {
                        for next_optional in optional_updates {
                            let baseline = patch(baseline_count, baseline_optional);
                            let mut reduced = patch(next_count, next_optional);
                            let remains = reduced.retain(&baseline);
                            let retained_fields = (reduced.count, reduced.optional);
                            assert_eq!(reduced.retain(&baseline), remains);
                            assert_eq!((reduced.count, reduced.optional), retained_fields);

                            let mut expected = subject(initial_count, initial_optional);
                            patch(baseline_count, baseline_optional).patch(&mut expected);
                            patch(next_count, next_optional).patch(&mut expected);

                            let mut actual = subject(initial_count, initial_optional);
                            baseline.patch(&mut actual);
                            reduced.patch(&mut actual);
                            assert_eq!(actual.count, expected.count);
                            assert_eq!(actual.optional, expected.optional);
                            assert_eq!(actual.enabled, expected.enabled);
                            assert_eq!(actual.label, expected.label);
                            assert_eq!(actual.items, expected.items);
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn retain_preserves_nested_application_when_redundant_patches_are_omitted() {
    #[optionized]
    #[derive(Debug, PartialEq)]
    struct Leaf {
        value: u32,
        #[optionize(flatten)]
        enabled: bool,
    }

    #[optionized]
    #[derive(Debug, PartialEq)]
    struct Branch {
        #[optionize(nest = LeafOptional)]
        nested: Leaf,
        #[optionize(flatten, nest = LeafOptional)]
        flattened: Leaf,
    }

    fn subject(value: u32, enabled: bool) -> Branch {
        Branch {
            nested: Leaf { value, enabled },
            flattened: Leaf { value, enabled },
        }
    }

    fn patch(
        nested: Option<(Option<u32>, bool)>,
        flattened: (Option<u32>, bool),
    ) -> BranchOptional {
        BranchOptional {
            nested: nested.map(|(value, enabled)| LeafOptional { value, enabled }),
            flattened: LeafOptional {
                value: flattened.0,
                enabled: flattened.1,
            },
        }
    }

    let fields = [
        (None, false),
        (None, true),
        (Some(0), false),
        (Some(0), true),
        (Some(1), false),
        (Some(1), true),
    ];
    let nested = || core::iter::once(None).chain(fields.into_iter().map(Some));

    for initial_value in [0, 1] {
        for initial_enabled in [false, true] {
            for baseline_nested in nested() {
                for baseline_flattened in fields {
                    for next_nested in nested() {
                        for next_flattened in fields {
                            let baseline = patch(baseline_nested, baseline_flattened);
                            let mut retained = patch(next_nested, next_flattened);
                            let remains = retained.retain(&baseline);
                            let fields = (
                                retained
                                    .nested
                                    .as_ref()
                                    .map(|leaf| (leaf.value, leaf.enabled)),
                                (retained.flattened.value, retained.flattened.enabled),
                            );
                            assert_eq!(retained.retain(&baseline), remains);
                            assert_eq!(retained, patch(fields.0, fields.1));

                            let mut expected = subject(initial_value, initial_enabled);
                            patch(baseline_nested, baseline_flattened).patch(&mut expected);
                            patch(next_nested, next_flattened).patch(&mut expected);

                            let mut actual = subject(initial_value, initial_enabled);
                            baseline.patch(&mut actual);
                            if remains {
                                retained.patch(&mut actual);
                            }
                            assert_eq!(actual, expected);
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn retain_accepts_nested_borrowed_fields_without_static_lifetimes() {
    let text = String::from("nested local borrow");
    let baseline = BorrowedContainer {
        nested: Borrowed { value: &text },
    };
    let mut patch = BorrowedContainerOptional {
        nested: Some(BorrowedOptional { value: Some(&text) }),
    };
    assert!(!patch.retain(&baseline));
    assert!(patch.nested.is_none());

    let other = String::from("different nested borrow");
    patch.nested = Some(BorrowedOptional {
        value: Some(&other),
    });
    assert!(patch.retain(&baseline));
    assert_eq!(
        patch.nested.as_ref().unwrap().value,
        Some("different nested borrow")
    );
}

#[test]
fn partial_operations_accept_nested_non_equality_types() {
    let subject = UncomparableContainer {
        nested: Uncomparable { value: NoEq(1) },
        flattened: Uncomparable { value: NoEq(2) },
    };
    let patch = subject.downgrade();
    patch.validate().unwrap();
    let mut subject = patch.upgrade().unwrap();
    subject.load(UncomparableContainerOptional {
        nested: Some(UncomparableOptional {
            value: Some(NoEq(3)),
        }),
        flattened: UncomparableOptional {
            value: Some(NoEq(4)),
        },
    });
    assert_eq!(subject.nested.value.0, 3);
    assert_eq!(subject.flattened.value.0, 4);
}

macro_rules! many_fields {
    ($($field:ident),+ $(,)?) => {
        #[optionized]
        struct ManyFields {
            $($field: u32,)+
        }

        #[test]
        fn retain_accepts_sixty_four_fields_with_the_default_recursion_limit() {
            let baseline = ManyFields { $($field: 0,)+ };
            let mut equal = ManyFieldsOptional { $($field: Some(0),)+ };
            assert!(!equal.retain(&baseline));
            $(assert!(equal.$field.is_none());)+

            let mut changed = ManyFieldsOptional { $($field: Some(0),)+ };
            changed.f00 = Some(1);
            assert!(changed.retain(&baseline));
            assert_eq!(changed.f00, Some(1));
            assert_eq!(changed.f01, None);
            assert_eq!(changed.f63, None);
            assert!(changed.retain(&baseline));
        }
    };
}

many_fields! {
    f00, f01, f02, f03, f04, f05, f06, f07,
    f08, f09, f10, f11, f12, f13, f14, f15,
    f16, f17, f18, f19, f20, f21, f22, f23,
    f24, f25, f26, f27, f28, f29, f30, f31,
    f32, f33, f34, f35, f36, f37, f38, f39,
    f40, f41, f42, f43, f44, f45, f46, f47,
    f48, f49, f50, f51, f52, f53, f54, f55,
    f56, f57, f58, f59, f60, f61, f62, f63,
}

#[test]
fn is_empty_reports_whether_any_field_holds_an_update() {
    let empty = || ValuesOptional {
        enabled: None,
        count: None,
        label: None,
        items: None,
        optional: None,
    };
    assert!(empty().is_empty());
    // `Some(None)` clears the field, which is an update.
    assert!(
        !ValuesOptional {
            optional: Some(None),
            ..empty()
        }
        .is_empty()
    );
    // A flattened field always counts as an update, even if its value is something like 0 or
    // `None`.
    assert!(
        !FlattenedOptional {
            value: 0,
            optional: None
        }
        .is_empty()
    );
    // A nested object counts as an update only if it is not empty itself, no matter whether it
    // is flattened.
    let outer = |nested, value| OuterOptional {
        nested,
        flattened: InnerOptional {
            value,
            ..empty_inner()
        },
    };
    assert!(outer(None, None).is_empty());
    assert!(outer(Some(empty_inner()), None).is_empty());
    assert!(!outer(None, Some(1)).is_empty());
    let update = InnerOptional {
        value: Some(1),
        ..empty_inner()
    };
    assert!(!outer(Some(update), None).is_empty());
    // Skipped fields and the field that `marked` adds do not count as updates.
    assert!(
        MarkedOptional::<NoEq> {
            value: None,
            _marker: PhantomData,
        }
        .is_empty()
    );
    assert!(UnitOptional.is_empty());
}

#[test]
fn nothing_is_left_of_a_patch_that_retains_nothing() {
    type Alias<'s> = Leaf<'s>;

    #[optionized]
    #[derive(Clone)]
    struct Leaf<'s> {
        value: &'s str,
    }
    // The types of the first two fields differ only in their lifetimes. The type of the third
    // is an alias for that of the first.
    #[optionized]
    #[derive(Clone)]
    struct Tree<'a, 'b> {
        #[optionize(flatten, nest)]
        first: Leaf<'a>,
        #[optionize(flatten, nest)]
        second: Leaf<'b>,
        #[optionize(flatten, nest)]
        third: Alias<'a>,
        #[optionize(nest)]
        fourth: Option<Leaf<'static>>,
    }

    let value = String::from("same");
    let leaf = Leaf { value: &value };
    let tree = Tree {
        first: leaf.clone(),
        second: leaf.clone(),
        third: leaf,
        fourth: Some(Leaf { value: "same" }),
    };
    let mut patch = tree.clone().downgrade();
    assert!(!patch.is_empty());
    assert!(!patch.retain(&tree));
    assert!(patch.is_empty());
    // Removing the nested struct is an update.
    patch.fourth = Some(None);
    assert!(!patch.is_empty());
}

#[test]
fn one_generic_bound_compares_with_the_subject_and_with_another_patch() {
    fn changed<Subject: Comparable<Patch>, Patch>(
        patch: &mut Patch,
        sent: &Patch,
        current: &Subject,
    ) -> bool {
        patch.retain(sent) && patch.retain(current)
    }

    // The values cannot be cloned, and the struct that contains them does not implement
    // `PartialEq`.
    let generic = |value| GenericOptional { value };
    let current = Generic { value: NoClone(1) };
    assert!(!changed(
        &mut generic(Some(NoClone(1))),
        &generic(None),
        &current
    ));
    assert!(!changed(
        &mut generic(Some(NoClone(2))),
        &generic(Some(NoClone(2))),
        &current
    ));
    assert!(changed(
        &mut generic(Some(NoClone(2))),
        &generic(Some(NoClone(3))),
        &current
    ));

    // The struct contains nested objects, one of them flattened.
    let inner = || Inner {
        value: 1,
        label: String::from("same"),
    };
    let current = Outer {
        nested: inner(),
        flattened: inner(),
    };
    let sent = Outer {
        nested: inner(),
        flattened: inner(),
    }
    .downgrade::<OuterOptional>();
    let mut patch = OuterOptional {
        nested: Some(InnerOptional {
            value: Some(2),
            label: Some(String::from("same")),
        }),
        flattened: empty_inner(),
    };
    assert!(changed(&mut patch, &sent, &current));
    assert_eq!(patch.nested.as_ref().unwrap().value, Some(2));
    assert_eq!(patch.nested.as_ref().unwrap().label, None);

    // The subject and the object are `Option`s, as for an optional nested struct.
    assert!(!changed(
        &mut Some(generic(Some(NoClone(1)))),
        &Some(generic(None)),
        &Some(Generic { value: NoClone(1) })
    ));
    assert!(changed(
        &mut None::<GenericOptional<NoClone>>,
        &Some(generic(None)),
        &Some(Generic { value: NoClone(1) })
    ));
}
