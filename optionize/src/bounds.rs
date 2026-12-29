//! Traits that exist to be used in bounds, each of them implemented for every type that it
//! applies to.
//!
//! [`Optionize`] and [`Comparable`] combine the bounds that generic code usually needs
//! together. [`Same`] and [`Is`] make a statement about two types.

use crate::{Baseline, Downgrade, Merge, Retain, TryLoad, TryPatch, Upgrade};

/// One bound for everything that a subject and its `Object` can do together.
///
/// ```rust
/// use optionize::{optionized, Merge, Optionize, Upgrade};
///
/// /// Values that patches of their type can be layered onto.
/// trait Settings: Optionize<Self::Patch> {
///     type Patch;
/// }
///
/// fn layer<Config: Settings>(base: Config, layers: Vec<Config::Patch>) -> Option<Config> {
///     let mut patch = base.downgrade();
///     layers.into_iter().for_each(|layer| patch.merge(layer));
///     patch.upgrade().ok()
/// }
///
/// #[optionized]
/// struct Server { host: String, port: u16 }
///
/// impl Settings for Server {
///     type Patch = ServerOptional;
/// }
///
/// let base = Server { host: "localhost".into(), port: 80 };
/// let server = layer(base, vec![ServerOptional { host: None, port: Some(8080) }]).unwrap();
/// assert_eq!((server.host.as_str(), server.port), ("localhost", 8080));
/// ```
///
/// `Config: Optionize<Patch>` stands for these bounds:
///
/// - `Config: Downgrade<Patch> + TryLoad<Patch>`
/// - `Patch: Upgrade<Config> + Merge<Config> + TryPatch<Config> + Retain<Config>`
///
/// Add [`Load`](crate::Load) if patching must not fail, and [`Comparable`] if patches are
/// compared.
///
/// Some mappings lack one of these traits. With `partial`, the object does not implement
/// [`Upgrade`]. With a field that only converts into the subject, the subject does not
/// implement [`Downgrade`]. A [borrowed object](crate#borrowed-objects) implements [`Upgrade`]
/// and [`TryPatch`] for `&Patch` instead of `Patch`. In generic code for such types, list the
/// traits that you need instead.
///
/// If a subject has only one object, a call infers the object from the subject, but it cannot
/// infer the subject from the object. For a function that only takes patches, use a bound on
/// the object instead, such as `Patch: Merge<Config>`.
pub trait Optionize<Object>:
    Downgrade<Object>
    + TryLoad<Object>
    + Is<Object, Type = Object>
    + Is<Object, Type: Upgrade<Self> + Merge<Self> + TryPatch<Self> + Retain<Self>>
{
}

impl<Subject, Object> Optionize<Object> for Subject
where
    Subject: Downgrade<Object> + TryLoad<Object>,
    Object: Upgrade<Subject> + Merge<Subject> + TryPatch<Subject> + Retain<Subject>,
{
}

/// Says that a `Patch` can be compared with the subject and with another `Patch`.
/// `patch.retain(&config)` and `patch.retain(&other_patch)` both work then.
pub trait Comparable<Patch>:
    Baseline<Self, Self::Object>
    + Is<Patch, Type = Patch>
    + Is<Patch, Type: Retain<Self, Object = Self::Object> + Baseline<Self, Self::Object>>
    + Sized
{
    /// The [`Retain::Object`] of the patch. For a patch that the macro generates, this is
    /// `Patch` itself.
    type Object;
}

impl<Subject, Patch> Comparable<Patch> for Subject
where
    Subject: Baseline<Subject, Patch::Object>,
    Patch: Retain<Subject> + Baseline<Subject, Patch::Object>,
{
    type Object = Patch::Object;
}

mod sealed {
    pub trait Sealed<T> {
        /// The type `T` again. The generated methods use it to create a subject or an object,
        /// as in `_Object::Type { port: Some(80) }`. They cannot use the type as the user has
        /// written it, because that may be a path such as `<Family as Model>::Patch`, and the
        /// compiler does not accept such a path in front of `{ .. }` (E0658).
        type Type;
    }

    impl<T> Sealed<T> for T {
        type Type = T;
    }
}

/// `A: Same<B>` holds if `A` and `B` are the same type, and never otherwise.
///
/// [`Downgrade`] and [`Upgrade`] use it so that a call can choose the type on the other side of
/// the mapping, as in `config.downgrade::<ConfigOptional>()`. That type is a parameter of the
/// trait, `Downgrade<Object>`, but a method call can only specify the parameters of the method.
/// So the method has a parameter of its own, `_Object`, and `_Object: Same<Object>` tells the
/// compiler that both are the same type. The opposite bound, `Object: Same<_Object>`, is there
/// as well, so that the compiler can infer either type from the other, and `config.downgrade()`
/// works, too.
///
/// If you implement one of these traits yourself, you can omit the bounds:
///
/// ```rust
/// use optionize::Downgrade;
///
/// struct Port(u16);
/// struct Text(String);
///
/// impl Downgrade<Text> for Port {
///     fn downgrade<_Object>(self) -> Text {
///         Text(self.0.to_string())
///     }
/// }
///
/// assert_eq!(Port(80).downgrade::<Text>().0, "80");
/// ```
pub trait Same<T>: sealed::Sealed<T, Type = T> {}

impl<T> Same<T> for T {}

/// `<Any as Is<T>>::Type` is always the type `T`, whatever `Any` is.
///
/// It is used to put a bound on a parameter of a trait. An example is
/// [`TryLoad`](crate::TryLoad), which requires that `Object` implements `TryPatch<Self>`. With
/// `trait TryLoad<Object> where Object: TryPatch<Self>`, a generic function with the bound
/// `Subject: TryLoad<Object>` would not compile until it repeats the bound
/// `Object: TryPatch<Subject>`. The compiler only knows without repetition what a trait
/// requires of `Self` (its supertraits) and of associated types. So the trait is declared with
/// two supertraits instead:
///
/// - `Is<Object, Type = Object>` tells the compiler that `Type` is `Object`.
/// - `Is<Object, Type: TryPatch<Self>>` is the actual bound. It is about an associated type, so
///   it need not be repeated.
///
/// It is not sealed like [`Same`], because nobody else can implement it anyway: the
/// implementation below is for all types, and any other would conflict with it.
#[doc(hidden)]
pub trait Is<T> {
    type Type;
}

impl<Any: ?Sized, T> Is<T> for Any {
    type Type = T;
}
