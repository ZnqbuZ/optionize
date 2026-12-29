//! `Self` always means the annotated struct, even where the macro puts it into another type or
//! into an implementation for another type.

use optionize::{Downgrade, Load, Retain, Upgrade, optionized};

trait Limits {
    const MAX: u32;
}

#[optionized]
#[optionize(default = Self::root(Self::MAX))]
#[derive(Debug, Clone, PartialEq)]
struct Node<'n, Value: Clone, const SIZE: usize>
where
    Self: Limits,
{
    #[optionize(default = Self::MAX / 2)]
    half: u32,
    max: u32,
    values: [Value; SIZE],
    name: &'n str,
    next: Option<Box<Self>>,
    #[optionize(as = Vec::<Self>, with(from = Self::first, into = Self::all))]
    other: Option<Box<Self>>,
    #[optionize(as = "(Self, u8)", with(from = |(node, _)| Some(Box::new(node)), into = |last| (*last.unwrap(), 0)))]
    last: Option<Box<Self>>,
}

impl<Value: Clone, const SIZE: usize> Limits for Node<'_, Value, SIZE> {
    const MAX: u32 = 8;
}

impl<'n, Value: Clone, const SIZE: usize> Node<'n, Value, SIZE> {
    fn root(max: u32) -> Self {
        Self {
            half: 0,
            max,
            values: std::array::from_fn(|_| unreachable!("there are no values")),
            name: "root",
            next: None,
            other: None,
            last: None,
        }
    }

    fn first(nodes: Vec<Self>) -> Option<Box<Self>> {
        nodes.into_iter().next().map(Box::new)
    }

    fn all(node: Option<Box<Self>>) -> Vec<Self> {
        node.into_iter().map(|node| *node).collect()
    }
}

#[test]
fn self_is_the_subject_in_its_object() {
    let leaf = Node::<u8, 0>::root(1);
    let patch = || NodeOptional {
        half: None,
        max: None,
        values: None,
        name: Some("node"),
        next: Some(Some(Box::new(leaf.clone()))),
        other: Some(vec![leaf.clone(), leaf.clone()]),
        last: None,
    };
    let node = patch().upgrade().unwrap();
    let expected = Node {
        half: 4,
        max: 8,
        values: [],
        name: "node",
        next: Some(Box::new(leaf.clone())),
        other: Some(Box::new(leaf.clone())),
        last: None,
    };
    assert_eq!(node, expected);

    let mut subject = leaf.clone();
    subject.load(patch());
    assert_eq!(subject.next, node.next);
    assert_eq!(subject.max, 1);
    let mut left = patch();
    // Only the update of the converted field remains, because there is no `with(eq = ...)` to
    // compare it.
    assert!(left.retain(&subject));
    assert!(left.next.is_none());
}

#[test]
fn self_is_the_object_of_an_external_subject() {
    #[derive(Debug, PartialEq)]
    struct Tree {
        depth: u32,
        parent: Option<Box<TreePatch>>,
    }

    #[optionized]
    #[optionize(subject = Tree)]
    #[derive(Debug, PartialEq)]
    struct TreePatch {
        #[optionize(default = Self::DEPTH)]
        depth: Option<u32>,
        parent: Option<Option<Box<Self>>>,
    }

    impl TreePatch {
        const DEPTH: u32 = 3;
    }

    let patch = |parent| TreePatch {
        depth: None,
        parent: Some(parent),
    };
    let tree = patch(Some(Box::new(patch(None)))).upgrade().unwrap();
    assert_eq!(tree.depth, 3);
    assert_eq!(tree.parent, Some(Box::new(patch(None))));
    let patch = tree.downgrade::<TreePatch>();
    assert_eq!(patch.depth, Some(3));
}

macro_rules! lists {
    ($(#[doc = $doc:expr] $Name:ident($Value:ty)),+) => {$(
        #[doc = $doc]
        #[optionized]
        struct $Name {
            value: $Value,
            next: Option<Box<Self>>,
        }
    )+};
}

lists! {
    /// A list of numbers.
    Numbers(u32)
}

#[test]
fn self_is_the_name_from_a_macro() {
    let next = Some(Box::new(Numbers {
        value: 2,
        next: None,
    }));
    let numbers = NumbersOptional {
        value: Some(1),
        next: Some(next),
    };
    let numbers = numbers.upgrade().unwrap();
    assert_eq!(numbers.value + numbers.next.unwrap().value, 3);
}

#[test]
fn self_is_the_annotated_struct_in_the_types_of_the_struct_options() {
    use std::marker::PhantomData;

    mod wire {
        use std::marker::PhantomData;

        pub struct Raw<Value, Owner> {
            pub value: Option<Value>,
            pub owner: Option<PhantomData<Owner>>,
        }

        pub struct Model<Value, Owner> {
            pub value: Value,
            pub owner: PhantomData<Owner>,
        }
    }

    #[optionized]
    #[optionize(object = wire::Raw::<Value, Self>)]
    struct Direct<Value> {
        value: Value,
        owner: PhantomData<Direct<Value>>,
    }

    #[optionized]
    #[optionize(object = "wire::Raw<Value, Self>")]
    struct Quoted<Value> {
        value: Value,
        owner: PhantomData<Quoted<Value>>,
    }

    #[optionized]
    #[optionize(subject = "wire::Model<Value, Self>")]
    struct ModelPatch<Value> {
        value: Option<Value>,
        owner: Option<PhantomData<ModelPatch<Value>>>,
    }

    let direct = Direct {
        value: 1,
        owner: PhantomData,
    }
    .downgrade();
    assert_eq!(direct.upgrade().unwrap().value, 1);
    let quoted = Quoted {
        value: 2,
        owner: PhantomData,
    }
    .downgrade();
    assert_eq!(quoted.upgrade().unwrap().value, 2);
    let patch = ModelPatch {
        value: Some(3),
        owner: Some(PhantomData),
    };
    assert_eq!(patch.upgrade().unwrap().value, 3);
}
