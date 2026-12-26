use super::*;
use document_session_api::session_engine::{
    SessionButtonState, SessionInput, SessionPointerButton,
};
use genet_scripted_dom::NodeId;

const PAGE: &str = "<!doctype html><style>
    body { margin: 0; }
    .plain, .link { display: block; width: 100px; height: 40px; background-color: white; }
    .link:hover { background-color: red; }
    .link:active { background-color: blue; }
    </style><body><div class='plain'></div><a class='link' href='/next'></a>";
const WHITE: &str = "rgb(255, 255, 255)";
const RED: &str = "rgb(255, 0, 0)";
const BLUE: &str = "rgb(0, 0, 255)";

struct Page {
    session: Box<dyn DocumentSession<Scene>>,
    link: NodeId,
}

impl Page {
    fn new() -> Self {
        let request = SessionSpawnRequest::new("https://fixture.test/page")
            .with_body(PAGE)
            .with_content_type("text/html")
            .with_viewport(200, 100);
        let mut session = LiverySessionEngine::new(NoFetch).spawn(&request).unwrap();
        session.try_frame(200, 100).unwrap();
        let concrete: &mut LiveryDocumentSession = session.as_any().downcast_mut().unwrap();
        let dom = concrete.document().dom();
        let link = dom.first_with_class(dom.document(), "link").unwrap();
        Self { session, link }
    }

    fn moved(&mut self, x: f32, y: f32) -> bool {
        let modifiers = SessionModifiers::default();
        let input = SessionInput::PointerMoved { x, y, modifiers };
        self.session.input(input).effect.is_handled()
    }

    fn button(&mut self, state: SessionButtonState) {
        self.session.input(SessionInput::PointerButton {
            x: 50.0,
            y: 60.0,
            button: SessionPointerButton::Primary,
            state,
            modifiers: SessionModifiers::default(),
        });
    }

    fn color(&mut self) -> String {
        self.session.try_frame(200, 100).unwrap();
        let link = self.link;
        let concrete: &mut LiveryDocumentSession = self.session.as_any().downcast_mut().unwrap();
        concrete
            .document()
            .computed_style(link, "background-color")
            .unwrap()
    }
}

#[test]
fn a_page_without_scripts_shows_what_the_pointer_is_over() {
    let mut page = Page::new();
    assert_eq!(page.color(), WHITE);
    assert!(!page.moved(50.0, 20.0), "no rule asks about the first box");
    assert!(page.moved(50.0, 60.0));
    assert_eq!(page.color(), RED);
    assert!(!page.moved(60.0, 60.0), "nothing new is under the pointer");
    assert!(page.moved(50.0, 160.0), "the pointer left the view");
    assert_eq!(page.color(), WHITE);
}

#[test]
fn a_link_is_active_while_the_button_is_down_on_it() {
    let mut page = Page::new();
    page.moved(50.0, 60.0);
    page.button(SessionButtonState::Pressed);
    assert_eq!(page.color(), BLUE);
    page.moved(50.0, 20.0);
    assert_eq!(page.color(), BLUE);
    page.session.input(SessionInput::Cancel);
    assert_eq!(page.color(), WHITE);
    page.button(SessionButtonState::Pressed);
    page.button(SessionButtonState::Released);
    assert_eq!(page.color(), RED);
}
