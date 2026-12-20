use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2_foundation::{NSString, ns_string};
use objc2_quartz_core::{
    CABasicAnimation, CALayer, CAMediaTiming, CAMediaTimingFunction, CATransaction,
    kCAMediaTimingFunctionLinear,
};

fn key() -> &'static NSString {
    ns_string!("genet.opaquePaneDrag")
}

#[must_use = "dropping this guard ends drag activity"]
pub struct OpaquePaneDrag {
    layer: Retained<CALayer>,
}

impl OpaquePaneDrag {
    pub(super) fn begin(layer: &CALayer) -> Option<Self> {
        if unsafe { layer.animationForKey(key()) }.is_some() {
            return None;
        }
        let animation = CABasicAnimation::animationWithKeyPath(Some(ns_string!("backgroundColor")));
        let black = objc2_app_kit::NSColor::blackColor().CGColor();
        let white = objc2_app_kit::NSColor::whiteColor().CGColor();
        unsafe {
            animation.setFromValue(Some(&*Retained::as_ptr(&black).cast::<AnyObject>()));
            animation.setToValue(Some(&*Retained::as_ptr(&white).cast::<AnyObject>()));
            animation.setTimingFunction(Some(&CAMediaTimingFunction::functionWithName(
                kCAMediaTimingFunctionLinear,
            )));
        }
        animation.setDuration(0.811);
        animation.setAutoreverses(true);
        animation.setRepeatCount(f32::INFINITY);
        layer.addAnimation_forKey(&animation, Some(key()));
        CATransaction::flush();
        use objc2::Message;
        Some(Self {
            layer: layer.retain(),
        })
    }
}

impl Drop for OpaquePaneDrag {
    fn drop(&mut self) {
        self.layer.removeAnimationForKey(key());
        CATransaction::flush();
    }
}
