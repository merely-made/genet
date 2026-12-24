use livery::values::{ContainerAxisSize, Float, RelativeLengthEnvironment, WritingMode};

use super::{lengths::Root, *};

#[derive(Clone, Debug, PartialEq)]
pub(super) struct FirstLetterCascade {
    declarations: Vec<MatchedDeclaration>,
    custom: Vec<MatchedCustomDeclaration>,
    viewport: ViewportSizes,
    tree_counts: TreeCounts,
    container_width: ContainerAxisSize,
    container_height: ContainerAxisSize,
}

impl FirstLetterCascade {
    pub(super) fn set_containers(&mut self, environment: RelativeLengthEnvironment<'_>) {
        self.container_width = environment.container_width;
        self.container_height = environment.container_height;
    }

    fn environment(&self, writing_mode: WritingMode) -> RelativeLengthEnvironment<'static> {
        RelativeLengthEnvironment::viewport(self.viewport)
            .with_container_axes(self.container_width, self.container_height)
            .with_container_fallback()
            .with_vertical_writing(writing_mode.is_vertical())
            .with_tree_counts(self.tree_counts)
    }
}

fn applies_to_first_letter(property: PropertyId) -> bool {
    property.metadata().name.starts_with("font-")
        || matches!(
            property,
            PropertyId::Color
                | PropertyId::LineHeight
                | PropertyId::LetterSpacing
                | PropertyId::WordSpacing
                | PropertyId::Float
        )
}

impl<Id: Copy + Eq + Hash> StylePlane<Id> {
    pub(crate) fn has_first_letter(&self, id: Id) -> bool {
        self.first_letter.contains_key(&id)
    }

    pub(super) fn set_first_letter(
        &mut self,
        id: Id,
        mut declarations: Vec<MatchedDeclaration>,
        custom: Vec<MatchedCustomDeclaration>,
        environment: RelativeLengthEnvironment<'_>,
    ) {
        declarations.retain(|matched| applies_to_first_letter(matched.declaration.property));
        if declarations.is_empty() {
            self.first_letter.remove(&id);
            return;
        }
        self.first_letter.insert(
            id,
            FirstLetterCascade {
                declarations,
                custom,
                viewport: environment.viewport,
                tree_counts: environment.tree_counts,
                container_width: environment.container_width,
                container_height: environment.container_height,
            },
        );
    }

    pub(crate) fn first_letter_style(
        &self,
        origin: Id,
        parent: Id,
        inherited: &ComputedValues,
    ) -> Option<ComputedValues> {
        let rule = self.first_letter.get(&origin)?;
        let (mut style, _, _) = cascade_reporting_logical_properties(
            Some(inherited),
            self.custom.get(&parent),
            rule.declarations.clone(),
            rule.custom.clone(),
            self.color_context,
        );
        if style.float != Float::None {
            return None;
        }
        let environment = rule.environment(style.writing_mode);
        lengths::compute(
            &mut style,
            Some(inherited),
            Root::Other(self.root_style()),
            environment,
            None,
        );
        style.resolve_used_colors_in_place(self.used_color_context_for(&style));
        Some(style)
    }
}
