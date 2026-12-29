use patches::optionized;

pub struct Child;

#[optionized(crate = patches)]
pub struct Config {
    #[optionize(nest = ChildOptional, as = Child)]
    child: Child,
}
