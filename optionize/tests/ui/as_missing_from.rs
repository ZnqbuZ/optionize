use patches::optionized;

pub struct Seconds(pub u64);

pub struct Timeout(pub u64);

impl From<Seconds> for Timeout {
    fn from(value: Seconds) -> Self {
        Self(value.0)
    }
}

// `impl From<Timeout> for Seconds` is missing.
#[optionized(crate = patches)]
pub struct Config {
    #[optionize(as = Seconds)]
    pub timeout: Timeout,
}
