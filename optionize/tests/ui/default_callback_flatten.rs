use patches::optionized;

#[optionized(crate = patches)]
struct Config {
    #[optionize(flatten, default = 1)]
    value: u32,
}
