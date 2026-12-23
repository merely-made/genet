use super::{AlgorithmNodeId, AlgorithmTree};
use crate::{GridAxis, GridAxisGeometry, GridGeometry};

impl<Context, Source> AlgorithmTree<Context, Source> {
    pub fn grid_geometry(&self, id: AlgorithmNodeId) -> Option<GridGeometry> {
        let layout = self.grid_layout(id)?;
        Some(GridGeometry {
            columns: axis(&layout.axes.inline),
            rows: axis(&layout.axes.block),
        })
    }
}

fn axis(axis: &GridAxis) -> GridAxisGeometry {
    GridAxisGeometry {
        sizes: axis
            .tracks
            .iter()
            .map(|track| (track.end - track.start).max(0.0))
            .collect(),
        line_names: axis
            .line_names
            .iter()
            .map(|names| {
                names
                    .iter()
                    .map(|name| Box::<str>::from(name.as_ref()))
                    .collect()
            })
            .collect(),
    }
}
