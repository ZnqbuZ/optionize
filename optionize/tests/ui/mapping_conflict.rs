use patches::optionized;

pub struct Config {
    pub value: u32,
}

#[optionized(crate = patches)]
#[optionize(subject = Config, object = Patch)]
struct Patch {
    value: Option<u32>,
}
