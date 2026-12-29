use patches::optionized;

pub struct Child {
    pub port: u16,
}

#[optionized(crate = patches)]
#[optionize(subject = Child)]
pub struct ChildPatch {
    pub port: Option<u16>,
}

pub struct Parent {
    pub child: Child,
}

#[optionized(crate = patches)]
#[optionize(subject = Parent)]
pub struct ParentPatch {
    #[optionize(nest)]
    pub child: Option<ChildPatch>,
}
