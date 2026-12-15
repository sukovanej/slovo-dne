use super::*;

fn by_ai() -> Classification {
    Classification::ByAi(Grammar::Phrase)
}

#[test]
fn an_edit_keeps_only_a_picked_class() {
    let verb = || Classification::ByPerson(Grammar::empty(Category::Verb));
    // Nothing changed.
    assert_eq!(reclassify(by_ai(), None, false, false), (by_ai(), false));
    // Locking in the AI's class needs no new examples.
    assert_eq!(reclassify(by_ai(), Some(Category::Phrase), false, false), (Classification::ByPerson(Grammar::Phrase), false));
    // Another class, or the same class for a changed word, starts over.
    assert_eq!(reclassify(by_ai(), Some(Category::Verb), false, false), (verb(), true));
    assert_eq!(reclassify(by_ai(), Some(Category::Phrase), true, true), (Classification::ByPerson(Grammar::Phrase), true));
    // A fixed translation keeps a picked class, a new Czech word doesn't.
    assert_eq!(reclassify(verb(), None, false, true), (verb(), true));
    assert_eq!(reclassify(verb(), None, true, true), (Classification::Unclassified, true));
    // The AI's class is decided again for any change.
    assert_eq!(reclassify(by_ai(), None, false, true), (Classification::Unclassified, true));
}
