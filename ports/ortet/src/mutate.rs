use document_session_api::session_engine::{HostMutation, HostMutationOp, HostTarget};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MutationSpec {
    pub prefix: String,
    pub op: MutationKind,
    pub per_frame: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MutationKind {
    Style,
    Class,
    Text,
    Child,
}

impl MutationKind {
    pub const fn name(self) -> &'static str {
        match self {
            Self::Style => "style",
            Self::Class => "class",
            Self::Text => "text",
            Self::Child => "child",
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct MutationPlan {
    streams: Vec<(MutationSpec, Vec<HostTarget>)>,
}

impl MutationPlan {
    pub fn resolve_for_session(
        specs: &[MutationSpec],
        session: &dyn document_session_api::DocumentSession<netrender::Scene>,
    ) -> Self {
        Self::resolve_targets(specs, |spec| {
            if spec.op == MutationKind::Text {
                return session.as_any_ref().downcast_ref::<genet_documents::LiveryDocumentSession>()
                    .map(|session| session.first_text_children_with_id_prefix(&spec.prefix)
                        .into_iter().map(HostTarget::Node).collect()).unwrap_or_default();
            }
            session.element_ids_with_prefix(&spec.prefix).into_iter().map(HostTarget::Id).collect()
        })
    }

    #[cfg(test)]
    fn resolve(specs: &[MutationSpec], ids_with_prefix: impl Fn(&str) -> Vec<String>) -> Self {
        Self::resolve_targets(specs, |spec| ids_with_prefix(&spec.prefix).into_iter().map(HostTarget::Id).collect())
    }

    fn resolve_targets(specs: &[MutationSpec], targets: impl Fn(&MutationSpec) -> Vec<HostTarget>) -> Self {
        Self {
            streams: specs
                .iter()
                .map(|spec| (spec.clone(), targets(spec)))
                .collect(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.streams.iter().all(|(_, ids)| ids.is_empty())
    }

    pub fn describe(&self) -> Vec<String> {
        self.streams
            .iter()
            .map(|(spec, ids)| {
                format!(
                    "{}:{}:{} -> {} target(s)",
                    spec.prefix,
                    spec.op.name(),
                    spec.per_frame,
                    ids.len()
                )
            })
            .collect()
    }

    pub fn batch(&self, index: u32) -> Vec<HostMutation> {
        let mut batch = Vec::new();
        for (spec, ids) in &self.streams {
            if ids.is_empty() {
                continue;
            }
            let take = spec.per_frame.min(ids.len() as u32);
            let cycle = if spec.op == MutationKind::Child {
                index / 2
            } else {
                index
            };
            for step in 0..take {
                let cursor =
                    (u64::from(cycle) * u64::from(take) + u64::from(step)) % ids.len() as u64;
                let target = &ids[cursor as usize];
                batch.push(HostMutation { target: target.clone(), op: operation(spec.op, index, step) });
            }
        }
        batch
    }
}

fn operation(kind: MutationKind, index: u32, step: u32) -> HostMutationOp {
    match kind {
        MutationKind::Style => {
            let offset = (index + step) % 16;
            let level = 0x30 + ((index + step) % 8) * 0x10;
            HostMutationOp::SetAttribute {
                name: "style".to_owned(),
                value: format!(
                    "transform: translate({offset}px, {offset}px); background: #{level:02x}5a7f;"
                ),
            }
        },
        MutationKind::Class => HostMutationOp::SetAttribute {
            name: "class".to_owned(),
            value: if (index + step) % 2 == 0 {
                "ctl".to_owned()
            } else {
                "ctl warm".to_owned()
            },
        },
        MutationKind::Text => HostMutationOp::SetText { text: format!("Text {:04}", (index + step) % 10_000) },
        MutationKind::Child => {
            if index % 2 == 0 {
                HostMutationOp::AppendChild {
                    tag: "span".to_owned(),
                    class: Some("tick".to_owned()),
                    text: None,
                }
            } else {
                HostMutationOp::RemoveLastChild
            }
        },
    }
}

pub fn parse_specs(raw: &str) -> Result<Vec<MutationSpec>, String> {
    raw.split(';')
        .map(str::trim)
        .filter(|stream| !stream.is_empty())
        .map(parse_spec)
        .collect()
}

fn parse_spec(stream: &str) -> Result<MutationSpec, String> {
    let mut fields = stream.split(':');
    let prefix = fields
        .next()
        .map(str::trim)
        .filter(|prefix| !prefix.is_empty())
        .ok_or_else(|| format!("mutation {stream} wants <id-prefix>:<op>[:<per-frame>]"))?;
    let op = match fields.next().map(str::trim) {
        Some("style") => MutationKind::Style,
        Some("class") => MutationKind::Class,
        Some("text") => MutationKind::Text,
        Some("child") => MutationKind::Child,
        Some(other) => return Err(format!("unknown mutation op {other}")),
        None => return Err(format!("mutation {stream} needs an op after the prefix")),
    };
    let per_frame = match fields.next().map(str::trim) {
        None | Some("") => 1,
        Some(raw) => raw
            .parse::<u32>()
            .map_err(|_| format!("mutation {stream} wants a whole per-frame count, got {raw}"))?,
    };
    if per_frame == 0 {
        return Err(format!("mutation {stream} would mutate nothing"));
    }
    if fields.next().is_some() {
        return Err(format!("mutation {stream} has more than three fields"));
    }
    Ok(MutationSpec {
        prefix: prefix.to_owned(),
        op,
        per_frame,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn streams_parse_in_order_and_reject_nonsense() {
        let specs = parse_specs("ctl:style:4; view:style; ctl:child").expect("parses");
        assert_eq!(
            specs,
            vec![
                MutationSpec {
                    prefix: "ctl".to_owned(),
                    op: MutationKind::Style,
                    per_frame: 4
                },
                MutationSpec {
                    prefix: "view".to_owned(),
                    op: MutationKind::Style,
                    per_frame: 1
                },
                MutationSpec {
                    prefix: "ctl".to_owned(),
                    op: MutationKind::Child,
                    per_frame: 1
                },
            ]
        );
        assert!(parse_specs("ctl:spin").is_err(), "unknown op");
        assert!(parse_specs("ctl").is_err(), "an op is required");
        assert!(parse_specs("ctl:style:0").is_err(), "zero mutates nothing");
        assert!(parse_specs("ctl:style:2:3").is_err(), "three fields only");
    }

    #[test]
    fn a_batch_is_deterministic_and_rotates_through_its_targets() {
        let ids = |prefix: &str| {
            if prefix == "ctl" {
                vec!["ctl0".to_owned(), "ctl1".to_owned(), "ctl2".to_owned()]
            } else {
                Vec::new()
            }
        };
        let specs = parse_specs("ctl:style:2").expect("parses");
        let plan = MutationPlan::resolve(&specs, ids);

        let first = plan.batch(0);
        assert_eq!(first.len(), 2);
        assert_eq!(first[0].target, HostTarget::Id("ctl0".to_owned()));
        assert_eq!(first[1].target, HostTarget::Id("ctl1".to_owned()));
        let second = plan.batch(1);
        assert_eq!(second[0].target, HostTarget::Id("ctl2".to_owned()));
        assert_eq!(second[1].target, HostTarget::Id("ctl0".to_owned()));
        assert_eq!(plan.batch(0), first, "the same frame is the same batch");
        assert_ne!(first[0].op, second[1].op, "the value moves with the frame");
    }

    #[test]
    fn the_child_stream_appends_and_removes_on_alternating_frames() {
        let specs = parse_specs("ctl:child").expect("parses");
        let ids = vec!["ctl0".to_owned(), "ctl1".to_owned(), "ctl2".to_owned()];
        let plan = MutationPlan::resolve(&specs, |_| ids.clone());
        assert!(matches!(
            plan.batch(0)[0].op,
            HostMutationOp::AppendChild { .. }
        ));
        assert_eq!(plan.batch(1)[0].op, HostMutationOp::RemoveLastChild);
        assert_eq!(plan.batch(0)[0].target, plan.batch(1)[0].target);
        assert!(matches!(
            plan.batch(2)[0].op,
            HostMutationOp::AppendChild { .. }
        ));
        assert_ne!(plan.batch(2)[0].target, plan.batch(1)[0].target);
    }

    #[test]
    fn an_unmatched_prefix_is_reported_rather_than_dropped() {
        let specs = parse_specs("absent:style:2").expect("parses");
        let plan = MutationPlan::resolve(&specs, |_| Vec::new());
        assert!(plan.is_empty());
        assert_eq!(plan.describe(), vec!["absent:style:2 -> 0 target(s)"]);
        assert!(plan.batch(3).is_empty());
    }
}
