use patches::optionized;

mod wire {
    pub struct Config {
        pub value: Option<u8>,
    }
}

#[optionized(crate = patches)]
#[optionize(object = &mut wire::Config)]
struct Config {
    value: u8,
}
