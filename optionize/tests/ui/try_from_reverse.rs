use patches::optionized;

pub struct Config {
    pub value: u8,
}

#[optionized(crate = patches)]
#[optionize(subject = Config)]
struct ConfigPatch {
    #[optionize(as = u8, with(try_from, try_into))]
    value: Option<i64>,
}
