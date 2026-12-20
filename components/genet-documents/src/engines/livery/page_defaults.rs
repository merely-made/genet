use super::LiveryDocumentSession;
use genet_livery::{ColorScheme, NormalScheme, PageDefaults};

impl LiveryDocumentSession {
    pub fn preferred_color_scheme(&self) -> ColorScheme {
        self.doc.preferred_color_scheme()
    }
    pub fn set_preferred_color_scheme(&mut self, scheme: ColorScheme) -> bool {
        self.doc.set_preferred_color_scheme(scheme)
    }
    pub fn normal_scheme(&self) -> NormalScheme {
        self.doc.normal_scheme()
    }
    pub fn set_normal_scheme(&mut self, scheme: NormalScheme) -> bool {
        self.doc.set_normal_scheme(scheme)
    }
    pub fn page_defaults(&self) -> Option<PageDefaults> {
        self.doc.page_defaults()
    }
    pub fn set_page_defaults(&mut self, defaults: Option<PageDefaults>) -> bool {
        self.doc.set_page_defaults(defaults)
    }
    pub fn page_is_unstyled(&self) -> bool {
        self.doc.page_is_unstyled()
    }
}
