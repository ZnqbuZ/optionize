use patches::optionized;

pub struct Name<'a>(pub &'a str);

#[optionized(crate = patches)]
pub struct Config {
    #[optionize(default)]
    pub name: Name<'static>,
}
