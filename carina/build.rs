fn main() {
    #[cfg(feature = "ui")]
    slint_build::compile("ui/recovery.slint").expect("compile ui/recovery.slint");
}
