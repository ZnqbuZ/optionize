//! Traits that make a statement about two types, for use in bounds.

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
/// [`Downgrade`](crate::Downgrade) and [`Upgrade`](crate::Upgrade)
/// use it so that a call can choose the type on the other side of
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
