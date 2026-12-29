use patches::optionized;

#[optionized(crate = patches)]
pub struct Config {
    pub port: u16,
}

pub fn upgrade(patch: ConfigOptional) {
    let _ = patch.upgrade();
}
