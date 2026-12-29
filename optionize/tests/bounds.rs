//! Generic code that uses `Optionize` and `Comparable` as bounds.

use optionize::{
    Baseline, Comparable, Downgrade, ErrorKind, Merge, Optionize, Patch, Retain, TryPatch, Upgrade,
    optionized,
};

#[optionized]
#[derive(Debug, Clone, PartialEq)]
#[optionize(attrs(.., derive(Default)))]
struct Child {
    port: u16,
}

#[optionized]
#[derive(Debug, Clone, PartialEq)]
#[optionize(attrs(.., derive(Default)))]
struct Config<Value> {
    value: Value,
    #[optionize(as = String, with(
        try_from = |raw| raw.parse::<u32>(),
        into = |count| count.to_string(),
        eq = |count, raw| raw.parse() == Ok(*count),
    ))]
    count: u32,
    #[optionize(nest)]
    child: Child,
    #[optionize(nest)]
    spare: Option<Child>,
}

fn config(value: &str, count: u32) -> Config<String> {
    Config {
        value: value.into(),
        count,
        child: Child { port: 80 },
        spare: Some(Child { port: 81 }),
    }
}

/// Uses every operation that `Optionize` makes available. There is no other bound for them, so
/// this only compiles if `Optionize` covers them all.
fn cycle<Subject, Object>(first: Subject, second: Subject, mut third: Subject) -> Option<Subject>
where
    Subject: Optionize<Object> + PartialEq + Clone,
{
    let mut patch = first.downgrade::<Object>();
    patch.merge(second.clone().downgrade());
    patch.validate().ok()?;
    third.try_load(patch).ok()?;
    assert!(third == second);
    third.downgrade::<Object>().upgrade().ok()
}

#[test]
fn one_bound_covers_every_operation_of_both_sides() {
    let last = cycle::<_, ConfigOptional<_>>(config("a", 1), config("b", 2), config("c", 3));
    assert_eq!(last, Some(config("b", 2)));

    // The bound also holds for an optional struct, with an optional object.
    let last = cycle::<_, Option<ChildOptional>>(None, Some(Child { port: 1 }), None);
    assert_eq!(last, Some(Some(Child { port: 1 })));
}

#[test]
fn other_bounds_can_be_added() {
    fn changes<Subject, Object>(current: &mut Subject, next: Subject) -> Option<Object>
    where
        Subject: Optionize<Object> + Comparable<Object> + Clone,
        Object: Patch<Subject>,
    {
        let mut patch = next.clone().downgrade::<Object>();
        let changed = patch.retain(current);
        next.downgrade::<Object>().patch(current);
        changed.then_some(patch)
    }

    let mut current = Child { port: 1 };
    assert!(changes::<_, ChildOptional>(&mut current, Child { port: 1 }).is_none());
    let patch = changes::<_, ChildOptional>(&mut current, Child { port: 2 }).unwrap();
    assert_eq!((patch.port, current.port), (Some(2), 2));
}

#[test]
fn bounds_on_a_patch_infer_its_subject() {
    fn news<Subject, Object>(mut patch: Object, next: Object, sent: &Object) -> Option<Object>
    where
        Object: Merge<Subject> + Retain<Subject> + Baseline<Subject, Object::Object>,
    {
        patch.merge(next);
        patch.retain(sent).then_some(patch)
    }

    let patch = |port| ChildOptional { port };
    assert!(news(patch(Some(1)), patch(Some(2)), &patch(Some(2))).is_none());
    let news = news(patch(Some(1)), patch(None), &patch(Some(2))).unwrap();
    assert_eq!(news.port, Some(1));
}

/// `Settings` has the bounds on its associated type `Patch` as supertraits. A function with the
/// bound `Settings` can use them without repeating them.
#[test]
fn a_trait_with_an_associated_patch_needs_one_bound() {
    trait Settings: Optionize<Self::Patch> + Comparable<Self::Patch> {
        type Patch: Default;
    }

    impl<Value: PartialEq + Default> Settings for Config<Value> {
        type Patch = ConfigOptional<Value>;
    }

    trait Service {
        type Settings: Settings;
    }

    struct Server;

    impl Service for Server {
        type Settings = Config<String>;
    }

    type Errors<Config> = <<Config as Settings>::Patch as Upgrade<Config>>::UpgradeErrors;

    fn build<Config: Settings>(
        layers: impl IntoIterator<Item = Config::Patch>,
    ) -> Result<Config, Errors<Config>> {
        let mut merged = Config::Patch::default();
        layers.into_iter().for_each(|layer| merged.merge(layer));
        merged.upgrade()
    }

    fn reload<Host: Service>(current: &mut Host::Settings, next: Host::Settings) -> bool {
        let mut patch = next.downgrade();
        patch.retain(current) && patch.try_patch(current).is_ok()
    }

    let layers = || [config("a", 1), config("b", 2)].map(Config::downgrade);
    let mut current = build::<Config<String>>(layers()).unwrap();
    assert_eq!(current, config("b", 2));
    assert!(!reload::<Server>(&mut current, config("b", 2)));
    assert!(reload::<Server>(&mut current, config("c", 3)));
    assert_eq!(current, config("c", 3));

    let errors = build::<Config<String>>([]).unwrap_err();
    assert!(
        errors
            .iter()
            .all(|error| matches!(error.kind, ErrorKind::Missing))
    );
}

/// `PortOnly` is a patch written by hand. Its `retain` uses the generated object
/// `ChildOptional`, so it is `Comparable` if it is a baseline of that object.
#[test]
fn comparable_patches_may_have_the_baselines_of_another_object() {
    struct PortOnly(Option<u16>);

    impl Retain<Child> for PortOnly {
        type Object = ChildOptional;

        fn retain(&mut self, baseline: &(impl Baseline<Child, ChildOptional> + ?Sized)) -> bool {
            let mut patch = ChildOptional {
                port: self.0.take(),
            };
            let remains = patch.retain(baseline);
            self.0 = patch.port;
            remains
        }
    }

    impl Baseline<Child, ChildOptional> for PortOnly {
        fn trim(&self, patch: &mut ChildOptional) -> bool {
            patch.retain(&ChildOptional { port: self.0 })
        }
    }

    fn is_news<Subject: Comparable<Patch>, Patch>(
        mut patch: Patch,
        sent: &Patch,
        current: &Subject,
    ) -> bool {
        patch.retain(sent) && patch.retain(current)
    }

    let (sent, current) = (PortOnly(Some(1)), Child { port: 2 });
    let news = [1, 2, 3].map(|port| is_news(PortOnly(Some(port)), &sent, &current));
    assert_eq!(news, [false, false, true]);
}
