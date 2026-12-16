// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use super::super::test_support::make_context;
use super::*;
use webgl_api::Command;

#[test]
fn legacy_depth_textures_require_filtering_on_the_enabled_device() {
    let mut context = make_context(4, 4);
    assert!(extension_device_features().contains(F::FLOAT32_FILTERABLE));
    assert!(
        !context
            .canvas
            .device
            .features()
            .contains(F::FLOAT32_FILTERABLE)
    );
    let Reply::Extensions(offered) = context.supported_extensions() else {
        panic!("missing extension list");
    };
    assert!(!offered.iter().any(|name| name == DEPTH_TEXTURE));
    assert_eq!(context.enable_extension(DEPTH_TEXTURE), Reply::Null);
    assert!(!context.has_legacy_depth_textures());
}

#[test]
fn adapter_flags_control_admission_but_do_not_grant_activation() {
    let mut gl = make_context(4, 4);
    for name in [
        OFFSET_CLAMP,
        ANISOTROPIC,
        DEPTH_CLAMP,
        POLYGON_MODE,
        FLOAT_BLEND,
    ] {
        assert_eq!(gl.enable_extension(name), Reply::Null);
    }
    gl = gl.with_adapter_flags(
        wgpu::DownlevelFlags::ANISOTROPIC_FILTERING | wgpu::DownlevelFlags::DEPTH_BIAS_CLAMP,
    );
    for name in [0x84ff, 0x8e1b] {
        gl.dispatch(Command::GetParameter(name));
        assert_eq!(gl.get_error(), WebGlError::InvalidEnum);
    }
    for name in [ANISOTROPIC, OFFSET_CLAMP] {
        assert!(matches!(gl.enable_extension(name), Reply::Extension { .. }));
    }
    assert_eq!(
        gl.dispatch(Command::GetParameter(0x84ff)),
        Reply::Float(16.0)
    );
    gl.dispatch(Command::PolygonOffsetClamp([1.0, 2.0, -3.0]));
    assert_eq!(
        gl.dispatch(Command::GetParameter(0x8e1b)),
        Reply::Float(-3.0)
    );
    gl.dispatch(Command::PolygonOffset([1.0, 2.0]));
    assert_eq!(
        gl.dispatch(Command::GetParameter(0x8e1b)),
        Reply::Float(0.0)
    );
    gl.extensions.reset();
    assert!(!gl.extensions.has(OFFSET_CLAMP));
    assert!(matches!(
        gl.enable_extension(OFFSET_CLAMP),
        Reply::Extension { .. }
    ));
}
