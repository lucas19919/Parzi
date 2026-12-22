use super::check_bg_name;

#[test]
fn only_one_plain_image_name_is_a_background() {
    for ok in ["pic.png", "Dusk-2.JPG", "a b.webp", "x.jpeg"] {
        assert!(check_bg_name(ok).is_ok(), "{ok:?}");
    }
    for bad in [
        "",
        " ",
        "C:x",
        "C:x.png",
        "C:\\x.png",
        "/abs.png",
        "../x.png",
        "..",
        "a/b.png",
        "a\\b.png",
        "notes.txt",
        "noext",
        ".",
        "x.png/",
    ] {
        assert!(check_bg_name(bad).is_err(), "{bad:?}");
    }
}
