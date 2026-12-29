//! A trait that makes a statement about two types, for use in bounds.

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
