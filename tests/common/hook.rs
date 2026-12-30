// What the tests of the hooks read of an answer, and the environment they start in.

// A check that runs these tests says there is no turn, through the environment they inherit: they start without it.
// The test holds serial().
pub fn without_no_turn() {
    unsafe { std::env::remove_var("GATES_NO_TURN") };
}

#[macro_export]
macro_rules! assert_match {
    ($text:expr, $pattern:expr) => {
        assert_match!($text, $pattern, "")
    };
    ($text:expr, $pattern:expr, $flags:expr) => {{
        let text: String = $text;
        assert!(matches(&text, $pattern, $flags), "{:?} does not match /{}/{}", text, $pattern, $flags);
    }};
}

#[macro_export]
macro_rules! assert_no_match {
    ($text:expr, $pattern:expr) => {
        assert_no_match!($text, $pattern, "")
    };
    ($text:expr, $pattern:expr, $flags:expr) => {{
        let text: String = $text;
        assert!(!matches(&text, $pattern, $flags), "{:?} matches /{}/{}", text, $pattern, $flags);
    }};
}
