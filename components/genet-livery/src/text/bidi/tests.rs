use super::super::sample::Sample;
use super::super::shaping::ShapeWorker;
use super::visual_order;

const RTL: &str = "direction: rtl";

#[track_caller]
fn check(root: &str, elements: &[&str], content: &str, expected: &str) {
    let levels = Sample::new(root, elements, content).facts().levels;
    let mut found = String::new();
    let digit = |level: u8| char::from_digit(level.into(), 10);
    let mut atomics = 0..;
    let mut index = 0;
    for character in content
        .chars()
        .filter(|character| !matches!(character, '{' | '}'))
    {
        if character == '#' {
            found.extend(digit(levels.at_atomic(atomics.next().expect("a number"))));
        } else {
            found.extend(digit(levels.at_text(index)));
            index += character.len_utf8();
        }
    }
    assert_eq!(found, expected, "{root} {content}");
}

#[test]
fn text_without_right_to_left_letters_needs_no_levels() {
    assert!(
        Sample::new("", &[], "abc 12 é中#")
            .facts()
            .levels
            .is_plain()
    );
    assert!(!Sample::new(RTL, &[], "abc").facts().levels.is_plain());
}

#[test]
fn letters_digits_and_boxes_take_the_levels_of_uax_9() {
    check("", &[], "ab אב 12", "00011122");
    check(RTL, &[], "ab אב 12", "22111122");
    check("", &[], "א#ב a#b", "1110000");
    check(RTL, &[], "a#b", "222");
}

#[test]
fn separators_and_the_spaces_before_them_take_the_level_of_the_paragraph() {
    check("white-space: pre", &[], "א \tב", "1001");
    check("white-space: pre", &[], "א \nב", "1001");
    check(RTL, &[], "ab ", "221");
}

#[test]
fn an_override_takes_the_level_of_what_follows_it() {
    check("", &[], "a\u{202e}bc\u{202c}d", "011110");
}

#[test]
fn upright_letters_count_as_left_to_right() {
    let upright = "writing-mode: vertical-rl; text-orientation: upright";
    check(upright, &[], "אב", "00");
    check("writing-mode: vertical-rl", &[], "אב", "11");
}

#[test]
fn a_line_with_three_levels_is_ordered_from_the_highest_one_down() {
    assert_eq!(
        visual_order(&[0, 0, 0, 1, 1, 1, 2, 2]),
        [0, 1, 2, 6, 7, 5, 4, 3]
    );
    assert_eq!(visual_order(&[1, 2, 2, 1]), [3, 1, 2, 0]);
    assert_eq!(visual_order(&[0, 0]), [0, 1]);
    assert_eq!(visual_order(&[]), [0; 0]);
}

#[test]
fn the_levels_agree_with_the_directions_the_text_was_shaped_in() {
    let mut worker = ShapeWorker::new();
    let mut seen = [0; 2];
    for root in ["", RTL] {
        for content in [
            "ab אב 12 cd",
            "אב (cd) גד, 3.5 ef!",
            "abc {אב 12 גד} def",
            "عربي 123 abc ١٢٣",
            "a\u{202e}bcd\u{202c}e אב",
            "a\u{2067}bcd\u{2069}e אב",
            "12 אב - 34",
        ] {
            let elements = vec![""; content.matches('{').count()];
            let sample = Sample::new(root, &elements, content);
            let levels = sample.facts().levels;
            let shaped = worker.shape(&sample.shape_input());
            for cluster in &shaped.clusters {
                let text = &sample.text[cluster.text_range()];
                if text.chars().all(super::is_trailing_white_space) {
                    continue;
                }
                let rtl = shaped.runs[cluster.run as usize].rtl;
                let level = levels.at_text(cluster.text_start());
                assert_eq!(
                    rtl,
                    level % 2 == 1,
                    "{root} {content}: {text} at level {level}"
                );
                seen[usize::from(rtl)] += 1;
            }
        }
    }
    assert!(seen.iter().all(|count| *count > 40), "{seen:?}");
}
