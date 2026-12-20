pub const ENGINE_GENET_WEB: &str = "genet.web";
pub const ENGINE_GENET_LIVERY: &str = "genet.livery";
pub const ENGINE_GENET_READER: &str = "genet.reader";
pub const ENGINE_GENET_INTERACTIVE: &str = "genet.interactive";
pub const ENGINE_GENET_SCRIPTED: &str = "genet.scripted";
pub const ENGINE_GENET_SCRIPTED_NOVA: &str = "genet.scripted.nova";
pub const ENGINE_GENET_FULLWEB: &str = "genet.fullweb";
pub const ENGINE_SCRYING_WEB: &str = "scrying.web";
pub const ENGINE_GRAFT_SERVO: &str = "graft.servo";
pub const ENGINE_WELD_CHROMIUM: &str = "weld.chromium";
pub const ENGINE_NEMATIC_FEED: &str = "nematic.feed";
pub const ENGINE_NEMATIC_FILE: &str = "nematic.file";
pub const ENGINE_NEMATIC_FINGER: &str = "nematic.finger";
pub const ENGINE_NEMATIC_GEMTEXT: &str = "nematic.gemtext";
pub const ENGINE_NEMATIC_GOPHER: &str = "nematic.gopher";
pub const ENGINE_NEMATIC_GUPPY: &str = "nematic.guppy";
pub const ENGINE_NEMATIC_KNOT: &str = "nematic.knot";
pub const ENGINE_NEMATIC_KNOT_DJOT: &str = "nematic.knot-djot";
pub const ENGINE_NEMATIC_MARKDOWN: &str = "nematic.markdown";
pub const ENGINE_NEMATIC_MISFIN: &str = "nematic.misfin";
pub const ENGINE_NEMATIC_NEX: &str = "nematic.nex";
pub const ENGINE_NEMATIC_SCROLL: &str = "nematic.scroll";
pub const ENGINE_NEMATIC_TEXT: &str = "nematic.text";
pub const ENGINE_NEMATIC_TITAN: &str = "nematic.titan";
pub const ENGINE_EXTERNAL_PROTOCOL: &str = "host.external-protocol";

pub fn is_surface_engine(engine_id: &str) -> bool {
    matches!(
        engine_id,
        ENGINE_SCRYING_WEB | ENGINE_GRAFT_SERVO | ENGINE_WELD_CHROMIUM
    )
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum GenetRung {
    Static,
    Interactive,
    Scripted,
    FullWeb,
}

impl GenetRung {
    pub const ALL: [GenetRung; 4] = [
        GenetRung::Static,
        GenetRung::Interactive,
        GenetRung::Scripted,
        GenetRung::FullWeb,
    ];

    pub fn engine_id(self) -> &'static str {
        match self {
            GenetRung::Static => ENGINE_GENET_WEB,
            GenetRung::Interactive => ENGINE_GENET_INTERACTIVE,
            GenetRung::Scripted => ENGINE_GENET_SCRIPTED,
            GenetRung::FullWeb => ENGINE_GENET_FULLWEB,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            GenetRung::Static => "Static",
            GenetRung::Interactive => "Interactive",
            GenetRung::Scripted => "Scripted",
            GenetRung::FullWeb => "Full Web",
        }
    }
}

pub fn genet_rung(engine_id: &str) -> Option<GenetRung> {
    match engine_id {
        ENGINE_GENET_WEB | ENGINE_GENET_LIVERY => Some(GenetRung::Static),
        ENGINE_GENET_INTERACTIVE => Some(GenetRung::Interactive),
        ENGINE_GENET_SCRIPTED | ENGINE_GENET_SCRIPTED_NOVA => Some(GenetRung::Scripted),
        ENGINE_GENET_FULLWEB => Some(GenetRung::FullWeb),
        _ => None,
    }
}

pub fn is_genet_rung(engine_id: &str) -> bool {
    genet_rung(engine_id).is_some()
}
