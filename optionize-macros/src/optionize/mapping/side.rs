/// One of the two structs that are mapped to each other.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Subject,
    Object,
}

impl Side {
    /// Returns `subject` for the subject, and `object` for the object.
    pub fn pick<T>(self, subject: T, object: T) -> T {
        match self {
            Self::Subject => subject,
            Self::Object => object,
        }
    }

    /// Creates a [`Sides`] from `own`, the value for this side, and `other`, the value for the
    /// other side. This is the opposite of [`Sides::relative`].
    pub fn place<T>(self, own: T, other: T) -> Sides<T> {
        match self {
            Self::Subject => Sides {
                subject: own,
                object: other,
            },
            Self::Object => Sides {
                subject: other,
                object: own,
            },
        }
    }
}

/// Two values of the same kind, one for the subject and one for the object, such as the names
/// of a field in the two structs.
pub struct Sides<T> {
    pub subject: T,
    pub object: T,
}

impl<T> Sides<T> {
    /// Returns the value for the side `own`, and then the value for the other side.
    pub fn relative(self, own: Side) -> (T, T) {
        match own {
            Side::Subject => (self.subject, self.object),
            Side::Object => (self.object, self.subject),
        }
    }
}
