use patches::optionized;

#[optionized(crate = patches)]
#[optionize(partial)]
struct Config {
    #[optionize(default = 1)]
    value: u32,
}
