use patches::optionized;

pub struct Child;

#[optionized(crate = patches)]
pub struct Parent {
    #[optionize(nest)]
    pub child: Child,
}
