use super::*;

#[test]
fn mock_image_converts_to_small_jpeg() {
    let jpeg = to_jpeg(&mock_png(3).unwrap()).unwrap();
    assert_eq!(&jpeg[..2], &[0xFF, 0xD8]);
}

#[test]
fn subject_falls_back_to_the_word() {
    assert!(subject("", "pátek", "der Freitag", "el viernes").contains("pátek"));
    assert_eq!(subject(" two people ", "a", "b", "c"), "two people");
}

#[test]
fn instructions_come_after_the_style() {
    assert!(!prompt("a cat", " ").contains("Extra instructions"));
    let p = prompt("a cat", "v zimě");
    assert!(p.starts_with("Image: a cat."));
    assert!(p.ends_with("v zimě"));
}
