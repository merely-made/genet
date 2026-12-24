use super::*;

keyword_value! {
    pub enum TransformStyle {
        Flat => "flat",
        Preserve3d => "preserve-3d",
    }
}

keyword_value! {
    pub enum BackfaceVisibility {
        Visible => "visible",
        Hidden => "hidden",
    }
}

keyword_value! {
    pub enum TransformBox {
        ContentBox => "content-box",
        BorderBox => "border-box",
        FillBox => "fill-box",
        StrokeBox => "stroke-box",
        ViewBox => "view-box",
    }
}
