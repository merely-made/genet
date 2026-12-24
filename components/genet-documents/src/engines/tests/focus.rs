use super::*;
use document_session_api::session_engine::SessionInput;
use genet_scripted_dom::NodeId;

const STYLE: &str = "body { margin: 0; }
    a, button, input, p { display: block; width: 80px; height: 20px; margin: 0; padding: 0; border: 0; opacity: 1; }
    :focus-visible { opacity: 0.5; }
    .gap { height: 900px; }";

/// A page without scripts, with what a test asks of it.
struct Page(Box<dyn DocumentSession<Scene>>);

impl Page {
    fn new(body: &str) -> Self {
        let html = format!("<!doctype html><style>{STYLE}</style><body>{body}");
        let request = SessionSpawnRequest::new("https://fixture.test/page")
            .with_body(&html)
            .with_content_type("text/html")
            .with_viewport(200, 100);
        let mut session = LiverySessionEngine::new(NoFetch).spawn(&request).unwrap();
        session.try_frame(200, 100).unwrap();
        Self(session)
    }

    fn session(&mut self) -> &mut LiveryDocumentSession {
        self.0.as_any().downcast_mut().unwrap()
    }

    fn named(&mut self, class: &str) -> NodeId {
        let dom = self.session().document().dom();
        dom.first_with_class(dom.document(), class).unwrap()
    }

    fn press(&mut self, class: &str) {
        let node = self.named(class);
        let [x, y, width, height] = self.session().document().fragment_rect(node).unwrap();
        let (x, y) = (x + width / 2.0, y + height / 2.0);
        self.0.pointer_down(x, y);
        self.0.pointer_up(x, y);
    }

    fn key(&mut self, key: SessionKey, modifiers: SessionModifiers) -> SessionEffect {
        let state = SessionButtonState::Pressed;
        let input = SessionInput::Key {
            key,
            state,
            modifiers,
            repeat: false,
        };
        self.0.input(input).effect
    }

    /// The class of what has the focus, and whether a person can see that.
    fn focus(&mut self) -> Option<(String, bool)> {
        self.0.try_frame(200, 100).unwrap();
        let session = self.session();
        let node = session.focused_node?;
        let document = session.document();
        let class = (Namespace::default(), LocalName::from("class"));
        let name = document.dom().attribute(node, &class.0, &class.1).unwrap();
        let shows = document.computed_style(node, "opacity").unwrap() == "0.5";
        Some((name.to_owned(), shows))
    }
}

fn on(class: &str, shows: bool) -> Option<(String, bool)> {
    Some((class.to_owned(), shows))
}

const PLAIN: SessionModifiers = SessionModifiers {
    shift: false,
    control: false,
    alt: false,
    meta: false,
};

#[test]
fn the_keyboard_shows_the_focus_and_a_press_does_not() {
    let mut page =
        Page::new("<button class=button>one</button><input class=field><p class=text>text</p>");
    page.press("button");
    assert_eq!(page.focus(), on("button", false));
    let control = SessionModifiers {
        control: true,
        ..PLAIN
    };
    page.key(SessionKey::Character("c".into()), control);
    assert_eq!(
        page.focus(),
        on("button", false),
        "a shortcut is not about the control"
    );
    page.key(SessionKey::Character("c".into()), PLAIN);
    assert_eq!(page.focus(), on("button", true));
    page.press("button");
    assert_eq!(page.focus(), on("button", true), "the focus did not move");
    page.press("field");
    assert_eq!(
        page.focus(),
        on("field", true),
        "a text field takes keys at once"
    );
    page.press("button");
    assert_eq!(page.focus(), on("button", false));
    page.press("text");
    assert_eq!(page.focus(), None);
    page.key(SessionKey::Tab, PLAIN);
    assert_eq!(page.focus(), on("button", true));
}

#[test]
fn assistive_technology_moves_the_focus_as_the_keyboard_does() {
    let mut page = Page::new("<div class=gap></div><button class=button>one</button>");
    let projection = page.0.accessibility_projection().unwrap();
    let mut nodes = projection.nodes().iter();
    let target = nodes
        .find(|node| node.name.as_deref() == Some("one"))
        .unwrap()
        .id;
    let request = DocumentA11yActionRequest {
        revision: projection.revision(),
        target,
        action: DocumentA11yAction::Focus,
        data: None,
    };
    assert!(page.0.dispatch_accessibility_action(&request));
    assert_eq!(page.focus(), on("button", true));
    assert!(
        page.session().document().scroll().1 > 0.0,
        "it scrolled into view"
    );
}

#[test]
fn tab_goes_in_the_pages_order_and_past_what_cannot_be_used() {
    let mut page = Page::new(
        "<button class=third>3</button><button class=never tabindex=-1>-</button>
        <button class=never style='visibility: hidden'>-</button>
        <button class=never style='display: none'>-</button><button class=never disabled>-</button>
        <button class=second tabindex=2>2</button><button class=first tabindex=1>1</button>",
    );
    let mut visited = Vec::new();
    for _ in 0..4 {
        assert_eq!(page.key(SessionKey::Tab, PLAIN), SessionEffect::Handled);
        visited.push(page.focus().unwrap().0);
    }
    assert_eq!(visited, ["first", "second", "third", "first"]);
    let back = SessionModifiers {
        shift: true,
        ..PLAIN
    };
    page.key(SessionKey::Tab, back);
    assert_eq!(page.focus(), on("third", true));
}

#[test]
fn tab_shows_what_it_reaches_and_enter_follows_a_link() {
    let mut page = Page::new(
        "<a class=inside href=#there>down</a><a class=outside href=/next>on</a>
        <div class=gap></div><p id=there>there</p><button class=last>last</button>",
    );
    page.key(SessionKey::Tab, PLAIN);
    assert_eq!(page.focus(), on("inside", true));
    assert_eq!(
        page.session().document().scroll().1,
        0.0,
        "only Enter follows it"
    );
    assert_eq!(page.key(SessionKey::Enter, PLAIN), SessionEffect::Handled);
    assert!(page.session().document().scroll().1 > 800.0);
    assert_eq!(page.focus(), on("inside", true));

    page.key(SessionKey::Tab, PLAIN);
    assert_eq!(page.focus(), on("outside", true));
    assert_eq!(
        page.session().document().scroll().1,
        20.0,
        "back to what has the focus"
    );
    assert!(matches!(
        page.key(SessionKey::Enter, PLAIN),
        SessionEffect::Navigate(address) if address.ends_with("/next")
    ));
    page.key(SessionKey::Tab, PLAIN);
    assert_eq!(page.focus(), on("last", true));
    assert!(page.session().document().scroll().1 > 800.0);
}

#[test]
fn what_is_removed_has_no_focus_in_the_next_frame() {
    let mut page = Page::new("<div class=form><button class=button>one</button></div>");
    page.key(SessionKey::Tab, PLAIN);
    assert_eq!(page.focus(), on("button", true));
    let button = page.named("button");
    page.session().doc.mutate_dom(|dom| dom.remove(button));
    assert_eq!(page.focus(), None);
}
