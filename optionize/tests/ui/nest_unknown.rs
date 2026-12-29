use patches::optionized;

pub struct ChildPatch {
    pub port: Option<u16>,
}

#[optionized(crate = patches)]
#[optionize(object = ChildPatch)]
pub struct Child {
    pub port: u16,
}

#[optionized(crate = patches)]
pub struct Parent {
    #[optionize(nest)]
    pub child: Child,
}
