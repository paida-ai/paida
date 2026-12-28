use super::*;
#[test]
fn inclusive_editor_labels_have_one_half_open_translation() {
    let sel = Ends::new(361, 409);
    assert_eq!(sel.last.text, "408");
    assert_eq!(sel.span(624).unwrap(), (361, 409));
    let father = Ends::new(570, 619);
    assert_eq!(father.span(648).unwrap(), (570, 619));
    for (a, b) in [(0, 901), (12, 13), (33, 31)] {
        assert!(Ends::new(a, b).span(900).is_err());
    }
}
