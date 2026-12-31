#[link(name = "CallMedia")]
unsafe extern "C" {
    fn federra_calls_self_test() -> i32;
}

fn main() {
    // SAFETY: The linked self-test takes no pointers and has no preconditions.
    assert_eq!(unsafe { federra_calls_self_test() }, 0);
}
