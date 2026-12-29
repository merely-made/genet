use super::compare;

#[test]
fn transformed_and_reverse_flow_overflow_follows_the_scroll_origin() {
    compare(&[
        (
            "translated child",
            ".s {padding:10px} .small {transform:translate(130px,80px)}",
            "<div class=s><div class=small></div></div>",
            Some((160.0, 110.0)),
            None,
        ),
        (
            "shrinking child",
            ".big {height:20px;transform-origin:top left;transform:scale(.5)}",
            "<div class=s><div class=big></div></div>",
            Some((300.0, 50.0)),
            None,
        ),
        (
            "transform across an unreachable edge",
            ".small {transform:translate(130px,-80px)}",
            "<div class=s><div class=small></div></div>",
            Some((100.0, 50.0)),
            None,
        ),
        (
            "transform partly across an unreachable edge",
            ".small {transform:translate(130px,-10px)}",
            "<div class=s><div class=small></div></div>",
            Some((150.0, 50.0)),
            None,
        ),
        (
            "composed transforms",
            ".parent {transform:translateX(60px);width:20px;height:20px} .small {transform:translate(80px,40px)}",
            "<div class=s><div class=parent><div class=small></div></div></div>",
            Some((160.0, 60.0)),
            None,
        ),
        (
            "transformed clipped ancestor",
            ".parent {overflow:hidden;transform:translateX(120px);width:40px;height:30px}",
            "<div class=s><div class=parent><div class=big></div></div></div>",
            Some((160.0, 50.0)),
            None,
        ),
        (
            "rotated descendant",
            ".small {height:100px;transform:translateX(110px) rotate(90deg)}",
            "<div class=s><div class=small></div></div>",
            Some((170.0, 100.0)),
            None,
        ),
        (
            "rtl with padding and margin",
            ".s {direction:rtl;padding-inline:10px} .big {width:240px;height:20px;margin-inline-end:5px}",
            "<div class=s><div class=big></div></div>",
            Some((265.0, 50.0)),
            None,
        ),
        (
            "unreachable rtl overflow",
            ".s {direction:rtl;position:relative} .small {position:absolute;right:-110px}",
            "<div class=s><div class=small></div></div>",
            Some((100.0, 50.0)),
            None,
        ),
        (
            "leftward transform",
            ".s {direction:rtl;padding-inline:10px} .small {transform:translateX(-130px)}",
            "<div class=s><div class=small></div></div>",
            Some((160.0, 50.0)),
            None,
        ),
        (
            "reverse flex main axis",
            ".s {display:flex;flex-direction:row-reverse} .big {flex:none;width:240px;height:20px}",
            "<div class=s><div class=big></div></div>",
            Some((240.0, 50.0)),
            None,
        ),
        (
            "vertical block overflow",
            ".s {writing-mode:vertical-rl;padding-block:5px} .small {width:170px}",
            "<div class=s><div class=small></div></div>",
            Some((180.0, 50.0)),
            None,
        ),
        (
            "vertical rtl inline overflow",
            ".s {writing-mode:vertical-lr;direction:rtl;padding-inline:5px} .small {height:170px}",
            "<div class=s><div class=small></div></div>",
            Some((100.0, 180.0)),
            None,
        ),
        (
            "transformed viewport overflow",
            ".big {width:1000px;transform:scale(.5);transform-origin:top left}",
            "<div class=big></div>",
            None,
            Some((800.0, 600.0)),
        ),
    ]);
}
